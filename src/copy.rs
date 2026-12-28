//! Copy workers and the three copy paths (small, mid, large).

use crate::closer;
use crate::bigcopy;
#[cfg(windows)]
use crate::bigcopy::Engine;
use crate::engine::{Conflict, Job, Mode, OnError, Shared};
use crate::queue::Queue;
use crate::{meta, paths, resume, verify};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

enum Done {
    Copied(u64),
    Skipped,
}

pub fn worker(sh: &Shared, rx: &Queue) {
    let mut buf = Vec::new();
    let mut hash_buf = Vec::new();
    let mut last = None;
    while let Some((folder, job)) = rx.next(last) {
        last = Some(folder);
        if sh.stopped() {
            // The scanner may be waiting for room.
            rx.close();
            break;
        }
        sh.wait_while_asking();
        let Some(job) = resolve_conflict(sh, job) else {
            continue;
        };
        // Cheap: skip the update when another worker holds the lock.
        if let Ok(mut cur) = sh.stats.current.try_lock() {
            cur.clone_from(&job.src);
        }
        if sh.opts.mode == Mode::Check {
            if hash_buf.is_empty() {
                hash_buf = vec![0u8; 1 << 20];
            }
            check(sh, &job, &mut hash_buf);
        } else {
            handle(sh, &job, &mut buf);
        }
    }
}

fn check(sh: &Shared, job: &Job, buf: &mut [u8]) {
    if !job.dst.is_file() {
        sh.error(&job.dst, "missing in destination");
        return;
    }
    match verify::same_content(&job.src, &job.dst, buf) {
        Ok(()) => {
            sh.stats.files.fetch_add(1, Ordering::Relaxed);
            sh.stats.bytes.fetch_add(job.meta.len(), Ordering::Relaxed);
        }
        Err(m) => sh.error(&job.dst, m),
    }
}

/// Asks what to do when the destination file is already there.
/// None = do not copy this file.
fn resolve_conflict(sh: &Shared, job: Job) -> Option<Job> {
    let Some(hook) = sh.opts.on_conflict.as_ref() else {
        return Some(job);
    };
    if sh.opts.mode != Mode::Copy || job.fresh {
        return Some(job);
    }
    let Ok(dm) = fs::symlink_metadata(&job.dst) else {
        return Some(job);
    };
    if dm.is_dir() {
        // Copying will report the error.
        return Some(job);
    }
    if sh.opts.update && unchanged(&job) {
        // Same file is already there: copy_one skips it, no need to ask.
        return Some(job);
    }
    match hook.0.ask(&job.src, &job.dst, &job.meta, &dm) {
        Conflict::Replace => Some(job),
        Conflict::Skip => {
            sh.stats.skipped.fetch_add(1, Ordering::Relaxed);
            None
        }
        Conflict::KeepBoth => Some(Job {
            dst: free_name(&job.dst),
            ..job
        }),
        Conflict::Cancel => {
            sh.stop.store(true, Ordering::Relaxed);
            None
        }
    }
}

/// "name.txt" -> "name (2).txt", "name (3).txt", ... (the first free one).
pub fn free_name(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or(Path::new(""));
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for n in 2.. {
        let p = parent.join(format!("{stem} ({n}){ext}"));
        if fs::symlink_metadata(&p).is_err() {
            return p;
        }
    }
    unreachable!()
}

