//! Keeps the PC from going to sleep while something is copied. The screen may turn off.

/// Works from `new` until it is dropped, on the thread that made it.
pub struct Awake {
    // Not Send: Windows keeps this per thread.
    _thread: std::marker::PhantomData<*const ()>,
    #[cfg(windows)]
    mark: win::Mark,
}

impl Awake {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Awake {
        #[cfg(windows)]
        win::set(true);
        Awake {
            _thread: std::marker::PhantomData,
            #[cfg(windows)]
            mark: win::Mark::new(),
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            win::set(false);
            self.mark.close();
        }
    }
}

/// Is something being copied right now, by this or another Darter of this user?
pub fn someone_copies() -> bool {
    #[cfg(windows)]
    return win::marked();
    #[cfg(not(windows))]
    false
}

/// Puts off sleep once, as if a key had been pressed.
pub fn stay() {
    #[cfg(windows)]
    win::stay();
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_FILE_NOT_FOUND, HANDLE};
    use windows_sys::Win32::System::Threading::{CreateEventW, OpenEventW};
    use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};

    /// Returns what was set before.
    pub fn set(on: bool) -> u32 {
        unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) }
    }

    pub fn stay() {
        unsafe { SetThreadExecutionState(ES_SYSTEM_REQUIRED) };
    }

    /// A named object that is there as long as anybody copies.
    pub struct Mark(HANDLE);

    fn name() -> Vec<u16> {
        "Local\\DarterCopying\0".encode_utf16().collect()
    }

    impl Mark {
        pub fn new() -> Mark {
            Mark(unsafe { CreateEventW(std::ptr::null(), 1, 0, name().as_ptr()) })
        }
        pub fn close(&mut self) {
            if !self.0.is_null() {
                unsafe { CloseHandle(self.0) };
                self.0 = std::ptr::null_mut();
            }
        }
    }

    pub fn marked() -> bool {
        const SYNCHRONIZE: u32 = 0x0010_0000;
        unsafe {
            let h = OpenEventW(SYNCHRONIZE, 0, name().as_ptr());
            if h.is_null() {
                // Access denied: a Darter that runs as administrator made it.
                return GetLastError() != ERROR_FILE_NOT_FOUND;
            }
            CloseHandle(h);
            true
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn on_until_dropped() {
            let awake = crate::awake::Awake::new();
            assert_ne!(set(true) & ES_SYSTEM_REQUIRED, 0);
            assert!(crate::awake::someone_copies());
            drop(awake);
            assert_eq!(set(false) & ES_SYSTEM_REQUIRED, 0);
        }
    }
}
