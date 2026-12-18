//! Darter's own engine for large files.
//!
//! Reader threads fill big aligned buffers ahead of one writer that writes
//! them back in order. On Windows the target is written unbuffered (when
//! Darter says done, the data is on the disk), the source is read
//! unbuffered too unless both files share a disk, the target is reserved up
//! front so it is not fragmented, and the block size follows the disks:
//! - SSD/NVMe: 8 MB blocks, 2 readers, 4 buffers (reads and writes overlap),
//!   one large file at a time; on one disk, 1 cached reader (a source still
//!   in RAM costs no disk reads)
//! - HDD, same physical disk: 64 MB blocks, 1 buffer (few long seeks
//!   instead of one seek per megabyte)
//! - HDD on one side: 16 MB blocks, 1 reader, 4 buffers, one large file at a time
//!
//! Anything this engine cannot do (network shares, ReFS block cloning,
//! compressed or encrypted files, odd sector sizes...) goes back to the
//! system copy engine, see `copy::large_inner`.

use crate::engine::Shared;
use crossbeam_channel::{bounded, Receiver, Sender};
use std::alloc::{self, Layout};
use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Unbuffered I/O needs sector-aligned buffers, offsets and sizes.
/// 4096 covers 512-byte and 4K-sector disks.
pub const ALIGN: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// The engine in this file.
    Darter,
    /// CopyFileExW with COPY_FILE_NO_BUFFERING (what Explorer and robocopy /J do).
    System,
}

/// How large files are copied in one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    pub engine: Engine,
    pub block: usize,
    pub buffers: usize,
    pub readers: usize,
    /// Copy only one large file at a time. On by default for HDDs, where
    /// parallel streams cause seeks. SSDs copy several at once: in tests
    /// (0.6.2) that was a little faster and steadier than one at a time.
    /// Small files always go in parallel next to it.
    pub one_at_a_time: bool,
    /// Read the source through the Windows file cache (writes stay direct).
    /// Used when source and target share a disk: a source that is still in
    /// RAM then costs no disk reads, so the disk only has to write. This is
    /// what Explorer does too. One reader, so the cache's read-ahead works.
    pub cached_read: bool,
}

impl Plan {
    /// `hdd`: a spinning disk on either side. `same_disk`: both on one physical disk.
    pub fn for_disks(hdd: bool, same_disk: bool) -> Plan {
        match (hdd, same_disk) {
            (true, true) => Plan {
                engine: Engine::Darter,
                block: 64 << 20,
                buffers: 1,
                readers: 1,
                one_at_a_time: true,
                cached_read: true,
            },
            (true, false) => Plan {
                engine: Engine::Darter,
                block: 16 << 20,
                buffers: 4,
                readers: 1,
                one_at_a_time: true,
                cached_read: false,
            },
            (false, true) => Plan {
                engine: Engine::Darter,
                block: 8 << 20,
                buffers: 4,
                readers: 1,
                one_at_a_time: false,
                cached_read: true,
            },
            (false, false) => Plan {
                engine: Engine::Darter,
                block: 8 << 20,
                buffers: 4,
                readers: 2,
                one_at_a_time: false,
                cached_read: false,
            },
        }
    }

    /// Block size from the command line, rounded to whole megabytes (1-256 MB).
    pub fn with_block(mut self, bytes: u64) -> Plan {
        let mb = bytes.div_ceil(1 << 20).clamp(1, 256);
        self.block = (mb as usize) << 20;
        self
    }

    /// Several large files at the same time (true) or one at a time (false).
    pub fn with_parallel(mut self, parallel: bool) -> Plan {
        self.one_at_a_time = !parallel;
        self
    }

    /// Forces cached or direct source reads.
    pub fn with_cached_read(mut self, cached: bool) -> Plan {
        self.cached_read = cached;
        if cached {
            self.readers = 1;
        }
        self
    }
}

pub fn round_up(n: usize) -> usize {
    n.div_ceil(ALIGN) * ALIGN
}

/// A zeroed, 4096-aligned heap buffer.
pub struct Buf {
    ptr: NonNull<u8>,
    len: usize,
}