/// One file, with retries.
fn handle(sh: &Shared, job: &Job, buf: &mut Vec<u8>) {
    let mut attempt = 0;
    let mut cleared = false;
    loop {
        match copy_one(sh, job, buf) {
            Ok(Done::Copied(n)) => {
                sh.stats.files.fetch_add(1, Ordering::Relaxed);
                sh.stats.bytes.fetch_add(n, Ordering::Relaxed);
                if sh.opts.acl && sh.opts.mode == Mode::Copy {
                    if let Err(e) = crate::acl::copy(&job.src, &job.dst) {
                        sh.error(&job.dst, format!("cannot copy permissions: {e}"));
                    }
                }
                if sh.opts.verify && sh.opts.mode == Mode::Copy {
                    sh.copied
                        .lock()
                        .unwrap()
                        .push((job.src.clone(), job.dst.clone()));
                }
                return;
            }
            Ok(Done::Skipped) => {
                sh.stats.skipped.fetch_add(1, Ordering::Relaxed);
                return;
            }
            Err(e) => {
                if sh.stopped() {
                    return;
                }
                // A read-only (or hidden/system) target blocks overwrite:
                // fix it once and try again right away.
                if !cleared && e.kind() == io::ErrorKind::PermissionDenied {
                    cleared = true;
                    if meta::clear_blocking_attrs(&job.dst) {
                        continue;
                    }
                }
                // With someone to ask, "access denied" goes to them at once:
                // waiting and trying again on our own does not fix it.
                let ask_now = sh.opts.on_error.is_some() && e.kind() == io::ErrorKind::PermissionDenied;
                if attempt >= sh.opts.retries || !retryable(&e) || ask_now {
                    match sh.fail(&job.src, &e, e.to_string(), true) {
                        OnError::Retry => {
                            attempt = 0;
                            cleared = false;
                            continue;
                        }
                        OnError::Skip | OnError::Cancel => return,
                    }
                }
                attempt += 1;
                std::thread::sleep(sh.opts.wait);
            }
        }
    }
}

fn retryable(e: &io::Error) -> bool {
    !matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::IsADirectory | io::ErrorKind::InvalidInput
    )
}

