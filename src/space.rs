//! Says early that the destination is too small, instead of after filling it.
//! Only for a new destination on a plain local volume: replaced files, compressed
//! folders and block cloning need less space than the files add up to.

use crate::engine::{Mode, OnError, Shared};
use crate::{disk, walk};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The error given to `ErrorAsk` (inside an `io::Error`).
#[derive(Debug, Clone, Copy)]
pub struct NoSpace {
    pub needed: u64,
    pub free: u64,
}

impl NoSpace {
    pub fn needed_mb(&self) -> u64 {
        self.needed.div_ceil(1 << 20)
    }
    pub fn free_mb(&self) -> u64 {
        self.free >> 20
    }
}

impl std::fmt::Display for NoSpace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "not enough free space: {} MB needed, {} MB free", self.needed_mb(), self.free_mb())
    }
}

impl std::error::Error for NoSpace {}

/// The destination folder, which exists by now.
fn folder(sh: &Shared) -> PathBuf {
    if sh.dst_root.is_dir() {
        sh.dst_root.clone()
    } else {
        sh.dst_root.parent().map(PathBuf::from).unwrap_or_default()
    }
}

/// Free space, or None where comparing it with the size of the files would mislead.
pub fn free_for(sh: &Shared) -> Option<u64> {
    debug_assert!(sh.opts.mode == Mode::Copy);
    let dir = folder(sh);
    if !disk::plain_local_volume(&dir) {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_COMPRESSED;
        if std::fs::metadata(&dir).ok()?.file_attributes() & FILE_ATTRIBUTE_COMPRESSED != 0 {
            return None;
        }
    }
    disk::free_space(&dir)
}

/// Adds up the source while it is being copied. `stop`: the copy is over.
pub fn count_and_check(sh: &Shared, free: u64, stop: &AtomicBool) {
    let (files, bytes) = (AtomicU64::new(0), AtomicU64::new(0));
    walk::count(std::slice::from_ref(&sh.src_root), &files, &bytes, stop);
    if !stop.load(Ordering::Relaxed) && !sh.stopped() {
        check(sh, bytes.load(Ordering::Relaxed), free);
    }
}

/// `free`: what was free before the first byte was written.
pub fn check(sh: &Shared, needed: u64, mut free: u64) {
    sh.asking_space.store(needed > free, Ordering::Relaxed);
    while needed > free {
        let before = disk::free_space(&folder(sh)).unwrap_or(0);
        let e = NoSpace { needed, free };
        let err = io::Error::new(io::ErrorKind::StorageFull, e);
        match sh.fail(&sh.src_root, &err, e.to_string(), true) {
            // Only what was freed since the question counts: the copy itself has used some.
            OnError::Retry => {
                let now = disk::free_space(&folder(sh)).unwrap_or(0);
                free = free.saturating_add(now.saturating_sub(before));
            }
            OnError::Skip => {
                sh.no_space.store(true, Ordering::Relaxed);
                break;
            }
            OnError::Cancel => break,
        }
    }
    sh.asking_space.store(false, Ordering::Relaxed);
}
