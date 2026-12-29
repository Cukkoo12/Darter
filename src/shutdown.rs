//! Turns the PC off after a copy, when the user asked for it.
//!
//! Darter counts down itself and then asks Windows for a normal shutdown. `shutdown /t 60`
//! would close programs by force, also those with unsaved work.

/// Seconds in which the user can still cancel.
pub const SECONDS: u32 = 60;

#[derive(Debug, PartialEq)]
pub enum Step {
    /// Another copy of Darter is still going on.
    Waiting,
    /// This many seconds are left.
    Left(u32),
    Now,
}

/// To be asked once a second. It counts the calls, not the clock: a PC that was asleep in
/// between does not turn off the moment it wakes up.
pub struct Countdown {
    from: u32,
    left: u32,
}

impl Countdown {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Countdown {
        Countdown::from(seconds())
    }

    fn from(n: u32) -> Countdown {
        Countdown { from: n, left: n }
    }

    pub fn step(&mut self) -> Step {
        crate::awake::stay();
        self.next(crate::awake::someone_copies())
    }

    fn next(&mut self, busy: bool) -> Step {
        if busy {
            self.left = self.from;
            return Step::Waiting;
        }
        if self.left == 0 {
            return Step::Now;
        }
        self.left -= 1;
        Step::Left(self.left + 1)
    }
}

/// Test builds may count faster.
fn seconds() -> u32 {
    if cfg!(debug_assertions) {
        if let Some(n) = std::env::var("DARTER_TEST_SHUTDOWN_SECS").ok().and_then(|v| v.parse().ok()) {
            return n;
        }
    }
    SECONDS
}

/// Asks Windows to shut down. A program with unsaved work can still hold it up.
/// Test (debug) builds never do it; they write the file named in DARTER_TEST_SHUTDOWN_FILE.
pub fn now() -> Result<(), String> {
    if cfg!(debug_assertions) {
        if let Some(f) = std::env::var_os("DARTER_TEST_SHUTDOWN_FILE") {
            std::fs::write(f, "shutdown").map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    system_shutdown()
}

#[cfg(windows)]
fn system_shutdown() -> Result<(), String> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut buf = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let exe = std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])).join("shutdown.exe");
    let status = std::process::Command::new(exe)
        .args(["/s", "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| e.to_string())?;
    match status.code() {
        Some(0) => Ok(()),
        Some(c) => Err(std::io::Error::from_raw_os_error(c).to_string()),
        None => Err("shutdown.exe was stopped".into()),
    }
}

#[cfg(not(windows))]
fn system_shutdown() -> Result<(), String> {
    Err("only available on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_down_and_starts_over_after_another_copy() {
        let mut c = Countdown::from(2);
        assert_eq!(c.next(true), Step::Waiting);
        assert_eq!(c.next(false), Step::Left(2));
        assert_eq!(c.next(false), Step::Left(1));
        assert_eq!(c.next(true), Step::Waiting);
        assert_eq!(c.next(false), Step::Left(2));
        assert_eq!(c.next(false), Step::Left(1));
        assert_eq!(c.next(false), Step::Now);
    }
}