/// Same size and same modified time = unchanged.
fn unchanged(job: &Job) -> bool {
    let Ok(d) = fs::metadata(&job.dst) else {
        return false;
    };
    if !d.is_file() || d.len() != job.meta.len() {
        return false;
    }
    match (job.meta.modified(), d.modified()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn copy_one(
    sh: &Shared,
    job: &Job,
    buf: &mut Vec<u8>,
) -> io::Result<Done> {
    if sh.opts.update && unchanged(job) {
        return Ok(Done::Skipped);
    }
    let len = job.meta.len();
    if sh.opts.mode == Mode::DryRun {
        if sh.opts.list {
            let _g = sh.out_lock.lock().unwrap();
            println!("{}", paths::rel(&job.src, &sh.src_root).display());
        }
        return Ok(Done::Copied(len));
    }
    if len <= sh.opts.small_limit {
        let (file, n) = copy_small(job, buf)?;
        // Close on this worker: a separate close pool became the bottleneck
        // (antivirus scans on close), so every worker closes its own files.
        closer::close(file)?;
        Ok(Done::Copied(n))
    } else if len >= sh.opts.large_limit {
        copy_large(sh, job).map(Done::Copied)
    } else {
        copy_mid(job).map(Done::Copied)
    }
}

/// Small file: one read, one write, metadata on the same handle.
/// The handle is returned open; the caller closes it.
fn copy_small(job: &Job, buf: &mut Vec<u8>) -> io::Result<(File, u64)> {
    buf.clear();
    let mut changed = None;
    {
        let mut f = File::open(&job.src)?;
        buf.reserve(job.meta.len() as usize);
        f.read_to_end(buf)?;
        // Not the size that was listed: take the times it has now, too.
        if buf.len() as u64 != job.meta.len() {
            changed = Some(f.metadata()?);
        }
    }
    let mut out = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&job.dst)?;
    out.write_all(buf)?;
    meta::apply(&out, changed.as_ref().unwrap_or(&job.meta))?;
    Ok((out, buf.len() as u64))
}

/// Mid file: the system copy engine (CopyFileExW on Windows).
fn copy_mid(job: &Job) -> io::Result<u64> {
    #[cfg(windows)]
    {
        win::copy_file(&job.src, &job.dst, 0, None)?;
        Ok(job.meta.len())
    }
    #[cfg(not(windows))]
    {
        let n = fs::copy(&job.src, &job.dst)?;
        let f = OpenOptions::new().write(true).open(&job.dst)?;
        meta::apply(&f, &job.meta)?;
        Ok(n)
    }
}

/// Temp name next to the target, so a half copy never has the real name.
fn temp_path(dst: &Path) -> PathBuf {
    let name = dst
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    dst.with_file_name(format!(".{name}.darter-tmp"))
}

/// Large file: copied into a temp name, then renamed.
/// Ctrl+C cancels it and the temp file is deleted.
fn copy_large(sh: &Shared, job: &Job) -> io::Result<u64> {
    // On a hard disk two large files at once only make the heads jump.
    let _gate = sh
        .large
        .one_at_a_time
        .then(|| sh.large_gate.lock().unwrap_or_else(|e| e.into_inner()));
    let tmp = temp_path(&job.dst);
    let mut added = 0u64;
    let res = large_inner(sh, job, &tmp, &mut added);
    sh.stats.live.fetch_sub(added, Ordering::Relaxed);
    if res.is_err() {
        // With --resume a half copy that has a note stays for the next run.
        if !(sh.opts.resume && resume::part_path(&tmp).exists()) {
            let _ = fs::remove_file(&tmp);
            resume::clear(&tmp);
        }
    } else {
        resume::clear(&tmp);
    }
    res
}

/// Darter's engine: data, then named streams (Windows), then times and attributes.
/// Returns the bytes copied.
fn darter_engine(sh: &Shared, job: &Job, tmp: &Path, added: &mut u64) -> io::Result<u64> {
    let readers = sh.large.readers.clamp(1, 8);
    let inputs = (0..readers)
        .map(|_| bigcopy::open_read(&job.src, sh.large.cached_read))
        .collect::<io::Result<Vec<_>>>()?;
    // Size and times as they are now: the file may have grown since it was listed.
    let meta = inputs[0].metadata()?;
    let len = meta.len();
    // Go on from a half copy of this very source, if asked to and there is one.
    let from = if sh.opts.resume { resume::start(tmp, &meta) } else { None };
    let out = match from {
        Some(_) => bigcopy::open_resume(tmp)?,
        None => {
            resume::clear(tmp);
            bigcopy::create_write(tmp, len)?
        }
    };
    let start = from.unwrap_or(0);
    *added = start;
    sh.stats.live.fetch_add(start, Ordering::Relaxed);
    let mut written = start;
    let res = bigcopy::pipeline_from(sh, &inputs, &out, len, &sh.large, added, start, &mut written);
    if let Err(e) = res {
        if sh.opts.resume && written > 0 {
            resume::save(tmp, &meta, written);
        }
        return Err(e);
    }
    drop(inputs);
    out.set_len(len)?;
    #[cfg(windows)]
    bigcopy::win::copy_streams(&job.src, tmp)?;
    meta::apply(&out, &meta)?;
    Ok(len)
}

#[cfg(windows)]
fn large_inner(sh: &Shared, job: &Job, tmp: &Path, added: &mut u64) -> io::Result<u64> {
    use windows_sys::Win32::System::WindowsProgramming::COPY_FILE_NO_BUFFERING;
    if sh.large.engine == Engine::Darter && darter_can_do(job) {
        match darter_engine(sh, job, tmp, added) {
            Ok(len) => {
                meta::clear_blocking_attrs(&job.dst);
                fs::rename(tmp, &job.dst)?;
                sh.stats.large_darter.fetch_add(1, Ordering::Relaxed);
                return Ok(len);
            }
            Err(e) if sh.stopped() => return Err(e),
            // Real progress was made and saved: report the error, the retry resumes.
            Err(e) if sh.opts.resume && resume::part_path(tmp).exists() => return Err(e),
            Err(_) => {
                // Something this engine cannot do here: start over with the system engine.
                sh.stats.live.fetch_sub(*added, Ordering::Relaxed);
                *added = 0;
                meta::clear_blocking_attrs(tmp);
                let _ = fs::remove_file(tmp);
            }
        }
    }
    let ctx = win::Progress {
        sh,
        added: std::cell::Cell::new(0),
    };
    // On one disk let Windows read through its cache, as Explorer does.
    let flags = if sh.large.cached_read { 0 } else { COPY_FILE_NO_BUFFERING };
    let r = win::copy_file(&job.src, tmp, flags, Some(&ctx));
    *added = ctx.added.get();
    r?;
    meta::clear_blocking_attrs(&job.dst);
    fs::rename(tmp, &job.dst)?;
    sh.stats.large_system.fetch_add(1, Ordering::Relaxed);
    Ok(job.meta.len())
}

/// Compressed, encrypted, sparse and offline files (or a compressed or
/// encrypted target folder) stay with the system engine.
#[cfg(windows)]
fn darter_can_do(job: &Job) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_COMPRESSED, FILE_ATTRIBUTE_ENCRYPTED, FILE_ATTRIBUTE_OFFLINE,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SPARSE_FILE,
    };
    let special = FILE_ATTRIBUTE_COMPRESSED
        | FILE_ATTRIBUTE_ENCRYPTED
        | FILE_ATTRIBUTE_SPARSE_FILE
        | FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_REPARSE_POINT;
    if job.meta.file_attributes() & special != 0 {
        return false;
    }
    let folder = job.dst.parent().and_then(|p| fs::metadata(p).ok());
    match folder {
        Some(m) => m.file_attributes() & (FILE_ATTRIBUTE_COMPRESSED | FILE_ATTRIBUTE_ENCRYPTED) == 0,
        None => true,
    }
}

