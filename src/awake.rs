//! Keeps the PC from going to sleep while something is copied. The screen may turn off.

/// Works from `new` until it is dropped, on the thread that made it.
pub struct Awake {
    // Not Send: Windows keeps this per thread.
    _thread: std::marker::PhantomData<*const ()>,
}

impl Awake {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Awake {
        #[cfg(windows)]
        win::set(true);
        Awake { _thread: std::marker::PhantomData }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        #[cfg(windows)]
        win::set(false);
    }
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};

    /// Returns what was set before.
    pub fn set(on: bool) -> u32 {
        unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn on_until_dropped() {
            let awake = crate::awake::Awake::new();
            assert_ne!(set(true) & ES_SYSTEM_REQUIRED, 0);
            drop(awake);
            assert_eq!(set(false) & ES_SYSTEM_REQUIRED, 0);
        }
    }
}
