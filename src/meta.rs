//! Copy timestamps and attributes onto an already open destination file.

use std::fs::{File, Metadata};
use std::io;

#[cfg(windows)]
pub fn apply(dst: &File, src: &Metadata) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileBasicInfo, SetFileInformationByHandle, FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_HIDDEN,
        FILE_ATTRIBUTE_NOT_CONTENT_INDEXED, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM,
        FILE_BASIC_INFO,
    };
    // Only plain attributes; compression, sparse etc. are not copied.
    let keep = FILE_ATTRIBUTE_READONLY
        | FILE_ATTRIBUTE_HIDDEN
        | FILE_ATTRIBUTE_SYSTEM
        | FILE_ATTRIBUTE_ARCHIVE
        | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED;
    let info = FILE_BASIC_INFO {
        CreationTime: src.creation_time() as i64,
        LastAccessTime: src.last_access_time() as i64,
        LastWriteTime: src.last_write_time() as i64,
        ChangeTime: 0,
        // 0 means "leave as is", so fall back to NORMAL-like behaviour.
        FileAttributes: src.file_attributes() & keep,
    };
    // One call on the same handle: no second open of the file.
    let ok = unsafe {
        SetFileInformationByHandle(
            dst.as_raw_handle() as _,
            FileBasicInfo,
            &info as *const _ as *const _,
            std::mem::size_of::<FILE_BASIC_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn apply(dst: &File, src: &Metadata) -> io::Result<()> {
    let mut times = std::fs::FileTimes::new();
    if let Ok(m) = src.modified() {
        times = times.set_modified(m);
    }
    if let Ok(a) = src.accessed() {
        times = times.set_accessed(a);
    }
    dst.set_times(times)?;
    dst.set_permissions(src.permissions())
}

/// Make an existing destination writable again (for overwrite retries).
/// Clears read-only (and on Windows hidden/system, which also block overwrite).
/// Returns true if something was changed.
#[cfg(windows)]
pub fn clear_blocking_attrs(path: &std::path::Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{
        SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_SYSTEM,
    };
    let Ok(m) = std::fs::symlink_metadata(path) else {
        return false;
    };
    let block = FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
    let attrs = m.file_attributes();
    if attrs & block == 0 {
        return false;
    }
    let Ok(abs) = std::path::absolute(path) else {
        return false;
    };
    let mut new = attrs & !block & 0xFFFF;
    if new == 0 {
        new = FILE_ATTRIBUTE_NORMAL;
    }
    let w = crate::paths::wide_verbatim(&abs);
    unsafe { SetFileAttributesW(w.as_ptr(), new) != 0 }
}

#[cfg(not(windows))]
pub fn clear_blocking_attrs(path: &std::path::Path) -> bool {
    if let Ok(m) = std::fs::symlink_metadata(path) {
        let mut p = m.permissions();
        if p.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            return std::fs::set_permissions(path, p).is_ok();
        }
    }
    false
}