// The buffer is plain memory owned by one thread at a time.
unsafe impl Send for Buf {}

impl Buf {
    pub fn new(len: usize) -> io::Result<Buf> {
        let len = round_up(len.max(ALIGN));
        let layout = Layout::from_size_align(len, ALIGN)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "bad buffer size"))?;
        let p = unsafe { alloc::alloc_zeroed(layout) };
        let ptr = NonNull::new(p)
            .ok_or_else(|| io::Error::new(io::ErrorKind::OutOfMemory, "out of memory"))?;
        Ok(Buf { ptr, len })
    }
}

impl Deref for Buf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }
}

impl DerefMut for Buf {
    fn deref_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        unsafe { alloc::dealloc(self.ptr.as_ptr(), Layout::from_size_align_unchecked(self.len, ALIGN)) }
    }
}

fn read_at(f: &File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    #[cfg(windows)]
    {
        std::os::windows::fs::FileExt::seek_read(f, buf, off)
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_at(f, buf, off)
    }
}

fn write_at(f: &File, buf: &[u8], off: u64) -> io::Result<usize> {
    #[cfg(windows)]
    {
        std::os::windows::fs::FileExt::seek_write(f, buf, off)
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::write_at(f, buf, off)
    }
}

/// Reads `want` bytes at `off`. The request is rounded up to the sector size
/// (allowed past the end of the file for unbuffered reads).
fn read_block(f: &File, buf: &mut [u8], off: u64, want: usize) -> io::Result<usize> {
    let ask = round_up(want);
    let mut got = 0;
    while got < want {
        let n = match read_at(f, &mut buf[got..ask], off + got as u64) {
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if n == 0 {
            break;
        }
        got += n;
    }
    if got < want {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "source file got shorter while copying",
        ));
    }
    Ok(want)
}

