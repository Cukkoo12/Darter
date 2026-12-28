//! Scanner: walks the source tree, creates destination folders first,
//! and queues files while it is still listing.

use crate::engine::{Job, Links, Mode, OnError, Shared};
use crate::queue::Queue;
use std::collections::HashSet;
use std::fs::{self, FileType, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

pub fn scan(sh: &Shared, tx: &Queue) {
    let mut folder = 0;
    let mode = sh.opts.mode;
    let mut stack = vec![(sh.src_root.clone(), sh.dst_root.clone(), sh.dst_fresh)];
    // Folders already entered through a link (follow mode), to cut loops.
    let mut seen: HashSet<PathBuf> = HashSet::new();
    while let Some((sdir, ddir, fresh)) = stack.pop() {
        if sh.stopped() {
            return;
        }
        folder += 1;
        let rd = loop {
            match fs::read_dir(&sdir) {
                Ok(rd) => break Some(rd),
                Err(e) => match scan_fail(sh, &sdir, &e, format!("cannot read folder: {e}"), true) {
                    OnError::Retry => continue,
                    OnError::Skip | OnError::Cancel => break None,
                },
            }
        };
        let Some(rd) = rd else {
            continue;
        };
        for ent in rd {
            let ent = match ent {
                Ok(e) => e,
                Err(e) => {
                    scan_fail(sh, &sdir, &e, format!("cannot read folder entry: {e}"), false);
                    continue;
                }
            };
            let src = ent.path();
            let ft = match ent.file_type() {
                Ok(t) => t,
                Err(e) => {
                    scan_fail(sh, &src, &e, format!("cannot read file type: {e}"), false);
                    continue;
                }
            };
            let dst = ddir.join(ent.file_name());
            // What the entry is, after following a link when asked to.
            let mut meta: Option<Metadata> = None;
            let (is_dir, is_file) = if ft.is_symlink() {
                match sh.opts.links {
                    Links::Skip => {
                        sh.stats.symlinks.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    Links::Copy => {
                        copy_link(sh, &src, &dst, &ft);
                        continue;
                    }
                    Links::Follow => {
                        let m = match fs::metadata(&src) {
                            Ok(m) => m,
                            Err(e) => {
                                scan_fail(sh, &src, &e, format!("cannot follow link: {e}"), false);
                                continue;
                            }
                        };
                        if m.is_dir() && in_a_loop(&src, &sdir, &mut seen) {
                            sh.stats.symlinks.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                        let kind = (m.is_dir(), m.is_file());
                        meta = Some(m);
                        kind
                    }
                }
            } else {
                (ft.is_dir(), ft.is_file())
            };
            if is_dir {
                let mut child_fresh = false;
                if mode == Mode::Copy {
                    let made = loop {
                        match make_dir(&dst) {
                            Ok(fresh) => break Some(fresh),
                            Err(e) => match scan_fail(sh, &dst, &e, format!("cannot create folder: {e}"), true) {
                                OnError::Retry => continue,
                                OnError::Skip | OnError::Cancel => break None,
                            },
                        }
                    };
                    match made {
                        Some(true) => {
                            sh.stats.dirs.fetch_add(1, Ordering::Relaxed);
                            child_fresh = true;
                        }
                        Some(false) => {}
                        None => continue,
                    }
                    // On Windows this comes from the directory listing, no extra call.
                    if let Some(m) = meta.take().or_else(|| ent.metadata().ok()) {
                        sh.dirs.lock().unwrap().push((dst.clone(), src.clone(), m));
                    }
                }
                stack.push((src, dst, child_fresh));
            } else if is_file {
                // On Windows this comes from the directory listing, no extra call.
                let meta = match meta.map(Ok).unwrap_or_else(|| ent.metadata()) {
                    Ok(m) => m,
                    Err(e) => {
                        scan_fail(sh, &src, &e, format!("cannot read file info: {e}"), false);
                        continue;
                    }
                };
                if sh.stopped() {
                    return;
                }
                tx.send(folder, Job { src, dst, meta, fresh });
            }
        }
    }
}

/// Like `Shared::fail`, and remembers that the source was not fully listed.
fn scan_fail(sh: &Shared, path: &Path, err: &io::Error, message: String, can_retry: bool) -> OnError {
    sh.incomplete.store(true, Ordering::Relaxed);
    sh.fail(path, err, message, can_retry)
}

/// A link to a folder is a loop when the folder holds the one being read, or
/// when it was already entered through a link.
fn in_a_loop(link: &Path, current: &Path, seen: &mut HashSet<PathBuf>) -> bool {
    let (Ok(target), Ok(here)) = (fs::canonicalize(link), fs::canonicalize(current)) else {
        return true;
    };
    here.starts_with(&target) || !seen.insert(target)
}

/// Link copy mode: makes the same link in the destination.
fn copy_link(sh: &Shared, src: &Path, dst: &Path, ft: &FileType) {
    match sh.opts.mode {
        Mode::Check => {
            sh.stats.symlinks.fetch_add(1, Ordering::Relaxed);
            return;
        }
        Mode::DryRun => {
            if sh.opts.list {
                let _g = sh.out_lock.lock().unwrap();
                println!("{} (link)", crate::paths::rel(src, &sh.src_root).display());
            }
            sh.stats.files.fetch_add(1, Ordering::Relaxed);
            return;
        }
        Mode::Copy => {}
    }
    let target = match fs::read_link(src) {
        Ok(t) => t,
        Err(e) => {
            scan_fail(sh, src, &e, format!("cannot read link: {e}"), false);
            return;
        }
    };
    loop {
        match make_link(dst, &target, ft, sh.opts.update) {
            Ok(true) => {
                sh.stats.files.fetch_add(1, Ordering::Relaxed);
            }
            Ok(false) => {
                sh.stats.skipped.fetch_add(1, Ordering::Relaxed);
            }
            Err(e) => match scan_fail(sh, dst, &e, format!("cannot create link: {e}"), true) {
                OnError::Retry => continue,
                OnError::Skip | OnError::Cancel => {}
            },
        }
        return;
    }
}

/// Ok(true) = link made, Ok(false) = the same link was already there (update mode).
/// An existing link or file in the way is replaced; a folder is never touched.
fn make_link(dst: &Path, target: &Path, ft: &FileType, update: bool) -> io::Result<bool> {
    if let Ok(m) = fs::symlink_metadata(dst) {
        if m.file_type().is_symlink() {
            if update && fs::read_link(dst).ok().as_deref() == Some(target) {
                return Ok(false);
            }
            remove_link(dst, &m.file_type())?;
        } else if m.is_file() {
            crate::meta::clear_blocking_attrs(dst);
            fs::remove_file(dst)?;
        } else {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "a folder with this name exists",
            ));
        }
    }
    create_link(target, dst, ft)?;
    Ok(true)
}

#[cfg(windows)]
fn remove_link(path: &Path, ft: &FileType) -> io::Result<()> {
    use std::os::windows::fs::FileTypeExt;
    if ft.is_symlink_dir() {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(not(windows))]
fn remove_link(path: &Path, _ft: &FileType) -> io::Result<()> {
    fs::remove_file(path)
}

/// Windows needs to know if the link points at a folder or a file; junctions
/// are made as folder links (this needs Developer Mode or administrator rights).
#[cfg(windows)]
fn create_link(target: &Path, dst: &Path, ft: &FileType) -> io::Result<()> {
    use std::os::windows::fs::{symlink_dir, symlink_file, FileTypeExt};
    if ft.is_symlink_dir() {
        symlink_dir(target, dst)
    } else {
        symlink_file(target, dst)
    }
}

#[cfg(not(windows))]
fn create_link(target: &Path, dst: &Path, _ft: &FileType) -> io::Result<()> {
    std::os::unix::fs::symlink(target, dst)
}

/// Ok(true) = created, Ok(false) = already there.
fn make_dir(path: &Path) -> io::Result<bool> {
    match fs::create_dir(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            if path.is_dir() {
                Ok(false)
            } else {
                Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "a file with this name exists",
                ))
            }
        }
        Err(e) => Err(e),
    }
}