#[cfg(not(windows))]
fn large_inner(sh: &Shared, job: &Job, tmp: &Path, added: &mut u64) -> io::Result<u64> {
    let len = darter_engine(sh, job, tmp, added)?;
    fs::rename(tmp, &job.dst)?;
    sh.stats.large_darter.fetch_add(1, Ordering::Relaxed);
    Ok(len)
}

#[cfg(windows)]
mod win {
    use crate::engine::Shared;
    use crate::paths::wide_verbatim;
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::io;
    use std::path::Path;
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{
        CopyFileExW, LPPROGRESS_ROUTINE_CALLBACK_REASON,
    };
    use windows_sys::Win32::System::WindowsProgramming::{PROGRESS_CANCEL, PROGRESS_CONTINUE};

    pub struct Progress<'a> {
        pub sh: &'a Shared,
        pub added: Cell<u64>,
    }

    unsafe extern "system" fn on_progress(
        _total: i64,
        done: i64,
        _stream_size: i64,
        _stream_done: i64,
        _stream: u32,
        _reason: LPPROGRESS_ROUTINE_CALLBACK_REASON,
        _src: HANDLE,
        _dst: HANDLE,
        data: *const c_void,
    ) -> u32 {
        let p = &*(data as *const Progress);
        let done = done.max(0) as u64;
        let prev = p.added.get();
        if done > prev {
            p.sh.stats.live.fetch_add(done - prev, Ordering::Relaxed);
            p.added.set(done);
        }
        if p.sh.stopped() {
            PROGRESS_CANCEL
        } else {
            PROGRESS_CONTINUE
        }
    }

    /// CopyFileExW: copies data, attributes and modified time.
    pub fn copy_file(
        src: &Path,
        dst: &Path,
        flags: u32,
        progress: Option<&Progress>,
    ) -> io::Result<()> {
        let s = wide_verbatim(src);
        let d = wide_verbatim(dst);
        let mut cancel = 0i32;
        let ok = unsafe {
            match progress {
                Some(p) => CopyFileExW(
                    s.as_ptr(),
                    d.as_ptr(),
                    Some(on_progress),
                    p as *const Progress as *const c_void,
                    &mut cancel,
                    flags,
                ),
                None => CopyFileExW(
                    s.as_ptr(),
                    d.as_ptr(),
                    None,
                    std::ptr::null(),
                    &mut cancel,
                    flags,
                ),
            }
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_name() {
        let t = temp_path(Path::new("/a/b/big.iso"));
        assert_eq!(t, PathBuf::from("/a/b/.big.iso.darter-tmp"));
    }
}