fn write_all_at(f: &File, mut buf: &[u8], mut off: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match write_at(f, buf, off) {
            Ok(0) => return Err(io::Error::new(io::ErrorKind::WriteZero, "disk took no data")),
            Ok(n) => {
                buf = &buf[n..];
                off += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

type Filled = io::Result<(u64, Buf, usize)>;

/// Copies `len` bytes from the source to `out` (both at offset 0).
/// `inputs` holds one handle per reader thread: I/O on one synchronous
/// Windows handle is done one call at a time, so each reader gets its own.
/// `added` counts bytes already reported to the live progress counter.
/// The last block is written padded to the sector size; the caller sets
/// the real length afterwards.
pub fn pipeline(
    sh: &Shared,
    inputs: &[File],
    out: &File,
    len: u64,
    plan: &Plan,
    added: &mut u64,
) -> io::Result<()> {
    let mut written = 0;
    pipeline_from(sh, inputs, out, len, plan, added, 0, &mut written)
}

/// Like `pipeline`, but starts at byte `start` (a multiple of `ALIGN`, below
/// `len`) for resuming a half copy. `written` always holds the bytes from 0 up
/// to where the target is complete in order (whole blocks only), also after an error.
#[allow(clippy::too_many_arguments)]
pub fn pipeline_from(
    sh: &Shared,
    inputs: &[File],
    out: &File,
    len: u64,
    plan: &Plan,
    added: &mut u64,
    start: u64,
    written: &mut u64,
) -> io::Result<()> {
    if len == 0 {
        return Ok(());
    }
    debug_assert!(start % ALIGN as u64 == 0 && start < len);
    *written = start;
    let block = round_up(plan.block.max(ALIGN));
    let nblocks = (len - start).div_ceil(block as u64);
    let nbuf = (plan.buffers.max(1) as u64).min(nblocks) as usize;
    if inputs.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no source handle"));
    }
    let readers = inputs.len().min(nbuf);

    let (free_tx, free_rx) = bounded::<Buf>(nbuf);
    for _ in 0..nbuf {
        let _ = free_tx.send(Buf::new(block)?);
    }
    // At most `nbuf` buffers exist, so sends on this channel never block.
    let (full_tx, full_rx) = bounded::<Filled>(nbuf);
    let next = AtomicU64::new(0);
    let abort = AtomicBool::new(false);

    std::thread::scope(|s| {
        for input in &inputs[..readers] {
            let free_rx = free_rx.clone();
            let full_tx = full_tx.clone();
            let (next, abort) = (&next, &abort);
            s.spawn(move || {
                // Take a buffer before a block number: whoever holds the next
                // block for the writer always has a buffer, so no deadlock.
                while let Ok(mut buf) = free_rx.recv() {
                    if abort.load(Ordering::Relaxed) || sh.stopped() {
                        break;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= nblocks {
                        break;
                    }
                    let off = start + i * block as u64;
                    let want = (len - off).min(block as u64) as usize;
                    let r = read_block(input, &mut buf, off, want);
                    let failed = r.is_err();
                    if full_tx.send(r.map(|n| (i, buf, n))).is_err() || failed {
                        break;
                    }
                }
            });
        }
        drop(full_tx);
        drop(free_rx);
        let res = write_loop(sh, out, block, nblocks, (start, len), full_rx, free_tx, added, written);
        if res.is_err() {
            abort.store(true, Ordering::Relaxed);
        }
        // free_tx and full_rx are dropped by now, so every reader wakes up and ends.
        res
    })
}

#[allow(clippy::too_many_arguments)]
fn write_loop(
    sh: &Shared,
    out: &File,
    block: usize,
    nblocks: u64,
    (start, len): (u64, u64),
    full_rx: Receiver<Filled>,
    free_tx: Sender<Buf>,
    added: &mut u64,
    written: &mut u64,
) -> io::Result<()> {
    let mut pending: BTreeMap<u64, (Buf, usize)> = BTreeMap::new();
    let mut next = 0u64;
    while next < nblocks {
        if sh.stopped() {
            return Err(cancelled());
        }
        let item = match full_rx.recv() {
            Ok(item) => item?,
            Err(_) if sh.stopped() => return Err(cancelled()),
            Err(_) => return Err(io::Error::other("read stopped early")),
        };
        pending.insert(item.0, (item.1, item.2));
        while let Some((mut buf, n)) = pending.remove(&next) {
            let w = round_up(n);
            buf[n..w].fill(0);
            write_all_at(out, &buf[..w], start + next * block as u64)?;
            *written = (start + (next + 1) * block as u64).min(len);
            *added += n as u64;
            sh.stats.live.fetch_add(n as u64, Ordering::Relaxed);
            let _ = free_tx.send(buf);
            next += 1;
        }
    }
    Ok(())
}

pub fn cancelled() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "cancelled")
}

/// Opens the source for the engine (unbuffered on Windows).
pub fn open_read(path: &std::path::Path, cached: bool) -> io::Result<File> {
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_NO_BUFFERING, FILE_FLAG_SEQUENTIAL_SCAN, FILE_SHARE_READ,
        };
        let direct = if cached { 0 } else { FILE_FLAG_NO_BUFFERING };
        o.share_mode(FILE_SHARE_READ)
            .custom_flags(direct | FILE_FLAG_SEQUENTIAL_SCAN);
    }
    #[cfg(not(windows))]
    let _ = cached;
    o.open(path)
}

/// Opens a half-written target to go on writing (nothing is truncated).
pub fn open_resume(path: &std::path::Path) -> io::Result<File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_NO_BUFFERING;
        o.custom_flags(FILE_FLAG_NO_BUFFERING);
    }
    o.open(path)
}

/// Creates the target for the engine (unbuffered on Windows) and reserves
/// `len` bytes of disk space for it in one piece where the file system can.
pub fn create_write(path: &std::path::Path, len: u64) -> io::Result<File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_NO_BUFFERING;
        o.custom_flags(FILE_FLAG_NO_BUFFERING);
    }
    let f = o.open(path)?;
    #[cfg(windows)]
    win::reserve(&f, len);
    #[cfg(not(windows))]
    let _ = len;
    Ok(f)
}

#[cfg(windows)]
pub mod win {
    use std::ffi::OsString;
    use std::fs::File;
    use std::io;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{
        FileAllocationInfo, FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard,
        SetFileInformationByHandle, FILE_ALLOCATION_INFO, WIN32_FIND_STREAM_DATA,
    };