/// Counts the files and bytes under `paths` (links are not followed), adding to
/// `files` and `bytes` as it goes, so a progress window can show a total.
pub fn count(
    paths: &[std::path::PathBuf],
    files: &std::sync::atomic::AtomicU64,
    bytes: &std::sync::atomic::AtomicU64,
    stop: &std::sync::atomic::AtomicBool,
) {
    let mut stack: Vec<std::path::PathBuf> = Vec::new();
    for p in paths {
        match fs::symlink_metadata(p) {
            Ok(m) if m.is_dir() => stack.push(p.clone()),
            Ok(m) if m.is_file() => {
                files.fetch_add(1, Ordering::Relaxed);
                bytes.fetch_add(m.len(), Ordering::Relaxed);
            }
            _ => {}
        }
    }
    while let Some(dir) = stack.pop() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for ent in rd.flatten() {
            let Ok(ft) = ent.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(ent.path());
            } else if ft.is_file() {
                if let Ok(m) = ent.metadata() {
                    files.fetch_add(1, Ordering::Relaxed);
                    bytes.fetch_add(m.len(), Ordering::Relaxed);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    #[test]
    fn count_adds_files_and_bytes() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join("a/b")).unwrap();
        std::fs::write(t.path().join("a/x"), vec![0u8; 10]).unwrap();
        std::fs::write(t.path().join("a/b/y"), vec![0u8; 5]).unwrap();
        std::fs::write(t.path().join("z"), vec![0u8; 1]).unwrap();
        let (f, b, s) = (AtomicU64::new(0), AtomicU64::new(0), AtomicBool::new(false));
        super::count(&[t.path().join("a"), t.path().join("z")], &f, &b, &s);
        assert_eq!(f.load(Ordering::Relaxed), 3);
        assert_eq!(b.load(Ordering::Relaxed), 16);
    }
}
