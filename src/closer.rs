//! Closing written files. On Windows a close can take milliseconds
//! (antivirus scans on close), so each copy worker closes its own files.

use std::fs::File;
use std::io;

#[cfg(windows)]
pub fn close(file: File) -> io::Result<()> {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::Foundation::CloseHandle;
    let h = file.into_raw_handle();
    if unsafe { CloseHandle(h as _) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn close(file: File) -> io::Result<()> {
    drop(file);
    Ok(())
}