    /// Ask NTFS for the whole size up front (end of file stays at 0, so no
    /// zero-filling happens). Best effort: some file systems refuse.
    pub fn reserve(f: &File, len: u64) {
        let info = FILE_ALLOCATION_INFO {
            AllocationSize: len as i64,
        };
        unsafe {
            SetFileInformationByHandle(
                f.as_raw_handle() as _,
                FileAllocationInfo,
                &info as *const _ as *const _,
                std::mem::size_of::<FILE_ALLOCATION_INFO>() as u32,
            );
        }
    }

    /// Named data streams of a file, like ":Zone.Identifier" (the "downloaded
    /// from the internet" mark). The main stream is left out.
    pub fn named_streams(path: &Path) -> Vec<OsString> {
        let w = crate::paths::wide_verbatim(path);
        let mut out = Vec::new();
        unsafe {
            let mut data: WIN32_FIND_STREAM_DATA = std::mem::zeroed();
            let h = FindFirstStreamW(
                w.as_ptr(),
                FindStreamInfoStandard,
                &mut data as *mut _ as *mut _,
                0,
            );
            if h == INVALID_HANDLE_VALUE {
                return out;
            }
            loop {
                let name = &data.cStreamName;
                let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
                let s = String::from_utf16_lossy(&name[..end]);
                if s != "::$DATA" {
                    let short = s.strip_suffix(":$DATA").unwrap_or(&s);
                    let wide: Vec<u16> = short.encode_utf16().collect();
                    out.push(OsString::from_wide(&wide));
                }
                if FindNextStreamW(h, &mut data as *mut _ as *mut _) == 0 {
                    break;
                }
            }
            FindClose(h);
        }
        out
    }

    fn with_stream(path: &Path, stream: &OsString) -> PathBuf {
        let mut s = path.as_os_str().to_os_string();
        s.push(stream);
        PathBuf::from(s)
    }

    /// Copies every named stream. Any failure is returned, and the caller
    /// then lets the system engine do the whole file.
    pub fn copy_streams(src: &Path, dst: &Path) -> io::Result<()> {
        for st in named_streams(src) {
            let mut r = File::open(with_stream(src, &st))?;
            let mut w = File::create(with_stream(dst, &st))?;
            io::copy(&mut r, &mut w)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding() {
        assert_eq!(round_up(0), 0);
        assert_eq!(round_up(1), 4096);
        assert_eq!(round_up(4096), 4096);
        assert_eq!(round_up(4097), 8192);
    }

    #[test]
    fn block_flag() {
        let p = Plan::for_disks(false, false).with_block(3 << 20);
        assert_eq!(p.block, 3 << 20);
        assert_eq!(Plan::for_disks(false, false).with_block(1).block, 1 << 20);
        assert_eq!(Plan::for_disks(false, false).with_block(1 << 40).block, 256 << 20);
    }

    fn data(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i.wrapping_mul(2654435761) >> 7) as u8).collect()
    }

    fn run_pipeline(len: usize, block: usize, buffers: usize, readers: usize) {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        let want = data(len);
        std::fs::write(&a, &want).unwrap();
        let plan = Plan { engine: Engine::Darter, block, buffers, readers, one_at_a_time: false, cached_read: false };
        let sh = Shared::for_test(plan);
        let inputs: Vec<File> = (0..readers).map(|_| open_read(&a, false).unwrap()).collect();
        let out = create_write(&b, len as u64).unwrap();
        let mut added = 0;
        pipeline(&sh, &inputs, &out, len as u64, &plan, &mut added).unwrap();
        out.set_len(len as u64).unwrap();
        drop(out);
        assert_eq!(added, len as u64);
        assert!(std::fs::read(&b).unwrap() == want, "len {len} block {block} buffers {buffers} readers {readers}");
    }

    #[test]
    fn pipeline_sizes_and_shapes() {
        let k = 4096;
        for &len in &[0, 1, 4095, 4096, 4097, 3 * k * 16 + 123, 64 * k, 64 * k + 1, 1_000_003] {
            for &(buffers, readers) in &[(1, 1), (2, 1), (4, 2), (8, 4), (3, 8)] {
                run_pipeline(len, 16 * k, buffers, readers);
            }
        }
    }

