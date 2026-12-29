//! Shared state.

use super::*;

pub(super) struct App {
    pub(super) text: Text,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) started: Instant,
    pub(super) from: String,
    pub(super) to: String,
    // Totals from the counting pass.
    pub(super) total_files: AtomicU64,
    pub(super) total_bytes: AtomicU64,
    pub(super) counted: AtomicBool,
    // Runs that have finished.
    pub(super) base_files: AtomicU64,
    pub(super) base_bytes: AtomicU64,
    pub(super) base_other: AtomicU64,
    // The run going on now.
    pub(super) cur: Mutex<Option<Arc<Stats>>>,
    pub(super) errors: Mutex<Vec<ErrorItem>>,
    pub(super) done: AtomicBool,
    // For speed and time left: (seconds, bytes done, progress 0..1).
    pub(super) samples: Mutex<Vec<(f64, u64, f64)>>,
    pub(super) shown: AtomicBool,
    pub(super) marquee: AtomicBool,
    pub(super) exit_code: AtomicI32,
    /// Arguments to run this paste again with administrator permission
    /// (None when already running as administrator). The second one also turns the PC off.
    pub(super) admin_args: Option<[Vec<u16>; 2]>,
    /// The user chose to continue as administrator: start that when the copy stops.
    pub(super) elevate: AtomicBool,
    /// The administrator copy has started; this window just closes.
    pub(super) handed_over: AtomicBool,
    /// The path that needed administrator permission (for the summary if it is refused).
    pub(super) elevate_path: Mutex<Option<PathBuf>>,
    /// Counting down to turn the PC off.
    pub(super) countdown: Mutex<Option<shutdown::Countdown>>,
}

/// One question on the screen at a time.
pub(super) static DIALOG: Mutex<()> = Mutex::new(());

pub(super) static APP: OnceLock<App> = OnceLock::new();
pub(super) fn app() -> &'static App {
    APP.get().unwrap()
}

// Window handles, stored as integers.
pub(super) static H_MAIN: AtomicIsize = AtomicIsize::new(0);
pub(super) static H_TITLE: AtomicIsize = AtomicIsize::new(0);
pub(super) static H_PCT: AtomicIsize = AtomicIsize::new(0);
pub(super) static H_BAR: AtomicIsize = AtomicIsize::new(0);
pub(super) static H_SPEED: AtomicIsize = AtomicIsize::new(0);
pub(super) static H_NAME: AtomicIsize = AtomicIsize::new(0);
pub(super) static H_LEFT: AtomicIsize = AtomicIsize::new(0);
pub(super) static H_ITEMS: AtomicIsize = AtomicIsize::new(0);
pub(super) static H_ERRS: AtomicIsize = AtomicIsize::new(0);
pub(super) static H_BTN: AtomicIsize = AtomicIsize::new(0);
pub(super) static H_OFF: AtomicIsize = AtomicIsize::new(0);

pub(super) fn h(a: &AtomicIsize) -> HWND {
    a.load(Ordering::Relaxed) as HWND
}

pub(super) const WM_DONE: u32 = WM_APP + 1;
pub(super) const TIMER_ID: usize = 1;
pub(super) const TIMER_OFF: usize = 2;
pub(super) const ID_OFF: usize = 3;
pub(super) const ID_BUTTON: usize = 2; // IDCANCEL: Esc and the button do the same.
/// Each file counts as this many bytes in the progress bar, because
/// opening and closing a small file costs about as much as moving this much data.
pub(super) const FILE_WEIGHT: f64 = 256.0 * 1024.0;

pub(super) fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub(super) fn set_text(hw: HWND, s: &str) {
    let w = wide(s);
    unsafe { SetWindowTextW(hw, w.as_ptr()) };
}

pub(super) fn message_box(text: &str, caption: &str, flags: u32) {
    let t = wide(text);
    let c = wide(caption);
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), flags) };
}

pub(super) fn folder_label(p: &std::path::Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}