    #[test]
    fn pipeline_stops() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::write(&a, data(1 << 20)).unwrap();
        let plan = Plan { engine: Engine::Darter, block: 4096, buffers: 4, readers: 2, one_at_a_time: false, cached_read: false };
        let sh = Shared::for_test(plan);
        sh.stop.store(true, Ordering::Relaxed);
        let inputs = [open_read(&a, false).unwrap(), open_read(&a, false).unwrap()];
        let out = create_write(&b, 1 << 20).unwrap();
        let mut added = 0;
        let e = pipeline(&sh, &inputs, &out, 1 << 20, &plan, &mut added).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Interrupted);
    }

    #[test]
    fn pipeline_short_source() {
        // The source says 2 MB but has 1 MB: an error, not a hang.
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::write(&a, data(1 << 20)).unwrap();
        let plan = Plan::for_disks(false, false).with_block(1 << 18);
        let sh = Shared::for_test(plan);
        let inputs = [open_read(&a, false).unwrap(), open_read(&a, false).unwrap()];
        let out = create_write(&b, 2 << 20).unwrap();
        let mut added = 0;
        assert!(pipeline(&sh, &inputs, &out, 2 << 20, &plan, &mut added).is_err());
    }

    #[test]
    fn pipeline_from_a_start_offset() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        let len = (3 << 20) + 123;
        let want = data(len);
        std::fs::write(&a, &want).unwrap();
        // The target already holds the first MB; the rest is written from there.
        let mut half = vec![0u8; 1 << 20];
        half.copy_from_slice(&want[..1 << 20]);
        std::fs::write(&b, &half).unwrap();
        let plan = Plan::for_disks(false, false).with_block(1 << 20);
        let sh = Shared::for_test(plan);
        let inputs = [open_read(&a, false).unwrap(), open_read(&a, false).unwrap()];
        let out = open_resume(&b).unwrap();
        let (mut added, mut written) = (1u64 << 20, 0);
        pipeline_from(&sh, &inputs, &out, len as u64, &plan, &mut added, 1 << 20, &mut written).unwrap();
        out.set_len(len as u64).unwrap();
        drop(out);
        assert_eq!(written, len as u64);
        assert_eq!(added, len as u64);
        assert!(std::fs::read(&b).unwrap() == want);
    }

    #[test]
    fn written_marks_the_complete_prefix_after_an_error() {
        // The source says 2 MB but has 1 MB: blocks before the hole are written, in order.
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        let want = data(1 << 20);
        std::fs::write(&a, &want).unwrap();
        let block = 1u64 << 18;
        let plan = Plan::for_disks(false, false).with_block(block);
        let sh = Shared::for_test(plan);
        let inputs = [open_read(&a, false).unwrap(), open_read(&a, false).unwrap()];
        let out = create_write(&b, 2 << 20).unwrap();
        let (mut added, mut written) = (0, 0);
        assert!(pipeline_from(&sh, &inputs, &out, 2 << 20, &plan, &mut added, 0, &mut written).is_err());
        drop(out);
        assert_eq!(written % plan.block as u64, 0);
        assert!(written <= 1 << 20);
        let got = std::fs::read(&b).unwrap();
        assert!(got.len() as u64 >= written);
        assert!(got[..written as usize] == want[..written as usize]);
    }

    #[test]
    fn plans() {
        assert_eq!(Plan::for_disks(true, true).buffers, 1);
        assert!(Plan::for_disks(true, false).one_at_a_time);
        assert!(!Plan::for_disks(false, false).one_at_a_time);
        assert!(!Plan::for_disks(false, true).one_at_a_time);
        assert!(Plan::for_disks(false, false).with_parallel(false).one_at_a_time);
        assert!(!Plan::for_disks(true, false).with_parallel(true).one_at_a_time);
        assert!(Plan::for_disks(false, true).cached_read);
        assert_eq!(Plan::for_disks(false, true).readers, 1);
        assert!(!Plan::for_disks(false, false).cached_read);
        let p = Plan::for_disks(false, false).with_cached_read(true);
        assert!(p.cached_read && p.readers == 1);
    }
}
