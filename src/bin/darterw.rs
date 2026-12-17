//! darterw.exe: the copy window used by the "Paste with Darter" menu.
//! Same engine as darter.exe, but shows a window with progress, speed,
//! the current file and a Cancel button instead of a console.
//!
//! Usage: darterw --paste FOLDER
//!        darterw --paste-item %I   (the item Explorer's menu was opened on: a
//!        folder, a drive or a folder inside a phone)
//!        Files copied in a phone folder (Ctrl+C there puts no file paths on the clipboard)
//!        are pulled from the phone into the folder.
//!        darterw --paste FOLDER --admin ITEM...   (run again with administrator
//!        permission: copies ITEM... and skips what is already there unchanged)

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("darterw is the Windows copy window; use darter on this system.");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    std::process::exit(win::main());
}

#[cfg(windows)]
mod win {
    use darter::engine::{ErrorItem, Stats};
    use darter::{report::human_bytes, shell, walk};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::Instant;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateFontIndirectW, GetDC, GetDeviceCaps, GetSysColor, GetSysColorBrush, ReleaseDC,
        SetBkColor, COLOR_WINDOW, HDC, LOGPIXELSY,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Controls::{
        InitCommonControlsEx, ICC_PROGRESS_CLASS, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
    use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    // ---------- text ----------

    struct Text {
        tr: bool,
    }

    impl Text {
        fn t<'a>(&self, tr: &'a str, en: &'a str) -> &'a str {
            if self.tr {
                tr
            } else {
                en
            }
        }
        fn int(&self, n: u64) -> String {
            let s = n.to_string();
            let sep = if self.tr { '.' } else { ',' };
            let mut out = String::new();
            for (i, c) in s.chars().enumerate() {
                if i > 0 && (s.len() - i) % 3 == 0 {
                    out.push(sep);
                }
                out.push(c);
            }
            out
        }
        fn num(&self, v: f64) -> String {
            let s = format!("{v:.1}");
            if self.tr {
                s.replace('.', ",")
            } else {
                s
            }
        }
        fn size(&self, b: u64) -> String {
            let s = human_bytes(b);
            if self.tr {
                s.replace('.', ",")
            } else {
                s
            }
        }
        fn pct(&self, p: u32) -> String {
            if self.tr {
                format!("%{p} tamamlandı")
            } else {
                format!("{p}% complete")
            }
        }
        fn eta(&self, secs: f64) -> String {
            let s = secs.round().max(1.0) as u64;
            let (n, tr, en) = if s < 60 {
                (s, "saniye", if s == 1 { "second" } else { "seconds" })
            } else if s < 3600 {
                let m = (s + 30) / 60;
                (m, "dakika", if m == 1 { "minute" } else { "minutes" })
            } else {
                let h = (s + 1800) / 3600;
                (h, "saat", if h == 1 { "hour" } else { "hours" })
            };
            if self.tr {
                format!("Kalan süre: Yaklaşık {n} {tr}")
            } else {
                format!("Time remaining: About {n} {en}")
            }
        }
    }

    // ---------- shared state ----------

    struct App {
        text: Text,
        stop: Arc<AtomicBool>,
        started: Instant,
        from: String,
        to: String,
        // Totals from the counting pass.
        total_files: AtomicU64,
        total_bytes: AtomicU64,
        counted: AtomicBool,
        // Runs that have finished.
        base_files: AtomicU64,
        base_bytes: AtomicU64,
        base_other: AtomicU64,
        // The run going on now.
        cur: Mutex<Option<Arc<Stats>>>,
        errors: Mutex<Vec<ErrorItem>>,
        done: AtomicBool,
        // For speed and time left: (seconds, bytes done, progress 0..1).
        samples: Mutex<Vec<(f64, u64, f64)>>,
        shown: AtomicBool,
        marquee: AtomicBool,
        exit_code: AtomicI32,
        /// Arguments to run this paste again with administrator permission
        /// (None when already running as administrator).
        admin_args: Option<Vec<u16>>,
        /// The user chose to continue as administrator: start that when the copy stops.
        elevate: AtomicBool,
        /// The administrator copy has started; this window just closes.
        handed_over: AtomicBool,
        /// The path that needed administrator permission (for the summary if it is refused).
        elevate_path: Mutex<Option<PathBuf>>,
    }

    /// One question on the screen at a time.
    static DIALOG: Mutex<()> = Mutex::new(());

    static APP: OnceLock<App> = OnceLock::new();
    fn app() -> &'static App {
        APP.get().unwrap()
    }

    // Window handles, stored as integers.
    static H_MAIN: AtomicIsize = AtomicIsize::new(0);
    static H_TITLE: AtomicIsize = AtomicIsize::new(0);
    static H_PCT: AtomicIsize = AtomicIsize::new(0);
    static H_BAR: AtomicIsize = AtomicIsize::new(0);
    static H_SPEED: AtomicIsize = AtomicIsize::new(0);
    static H_NAME: AtomicIsize = AtomicIsize::new(0);
    static H_LEFT: AtomicIsize = AtomicIsize::new(0);
    static H_ITEMS: AtomicIsize = AtomicIsize::new(0);
    static H_ERRS: AtomicIsize = AtomicIsize::new(0);
    static H_BTN: AtomicIsize = AtomicIsize::new(0);

    fn h(a: &AtomicIsize) -> HWND {
        a.load(Ordering::Relaxed) as HWND
    }

    const WM_DONE: u32 = WM_APP + 1;
    const TIMER_ID: usize = 1;
    const ID_BUTTON: usize = 2; // IDCANCEL: Esc and the button do the same.
    /// Each file counts as this many bytes in the progress bar, because
    /// opening and closing a small file costs about as much as moving this much data.
    const FILE_WEIGHT: f64 = 256.0 * 1024.0;

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    fn set_text(hw: HWND, s: &str) {
        let w = wide(s);
        unsafe { SetWindowTextW(hw, w.as_ptr()) };
    }

    fn message_box(text: &str, caption: &str, flags: u32) {
        let t = wide(text);
        let c = wide(caption);
        unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), flags) };
    }

    fn folder_label(p: &std::path::Path) -> String {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.display().to_string())
    }

    // ---------- entry ----------

    pub fn main() -> i32 {
        let tr = unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x1f;
        let text = Text { tr };

        // darterw --paste FOLDER  (a bare FOLDER works too)
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let mut admin_items: Option<Vec<PathBuf>> = None;
        let mut phone: Option<darter::phone::ShellTarget> = None;
        let dest = match args.as_slice() {
            [flag, token] if flag == "--paste-item" => match shell::clicked_item(&token.to_string_lossy()) {
                Ok(shell::ClickedItem::Folder(p)) => p,
                Ok(shell::ClickedItem::Phone(t)) => {
                    phone = Some(t);
                    PathBuf::new()
                }
                Ok(shell::ClickedItem::Other(name)) => {
                    let msg = if text.tr {
                        format!("\"{name}\" içine yapıştırılamaz. Bir klasöre, sürücüye ya da telefondaki bir klasöre sağ tıklayın.")
                    } else {
                        format!("Cannot paste into \"{name}\". Right-click a folder, a drive or a folder on a phone.")
                    };
                    message_box(&msg, "Darter", MB_OK | MB_ICONINFORMATION);
                    return 2;
                }
                Err(e) => {
                    message_box(&e, "Darter", MB_OK | MB_ICONWARNING);
                    return 2;
                }
            },
            [flag, d] if flag == "--paste" => PathBuf::from(d),
            [d] if d != "--paste" => PathBuf::from(d),
            [flag, d, admin, rest @ ..] if flag == "--paste" && admin == "--admin" && !rest.is_empty() => {
                admin_items = Some(rest.iter().map(PathBuf::from).collect());
                PathBuf::from(d)
            }
            _ => {
                message_box(
                    text.t(
                        "Kullanım: darterw --paste KLASÖR\nBu program sağ tık menüsündeki \"Darter ile yapıştır\" için.",
                        "Usage: darterw --paste FOLDER\nThis program is for \"Paste with Darter\" in the right-click menu.",
                    ),
                    "Darter",
                    MB_OK | MB_ICONINFORMATION,
                );
                return 2;
            }
        };
        let dest = shell::fix_explorer_dir(&dest);

        let again_as_admin = admin_items.is_some();
        // Files copied on a phone: Explorer puts no paths on the clipboard for them.
        let mut pull: Vec<darter::phone::ShellTarget> = Vec::new();
        let clip = match admin_items.map(Ok).unwrap_or_else(shell::clipboard_paths) {
            Err(e) if e.contains("no files") && !again_as_admin => match shell::clipboard_phone_items() {
                Ok(v) if !v.is_empty() => {
                    pull = v;
                    Ok(Vec::new())
                }
                _ => Err(e),
            },
            r => r,
        };
        let items = match clip {
            Ok(v) => v,
            Err(e) => {
                let msg = if e.contains("busy") {
                    text.t("Pano şu an meşgul. Lütfen tekrar deneyin.", "The clipboard is busy. Please try again.").to_string()
                } else if e.contains("no files") {
                    text.t(
                        "Panoda dosya yok. Önce Explorer'da dosya ya da klasörleri kopyalayın (Ctrl+C).",
                        "There are no files on the clipboard. Copy files or folders in Explorer first (Ctrl+C).",
                    )
                    .to_string()
                } else {
                    e
                };
                message_box(&msg, "Darter", MB_OK | MB_ICONWARNING);
                return 2;
            }
        };
        if !pull.is_empty() && phone.is_some() {
            message_box(
                text.t(
                    "Telefondan telefona yapıştırma desteklenmiyor. Dosyaları önce bilgisayardaki bir klasöre yapıştırın.",
                    "Pasting from a phone onto a phone is not supported. Paste the files into a folder on the PC first.",
                ),
                "Darter",
                MB_OK | MB_ICONINFORMATION,
            );
            return 2;
        }
        let plan = match &phone {
            _ if !pull.is_empty() => shell::PastePlan::default(),
            Some(_) => shell::PastePlan {
                jobs: items.iter().map(|p| (p.clone(), PathBuf::new())).collect(),
                skipped: Vec::new(),
            },
            None => shell::paste_plan(&items, &dest),
        };

        let from = match pull.first() {
            // The phone folder the files were copied in.
            Some(t) => t
                .folders
                .len()
                .checked_sub(2)
                .and_then(|i| t.folders.get(i))
                .or(t.storage_name.as_ref())
                .unwrap_or(&t.device_name)
                .clone(),
            None => items
                .first()
                .and_then(|p| p.parent())
                .map(folder_label)
                .unwrap_or_default(),
        };
        let to = match &phone {
            Some(t) => t
                .folders
                .last()
                .or(t.storage_name.as_ref())
                .unwrap_or(&t.device_name)
                .clone(),
            None => folder_label(&dest),
        };

        let stop = Arc::new(AtomicBool::new(false));
        let _ = APP.set(App {
            text,
            stop: stop.clone(),
            started: Instant::now(),
            from,
            to,
            total_files: AtomicU64::new(0),
            total_bytes: AtomicU64::new(0),
            counted: AtomicBool::new(false),
            base_files: AtomicU64::new(0),
            base_bytes: AtomicU64::new(0),
            base_other: AtomicU64::new(0),
            cur: Mutex::new(None),
            errors: Mutex::new(plan.skipped.clone()),
            done: AtomicBool::new(false),
            samples: Mutex::new(Vec::new()),
            shown: AtomicBool::new(false),
            marquee: AtomicBool::new(true),
            exit_code: AtomicI32::new(0),
            admin_args: if phone.is_some() || !pull.is_empty() || unsafe { IsUserAnAdmin() } != 0 {
                None
            } else {
                admin_command(&dest, &items)
            },
            elevate: AtomicBool::new(false),
            handed_over: AtomicBool::new(false),
            elevate_path: Mutex::new(None),
        });

        if let Err(code) = create_window() {
            return code;
        }

        // Count the total in the background, so the bar can show a percentage.
        // (A copy from the phone counts its own total once it has listed the phone's folders.)
        if pull.is_empty() {
            let srcs: Vec<PathBuf> = plan.jobs.iter().map(|(s, _)| s.clone()).collect();
            std::thread::spawn(move || {
                let a = app();
                walk::count(&srcs, &a.total_files, &a.total_bytes, &a.stop);
                a.counted.store(true, Ordering::Relaxed);
            });
        }

        // Copy in the background.
        let jobs = plan.jobs;
        let asker = Arc::new(Asker::default());
        let err_asker = Arc::new(ErrAsker::default());
        if !pull.is_empty() {
            std::thread::spawn(move || {
                copy_from_phone(&pull, &dest, &err_asker);
                let a = app();
                a.done.store(true, Ordering::Relaxed);
                unsafe { PostMessageW(h(&H_MAIN), WM_DONE, 0, 0) };
            });
            return message_loop();
        }
        if let Some(target) = phone {
            std::thread::spawn(move || {
                copy_to_phone(&target, &items, &err_asker);
                let a = app();
                a.done.store(true, Ordering::Relaxed);
                unsafe { PostMessageW(h(&H_MAIN), WM_DONE, 0, 0) };
            });
            return message_loop();
        }
        std::thread::spawn(move || {
            let a = app();
            for (src, dst) in jobs {
                if a.stop.load(Ordering::Relaxed) {
                    break;
                }
                let stats = Arc::new(Stats::default());
                *a.cur.lock().unwrap() = Some(stats.clone());
                let mut opts = shell::paste_options(src.clone(), dst);
                opts.stats = Some(stats);
                opts.on_conflict = Some(darter::ConflictHook(asker.clone()));
                opts.on_error = Some(darter::ErrorHook(err_asker.clone()));
                // Run again as administrator: what the first run copied is skipped quietly.
                opts.update = again_as_admin;
                let result = darter::run(opts, a.stop.clone());
                // Move the finished run into the totals in one step.
                let mut cur = a.cur.lock().unwrap();
                match result {
                    Ok(sum) => {
                        a.base_files.fetch_add(sum.files, Ordering::Relaxed);
                        a.base_bytes.fetch_add(sum.bytes, Ordering::Relaxed);
                        a.base_other
                            .fetch_add(sum.skipped + sum.errors.len() as u64, Ordering::Relaxed);
                        a.errors.lock().unwrap().extend(sum.errors);
                    }
                    Err(e) => a.errors.lock().unwrap().push(ErrorItem {
                        path: src,
                        message: format!("{e:#}"),
                    }),
                }
                *cur = None;
            }
            a.done.store(true, Ordering::Relaxed);
            unsafe { PostMessageW(h(&H_MAIN), WM_DONE, 0, 0) };
        });

        message_loop()
    }

    fn message_loop() -> i32 {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if IsDialogMessageW(h(&H_MAIN), &msg) == 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        app().exit_code.load(Ordering::Relaxed)
    }

    // ---------- pasting onto a phone ----------

    /// Copies `items` into the phone folder over MTP (the way that was about
    /// 4.6 times faster than Explorer in the phone test).
    fn copy_to_phone(target: &darter::phone::ShellTarget, items: &[PathBuf], err_asker: &ErrAsker) {
        let a = app();
        let t = &a.text;
        let stats = Arc::new(Stats::default());
        *a.cur.lock().unwrap() = Some(stats.clone());
        match darter::phone::open_target(target) {
            Ok(opened) => {
                let asker = PhoneAsker::default();
                let mut job = darter::phone::PhoneCopy::new(&opened.fs, &stats, &a.stop);
                job.on_conflict = Some(&asker);
                job.on_error = Some(err_asker);
                let sum = job.run(items, opened.folder, &opened.folder_name);
                let mut cur = a.cur.lock().unwrap();
                a.base_files.fetch_add(sum.files, Ordering::Relaxed);
                a.base_bytes.fetch_add(sum.bytes, Ordering::Relaxed);
                a.base_other.fetch_add(sum.skipped + sum.errors.len() as u64, Ordering::Relaxed);
                a.errors.lock().unwrap().extend(sum.errors);
                *cur = None;
            }
            Err(e) => {
                let message = if t.tr {
                    format!(
                        "Telefona bağlanılamadı ({e}). Telefonun kilidi açık olsun ve USB ayarı \"Dosya aktarımı\" seçili olsun."
                    )
                } else {
                    format!("Could not connect to the phone ({e}). Unlock the phone and set USB to \"File transfer\".")
                };
                *a.cur.lock().unwrap() = None;
                a.errors.lock().unwrap().push(ErrorItem {
                    path: PathBuf::from(&target.device_name),
                    message,
                });
            }
        }
    }

    /// Copies the items copied on the phone into the folder `dest`.
    fn copy_from_phone(items: &[darter::phone::ShellTarget], dest: &std::path::Path, err_asker: &ErrAsker) {
        let a = app();
        let t = &a.text;
        let stats = Arc::new(Stats::default());
        *a.cur.lock().unwrap() = Some(stats.clone());
        match darter::phone::open_items(items) {
            Ok(opened) => {
                let missing = opened.missing.len() as u64;
                {
                    let mut errs = a.errors.lock().unwrap();
                    for name in &opened.missing {
                        errs.push(ErrorItem {
                            path: PathBuf::from(name),
                            message: t
                                .t("telefonda bulunamadı (taşınmış ya da silinmiş olabilir)", "not found on the phone (it may have been moved or deleted)")
                                .into(),
                        });
                    }
                }
                a.base_other.fetch_add(missing, Ordering::Relaxed);
                let asker = PullAsker::default();
                let mut job = darter::phone::PhonePull::new(&opened.fs, &stats, &a.stop);
                job.on_conflict = Some(&asker);
                job.on_error = Some(err_asker);
                let sum = job.run(&opened.items, dest, &|files, bytes| {
                    a.total_files.store(files + missing, Ordering::Relaxed);
                    a.total_bytes.store(bytes, Ordering::Relaxed);
                    a.counted.store(true, Ordering::Relaxed);
                });
                let mut cur = a.cur.lock().unwrap();
                a.base_files.fetch_add(sum.files, Ordering::Relaxed);
                a.base_bytes.fetch_add(sum.bytes, Ordering::Relaxed);
                a.base_other.fetch_add(sum.skipped + sum.errors.len() as u64, Ordering::Relaxed);
                a.errors.lock().unwrap().extend(sum.errors);
                *cur = None;
            }
            Err(e) => {
                let device = items.first().map(|i| i.device_name.clone()).unwrap_or_default();
                let message = if e.kind() == std::io::ErrorKind::InvalidInput {
                    if t.tr {
                        format!("Telefonda kopyalananlar okunamadı ({e}). Bir klasörün içindeki dosya ya da klasörleri kopyalayın.")
                    } else {
                        format!("Could not read what was copied on the phone ({e}). Copy files or folders inside a folder.")
                    }
                } else if t.tr {
                    format!(
                        "Telefona bağlanılamadı ({e}). Telefonun kilidi açık olsun ve USB ayarı \"Dosya aktarımı\" seçili olsun."
                    )
                } else {
                    format!("Could not connect to the phone ({e}). Unlock the phone and set USB to \"File transfer\".")
                };
                *a.cur.lock().unwrap() = None;
                a.errors.lock().unwrap().push(ErrorItem {
                    path: PathBuf::from(device),
                    message,
                });
            }
        }
    }

    /// The same-name question for a file copied from the phone into a folder on the PC.
    #[derive(Default)]
    struct PullAsker {
        for_all: Mutex<Option<darter::Conflict>>,
    }

    impl darter::phone::PullConflictAsk for PullAsker {
        fn ask(
            &self,
            dst: &std::path::Path,
            src_size: u64,
            src_modified: Option<std::time::SystemTime>,
            dst_meta: &std::fs::Metadata,
        ) -> darter::Conflict {
            let _one = DIALOG.lock().unwrap_or_else(|e| e.into_inner());
            let mut all = self.for_all.lock().unwrap();
            if let Some(c) = *all {
                return c;
            }
            if app().stop.load(Ordering::Relaxed) {
                return darter::Conflict::Cancel;
            }
            let (answer, same_for_rest) = conflict_dialog(dst, (src_size, src_modified), dst_meta);
            if answer == darter::Conflict::Cancel {
                on_button();
            } else if same_for_rest {
                *all = Some(answer);
            }
            answer
        }
    }

    /// The same-name question for a file on the phone.
    #[derive(Default)]
    struct PhoneAsker {
        for_all: Mutex<Option<darter::Conflict>>,
    }

    impl darter::phone::PhoneConflictAsk for PhoneAsker {
        fn ask(
            &self,
            _src: &std::path::Path,
            folder: &str,
            name: &str,
            other: &str,
            src_size: u64,
            dst_size: u64,
        ) -> darter::Conflict {
            let _one = DIALOG.lock().unwrap_or_else(|e| e.into_inner());
            let mut all = self.for_all.lock().unwrap();
            if let Some(c) = *all {
                return c;
            }
            if app().stop.load(Ordering::Relaxed) {
                return darter::Conflict::Cancel;
            }
            let (answer, same_for_rest) =
                conflict_dialog_parts(name, folder, other, (src_size, false), (dst_size, false));
            if answer == darter::Conflict::Cancel {
                on_button();
            } else if same_for_rest {
                *all = Some(answer);
            }
            answer
        }
    }

    // ---------- window ----------

    fn create_window() -> Result<(), i32> {
        unsafe {
            let icc = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_PROGRESS_CLASS | ICC_STANDARD_CLASSES,
            };
            InitCommonControlsEx(&icc);

            let inst = GetModuleHandleW(std::ptr::null());
            let class = wide("DarterCopyWindow");
            let icon_big = LoadImageW(
                inst,
                1 as _,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXICON),
                GetSystemMetrics(SM_CYICON),
                0,
            );
            let icon_small = LoadImageW(
                inst,
                1 as _,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                0,
            );
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: inst,
                hIcon: icon_big as _,
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: GetSysColorBrush(COLOR_WINDOW),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
                hIconSm: icon_small as _,
            };
            if RegisterClassExW(&wc) == 0 {
                return Err(2);
            }

            // Scale the layout for the screen's DPI (the manifest makes us DPI aware).
            let dc = GetDC(std::ptr::null_mut());
            let dpi = GetDeviceCaps(dc, LOGPIXELSY as _).max(96);
            ReleaseDC(std::ptr::null_mut(), dc);
            let s = |v: i32| v * dpi / 96;

            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: s(460),
                bottom: s(244),
            };
            AdjustWindowRectEx(&mut rc, style, 0, 0);
            let (w, hgt) = (rc.right - rc.left, rc.bottom - rc.top);
            let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
            let y = (GetSystemMetrics(SM_CYSCREEN) - hgt) / 3;
            let a = app();
            let title = wide(&format!("{} - Darter", a.text.t("Kopyalanıyor", "Copying")));
            let main = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                style,
                x,
                y,
                w,
                hgt,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                inst,
                std::ptr::null(),
            );
            if main.is_null() {
                return Err(2);
            }
            H_MAIN.store(main as isize, Ordering::Relaxed);

            // Fonts: the system message font, and a larger one for the percentage.
            let mut ncm: NONCLIENTMETRICSW = std::mem::zeroed();
            ncm.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
            SystemParametersInfoW(
                SPI_GETNONCLIENTMETRICS,
                ncm.cbSize,
                &mut ncm as *mut _ as _,
                0,
            );
            let font = CreateFontIndirectW(&ncm.lfMessageFont);
            let mut big = ncm.lfMessageFont;
            big.lfHeight = big.lfHeight * 3 / 2;
            let big_font = CreateFontIndirectW(&big);

            let child = |cls: &str, txt: &str, st: u32, x: i32, y: i32, cw: i32, ch: i32, id: usize, f| {
                let c = wide(cls);
                let t = wide(txt);
                let hw = CreateWindowExW(
                    0,
                    c.as_ptr(),
                    t.as_ptr(),
                    WS_CHILD | WS_VISIBLE | st,
                    s(x),
                    s(y),
                    s(cw),
                    s(ch),
                    main,
                    id as _,
                    inst,
                    std::ptr::null(),
                );
                SendMessageW(hw, WM_SETFONT, f as usize, 1);
                hw as isize
            };
            const SS_NOPREFIX: u32 = 0x80;
            const SS_ENDELLIPSIS: u32 = 0x4000;
            const SS_PATHELLIPSIS: u32 = 0x8000;
            const PBS_MARQUEE: u32 = 0x08;
            const ES_MULTILINE: u32 = 0x4;
            const ES_READONLY: u32 = 0x800;
            const ES_AUTOVSCROLL: u32 = 0x40;
            const BS_DEFPUSHBUTTON: u32 = 0x1;

            let st = SS_NOPREFIX | SS_ENDELLIPSIS;
            let first = format!(
                "{}: {} → {}",
                a.text.t("Kopyalanıyor", "Copying"),
                a.from,
                a.to
            );
            H_TITLE.store(child("STATIC", &first, SS_NOPREFIX | SS_PATHELLIPSIS, 16, 14, 428, 20, 0, font), Ordering::Relaxed);
            H_PCT.store(child("STATIC", a.text.t("Hesaplanıyor…", "Calculating…"), st, 16, 38, 428, 30, 0, big_font), Ordering::Relaxed);
            let bar = child("msctls_progress32", "", PBS_MARQUEE, 16, 74, 428, 18, 0, font);
            H_BAR.store(bar, Ordering::Relaxed);
            SendMessageW(bar as HWND, PBM_SETMARQUEE_MSG, 1, 30);
            H_SPEED.store(child("STATIC", "", st, 16, 102, 428, 20, 0, font), Ordering::Relaxed);
            H_NAME.store(child("STATIC", "", st, 16, 124, 428, 20, 0, font), Ordering::Relaxed);
            H_LEFT.store(child("STATIC", "", st, 16, 146, 428, 20, 0, font), Ordering::Relaxed);
            H_ITEMS.store(child("STATIC", "", st, 16, 168, 428, 20, 0, font), Ordering::Relaxed);
            let errs = child(
                "EDIT",
                "",
                WS_VSCROLL | WS_BORDER | ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL,
                16,
                102,
                428,
                88,
                0,
                font,
            );
            ShowWindow(errs as HWND, SW_HIDE);
            H_ERRS.store(errs, Ordering::Relaxed);
            H_BTN.store(
                child("BUTTON", a.text.t("İptal", "Cancel"), WS_TABSTOP | BS_DEFPUSHBUTTON, 356, 204, 88, 28, ID_BUTTON, font),
                Ordering::Relaxed,
            );

            SetTimer(main, TIMER_ID, 200, None);
        }
        Ok(())
    }

    // PBM_* values (WM_USER based).
    const PBM_SETRANGE32_MSG: u32 = WM_USER + 6;
    const PBM_SETPOS_MSG: u32 = WM_USER + 2;
    const PBM_SETMARQUEE_MSG: u32 = WM_USER + 10;

    unsafe extern "system" fn wnd_proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_TIMER => {
                tick();
                0
            }
            WM_COMMAND => {
                if (wp & 0xffff) == ID_BUTTON {
                    on_button();
                }
                0
            }
            WM_CLOSE => {
                // Closing the window while copying cancels the copy.
                on_button();
                0
            }
            WM_DONE => {
                finish();
                0
            }
            WM_CTLCOLORSTATIC => {
                SetBkColor(wp as HDC, GetSysColor(COLOR_WINDOW));
                GetSysColorBrush(COLOR_WINDOW) as LRESULT
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hw, msg, wp, lp),
        }
    }

    fn on_button() {
        let a = app();
        if a.done.load(Ordering::Relaxed) {
            unsafe { DestroyWindow(h(&H_MAIN)) };
        } else if !a.stop.swap(true, Ordering::Relaxed) {
            set_text(h(&H_BTN), a.text.t("İptal ediliyor…", "Cancelling…"));
            unsafe { EnableWindow(h(&H_BTN), 0) };
        }
    }

    /// Files done (copied, skipped or failed) and bytes copied so far.
    fn done_counts() -> (u64, u64) {
        let a = app();
        let cur = a.cur.lock().unwrap();
        let mut files = a.base_files.load(Ordering::Relaxed) + a.base_other.load(Ordering::Relaxed);
        let mut bytes = a.base_bytes.load(Ordering::Relaxed);
        if let Some(s) = cur.as_ref() {
            files += s.files.load(Ordering::Relaxed)
                + s.skipped.load(Ordering::Relaxed)
                + s.errors.load(Ordering::Relaxed);
            bytes += s.bytes.load(Ordering::Relaxed) + s.live.load(Ordering::Relaxed);
        }
        (files, bytes)
    }

    fn current_name() -> Option<String> {
        let cur = app().cur.lock().unwrap();
        let s = cur.as_ref()?;
        let p = s.current.try_lock().ok()?;
        p.file_name().map(|n| n.to_string_lossy().into_owned())
    }

    fn tick() {
        let a = app();
        let t = &a.text;
        let secs = a.started.elapsed().as_secs_f64();

        // Like Windows: short copies finish without a window.
        if !a.shown.load(Ordering::Relaxed) && secs >= 0.5 {
            a.shown.store(true, Ordering::Relaxed);
            unsafe {
                ShowWindow(h(&H_MAIN), SW_SHOW);
                SetForegroundWindow(h(&H_MAIN));
            }
        }
        if a.done.load(Ordering::Relaxed) || a.stop.load(Ordering::Relaxed) {
            return;
        }

        let (files, bytes) = done_counts();
        let tf = a.total_files.load(Ordering::Relaxed);
        let tb = a.total_bytes.load(Ordering::Relaxed);
        let counted = a.counted.load(Ordering::Relaxed);

        let frac = if counted && (tf > 0 || tb > 0) {
            let done = bytes as f64 + files as f64 * FILE_WEIGHT;
            let total = tb as f64 + tf as f64 * FILE_WEIGHT;
            (done / total).clamp(0.0, 1.0)
        } else {
            0.0
        };

        // Keep about 5 seconds of samples for speed and time left.
        let (speed, rate) = {
            let mut sm = a.samples.lock().unwrap();
            sm.push((secs, bytes, frac));
            while sm.len() > 2 && secs - sm[0].0 > 5.0 {
                sm.remove(0);
            }
            let (t0, b0, f0) = sm[0];
            let dt = (secs - t0).max(0.001);
            (
                bytes.saturating_sub(b0) as f64 / 1e6 / dt,
                if dt > 1.0 { (frac - f0) / dt } else { 0.0 },
            )
        };

        if counted {
            if a.marquee.swap(false, Ordering::Relaxed) {
                // Time left starts from here, when the total is known.
                a.samples.lock().unwrap().clear();
                let bar = h(&H_BAR);
                unsafe {
                    SendMessageW(bar, PBM_SETMARQUEE_MSG, 0, 0);
                    let style = GetWindowLongPtrW(bar, GWL_STYLE);
                    SetWindowLongPtrW(bar, GWL_STYLE, style & !0x08);
                    SendMessageW(bar, PBM_SETRANGE32_MSG, 0, 1000);
                }
                let line = format!(
                    "{} {}: {} → {}",
                    t.int(tf),
                    t.t("öğe kopyalanıyor", if tf == 1 { "item copying" } else { "items copying" }),
                    a.from,
                    a.to
                );
                set_text(h(&H_TITLE), &line);
            }
            let p = (frac * 100.0).floor() as u32;
            set_text(h(&H_PCT), &t.pct(p));
            unsafe {
                SendMessageW(h(&H_BAR), PBM_SETPOS_MSG, (frac * 1000.0) as usize, 0);
                let cap = wide(&format!("{} - Darter", t.pct(p)));
                SetWindowTextW(h(&H_MAIN), cap.as_ptr());
            }
            let left_files = tf.saturating_sub(files);
            let left_bytes = tb.saturating_sub(bytes);
            set_text(
                h(&H_ITEMS),
                &format!(
                    "{}: {} ({})",
                    t.t("Kalan öğeler", "Items remaining"),
                    t.int(left_files),
                    t.size(left_bytes)
                ),
            );
            if secs > 2.0 && rate > 0.0 {
                set_text(h(&H_LEFT), &t.eta((1.0 - frac) / rate));
            }
        } else {
            set_text(
                h(&H_ITEMS),
                &format!(
                    "{}: {} ({})",
                    t.t("Bulunan öğeler", "Items found"),
                    t.int(tf),
                    t.size(tb)
                ),
            );
            set_text(h(&H_LEFT), t.t("Kalan süre: Hesaplanıyor…", "Time remaining: Calculating…"));
        }

        if secs > 0.6 {
            set_text(
                h(&H_SPEED),
                &format!("{}: {} MB/{}", t.t("Hız", "Speed"), t.num(speed), t.t("sn", "s")),
            );
        }
        if let Some(name) = current_name() {
            set_text(h(&H_NAME), &format!("{}: {}", t.t("Ad", "Name"), name));
        }
    }

    fn finish() {
        let a = app();
        unsafe { KillTimer(h(&H_MAIN), TIMER_ID) };
        if a.elevate.load(Ordering::Relaxed) {
            if start_as_admin() {
                a.handed_over.store(true, Ordering::Relaxed);
                a.exit_code.store(0, Ordering::Relaxed);
                unsafe { DestroyWindow(h(&H_MAIN)) };
                return;
            }
            // Permission was not given: list the item that needed it.
            if let Some(p) = a.elevate_path.lock().unwrap().take() {
                a.errors.lock().unwrap().push(ErrorItem {
                    path: p,
                    message: a.text.t("Yönetici izni verilmedi", "Administrator permission was not given").into(),
                });
            }
        }
        let errors = a.errors.lock().unwrap();
        let cancelled = a.stop.load(Ordering::Relaxed);

        // Everything copied, or the user cancelled: close like Windows does.
        if errors.is_empty() {
            a.exit_code.store(if cancelled { 130 } else { 0 }, Ordering::Relaxed);
            unsafe { DestroyWindow(h(&H_MAIN)) };
            return;
        }

        a.exit_code.store(if cancelled { 130 } else { 1 }, Ordering::Relaxed);
        let t = &a.text;
        let files = a.base_files.load(Ordering::Relaxed);
        let bytes = a.base_bytes.load(Ordering::Relaxed);
        let head = if t.tr {
            format!(
                "{} dosya kopyalandı ({}), {} öğe kopyalanamadı",
                t.int(files),
                t.size(bytes),
                t.int(errors.len() as u64)
            )
        } else {
            format!(
                "Copied {} files ({}), {} items failed",
                t.int(files),
                t.size(bytes),
                t.int(errors.len() as u64)
            )
        };
        let mut list = String::new();
        for e in errors.iter().take(500) {
            list.push_str(&format!("{}: {}\r\n", e.path.display(), e.message));
        }
        if errors.len() > 500 {
            list.push_str(&format!("… +{}\r\n", errors.len() - 500));
        }
        drop(errors);

        unsafe {
            SendMessageW(h(&H_BAR), PBM_SETMARQUEE_MSG, 0, 0);
            for hw in [&H_SPEED, &H_NAME, &H_LEFT, &H_ITEMS, &H_TITLE] {
                ShowWindow(h(hw), SW_HIDE);
            }
            ShowWindow(h(&H_BAR), SW_HIDE);
        }
        // Use the title line and the percentage line for the summary.
        let title_rect_text = if cancelled {
            t.t("İptal edildi", "Cancelled")
        } else {
            t.t("Bazı öğeler kopyalanamadı", "Some items could not be copied")
        };
        set_text(h(&H_PCT), title_rect_text);
        set_text(h(&H_TITLE), &head);
        set_text(h(&H_ERRS), &list);
        set_text(h(&H_BTN), t.t("Kapat", "Close"));
        let cap = wide(&format!("{} - Darter", title_rect_text));
        unsafe {
            ShowWindow(h(&H_TITLE), SW_SHOW);
            ShowWindow(h(&H_ERRS), SW_SHOW);
            EnableWindow(h(&H_BTN), 1);
            SetWindowTextW(h(&H_MAIN), cap.as_ptr());
            ShowWindow(h(&H_MAIN), SW_SHOW);
            a.shown.store(true, Ordering::Relaxed);
            // Move the summary line under the headline.
            let (t1, t2) = (h(&H_PCT), h(&H_TITLE));
            let mut r1: RECT = std::mem::zeroed();
            let mut r2: RECT = std::mem::zeroed();
            GetWindowRect(t1, &mut r1);
            GetWindowRect(t2, &mut r2);
            let mut p1 = windows_sys::Win32::Foundation::POINT { x: r1.left, y: r1.top };
            let mut p2 = windows_sys::Win32::Foundation::POINT { x: r2.left, y: r2.top };
            windows_sys::Win32::Graphics::Gdi::ScreenToClient(h(&H_MAIN), &mut p1);
            windows_sys::Win32::Graphics::Gdi::ScreenToClient(h(&H_MAIN), &mut p2);
            // Headline to the top, summary where the headline was.
            SetWindowPos(t1, std::ptr::null_mut(), p2.x, p2.y - 4, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
            SetWindowPos(t2, std::ptr::null_mut(), p1.x, p1.y + 10, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
            windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(h(&H_BTN));
        }
    }

    // ---------- same-name files ----------

    /// Asks with a Windows task dialog when a file is already in the destination.
    /// One question at a time; "do the same for the rest" is remembered.
    #[derive(Default)]
    struct Asker {
        for_all: Mutex<Option<darter::Conflict>>,
    }

    impl darter::ConflictAsk for Asker {
        fn ask(
            &self,
            _src: &std::path::Path,
            dst: &std::path::Path,
            src_meta: &std::fs::Metadata,
            dst_meta: &std::fs::Metadata,
        ) -> darter::Conflict {
            let _one = DIALOG.lock().unwrap_or_else(|e| e.into_inner());
            let mut all = self.for_all.lock().unwrap();
            if let Some(c) = *all {
                return c;
            }
            if app().stop.load(Ordering::Relaxed) {
                return darter::Conflict::Cancel;
            }
            let (answer, same_for_rest) = conflict_dialog(dst, (src_meta.len(), src_meta.modified().ok()), dst_meta);
            if answer == darter::Conflict::Cancel {
                on_button();
            } else if same_for_rest {
                *all = Some(answer);
            }
            answer
        }
    }

    /// `src`: the size and change time of the file being copied.
    fn conflict_dialog(
        dst: &std::path::Path,
        src: (u64, Option<std::time::SystemTime>),
        dst_meta: &std::fs::Metadata,
    ) -> (darter::Conflict, bool) {
        let name = dst
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let folder = dst.parent().map(folder_label).unwrap_or_default();
        let other = darter::copy::free_name(dst)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (src_newer, dst_newer) = match (src.1, dst_meta.modified()) {
            (Some(x), Ok(y)) if x > y => (true, false),
            (Some(x), Ok(y)) if y > x => (false, true),
            _ => (false, false),
        };
        conflict_dialog_parts(
            &name,
            &folder,
            &other,
            (src.0, src_newer),
            (dst_meta.len(), dst_newer),
        )
    }

    /// The same-name dialog. `src` and `dst`: (size, is the newer one).
    fn conflict_dialog_parts(
        name: &str,
        folder: &str,
        other: &str,
        src: (u64, bool),
        dst: (u64, bool),
    ) -> (darter::Conflict, bool) {
        use windows_sys::Win32::UI::Controls::{
            TaskDialogIndirect, TASKDIALOGCONFIG, TASKDIALOG_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION,
            TDF_POSITION_RELATIVE_TO_WINDOW, TDF_USE_COMMAND_LINKS, TDCBF_CANCEL_BUTTON,
            TD_WARNING_ICON,
        };
        let a = app();
        let t = &a.text;
        let (src_newer, dst_newer) = (src.1, dst.1);
        let newer = |b: bool| if b { t.t(" (daha yeni)", " (newer)") } else { "" };

        let title = wide(&format!("{} - Darter", t.t("Dosyayı değiştir veya atla", "Replace or skip the file")));
        let main_text = wide(&if t.tr {
            format!("\"{folder}\" klasöründe \"{name}\" adlı bir dosya zaten var")
        } else {
            format!("The folder \"{folder}\" already has a file named \"{name}\"")
        });
        let content = wide(&format!(
            "{}: {}{}\n{}: {}{}",
            t.t("Kopyalanan dosya", "File being copied"),
            t.size(src.0),
            newer(src_newer),
            t.t("Hedefteki dosya", "File in the folder"),
            t.size(dst.0),
            newer(dst_newer),
        ));
        let b1 = wide(t.t("Hedefteki dosyayı değiştir", "Replace the file in the folder"));
        let b2 = wide(t.t("Bu dosyayı atla", "Skip this file"));
        let b3 = wide(&if t.tr {
            format!("İkisini de tut\nKopyalanan dosya \"{other}\" adıyla kaydedilir")
        } else {
            format!("Keep both\nThe copied file is saved as \"{other}\"")
        });
        let verify = wide(t.t(
            "Bundan sonraki aynı adlı dosyalarda da bunu yap",
            "Do this for the rest of the same-name files",
        ));
        let buttons = [
            TASKDIALOG_BUTTON { nButtonID: 101, pszButtonText: b1.as_ptr() },
            TASKDIALOG_BUTTON { nButtonID: 102, pszButtonText: b2.as_ptr() },
            TASKDIALOG_BUTTON { nButtonID: 103, pszButtonText: b3.as_ptr() },
        ];

        unsafe {
            let main = h(&H_MAIN);
            if !a.shown.swap(true, Ordering::Relaxed) {
                ShowWindow(main, SW_SHOW);
                SetForegroundWindow(main);
            }
            let mut cfg: TASKDIALOGCONFIG = std::mem::zeroed();
            cfg.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
            cfg.hwndParent = main;
            cfg.dwFlags = TDF_USE_COMMAND_LINKS | TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW;
            cfg.dwCommonButtons = TDCBF_CANCEL_BUTTON;
            cfg.pszWindowTitle = title.as_ptr();
            cfg.Anonymous1.pszMainIcon = TD_WARNING_ICON;
            cfg.pszMainInstruction = main_text.as_ptr();
            cfg.pszContent = content.as_ptr();
            cfg.cButtons = buttons.len() as u32;
            cfg.pButtons = buttons.as_ptr();
            cfg.nDefaultButton = 101;
            cfg.pszVerificationText = verify.as_ptr();
            let mut pressed: i32 = 0;
            let mut checked: i32 = 0;
            let hr = TaskDialogIndirect(&cfg, &mut pressed, std::ptr::null_mut(), &mut checked);
            if hr < 0 {
                // The dialog could not open: keep the old file, never lose data.
                return (darter::Conflict::Skip, false);
            }
            let answer = match pressed {
                101 => darter::Conflict::Replace,
                102 => darter::Conflict::Skip,
                103 => darter::Conflict::KeepBoth,
                _ => darter::Conflict::Cancel,
            };
            (answer, checked != 0)
        }
    }

    // ---------- files that cannot be copied ----------

    /// What the error dialog's buttons mean.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ErrChoice {
        Retry,
        Skip,
        Cancel,
        Admin,
    }

    /// Asks with a Windows task dialog when a file or folder cannot be copied:
    /// try again, skip it, cancel, or continue as administrator.
    #[derive(Default)]
    struct ErrAsker {
        skip_rest: AtomicBool,
    }

    impl darter::ErrorAsk for ErrAsker {
        fn ask(&self, path: &std::path::Path, err: &std::io::Error, can_retry: bool) -> darter::OnError {
            let _one = DIALOG.lock().unwrap_or_else(|e| e.into_inner());
            let a = app();
            if a.stop.load(Ordering::Relaxed) {
                return darter::OnError::Cancel;
            }
            if self.skip_rest.load(Ordering::Relaxed) {
                return darter::OnError::Skip;
            }
            let denied = needs_admin(err);
            let offer_admin = denied && a.admin_args.is_some();
            let (choice, rest) = error_dialog(path, err, can_retry, denied, offer_admin);
            match choice {
                ErrChoice::Retry => darter::OnError::Retry,
                ErrChoice::Skip => {
                    if rest {
                        self.skip_rest.store(true, Ordering::Relaxed);
                    }
                    darter::OnError::Skip
                }
                ErrChoice::Admin => {
                    *a.elevate_path.lock().unwrap() = Some(path.to_path_buf());
                    a.elevate.store(true, Ordering::Relaxed);
                    on_button();
                    darter::OnError::Cancel
                }
                ErrChoice::Cancel => {
                    on_button();
                    darter::OnError::Cancel
                }
            }
        }
    }

    /// Errors that administrator permission can fix.
    fn needs_admin(err: &std::io::Error) -> bool {
        use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_PRIVILEGE_NOT_HELD};
        matches!(err.raw_os_error(), Some(c) if c as u32 == ERROR_ACCESS_DENIED || c as u32 == ERROR_PRIVILEGE_NOT_HELD)
    }

    /// Windows' own message for the error, without the " (os error 5)" tail.
    fn error_text(err: &std::io::Error) -> String {
        let s = err.to_string();
        match s.rfind(" (os error ") {
            Some(i) => s[..i].trim().to_string(),
            None => s,
        }
    }

    const ID_RETRY: i32 = 201;
    const ID_SKIP: i32 = 202;
    const ID_ADMIN: i32 = 203;

    /// Puts the administrator shield on the "continue as administrator" button.
    unsafe extern "system" fn shield_callback(
        hwnd: HWND,
        msg: i32,
        _wp: WPARAM,
        _lp: LPARAM,
        _data: isize,
    ) -> i32 {
        use windows_sys::Win32::UI::Controls::{TDM_SET_BUTTON_ELEVATION_REQUIRED_STATE, TDN_CREATED};
        if msg == TDN_CREATED {
            SendMessageW(hwnd, TDM_SET_BUTTON_ELEVATION_REQUIRED_STATE as u32, ID_ADMIN as WPARAM, 1);
        }
        0
    }

    fn error_dialog(
        path: &std::path::Path,
        err: &std::io::Error,
        can_retry: bool,
        denied: bool,
        offer_admin: bool,
    ) -> (ErrChoice, bool) {
        use windows_sys::Win32::UI::Controls::{
            TaskDialogIndirect, TASKDIALOGCONFIG, TASKDIALOG_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION,
            TDF_POSITION_RELATIVE_TO_WINDOW, TDF_USE_COMMAND_LINKS, TDCBF_CANCEL_BUTTON, TD_WARNING_ICON,
        };
        let a = app();
        let t = &a.text;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let is_dir = path.is_dir();
        let title = wide(&format!(
            "{} - Darter",
            if is_dir { t.t("Klasör kopyalanamadı", "Folder could not be copied") } else { t.t("Dosya kopyalanamadı", "File could not be copied") }
        ));
        let main_text = wide(&if denied {
            if t.tr {
                format!("\"{name}\" için yönetici izni gerekiyor")
            } else {
                format!("You need administrator permission for \"{name}\"")
            }
        } else if t.tr {
            format!("\"{name}\" kopyalanamadı")
        } else {
            format!("\"{name}\" could not be copied")
        });
        let content = wide(&format!("{}\n{}", error_text(err), path.display()));
        let b_admin = wide(t.t(
            "Yönetici olarak devam et\nDarter yönetici izniyle yeniden açılır ve kalan dosyaları kopyalar",
            "Continue as administrator\nDarter opens again with administrator permission and copies the rest",
        ));
        let b_retry = wide(t.t("Tekrar dene", "Try again"));
        let b_skip = wide(if is_dir {
            t.t("Bu klasörü atla", "Skip this folder")
        } else {
            t.t("Bu dosyayı atla", "Skip this file")
        });
        let verify = wide(t.t(
            "Bundan sonra kopyalanamayanları sormadan atla",
            "Skip the rest that cannot be copied without asking",
        ));
        let mut buttons = Vec::new();
        if offer_admin {
            buttons.push(TASKDIALOG_BUTTON { nButtonID: ID_ADMIN, pszButtonText: b_admin.as_ptr() });
        }
        if can_retry {
            buttons.push(TASKDIALOG_BUTTON { nButtonID: ID_RETRY, pszButtonText: b_retry.as_ptr() });
        }
        buttons.push(TASKDIALOG_BUTTON { nButtonID: ID_SKIP, pszButtonText: b_skip.as_ptr() });

        unsafe {
            let main = h(&H_MAIN);
            if !a.shown.swap(true, Ordering::Relaxed) {
                ShowWindow(main, SW_SHOW);
                SetForegroundWindow(main);
            }
            let mut cfg: TASKDIALOGCONFIG = std::mem::zeroed();
            cfg.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
            cfg.hwndParent = main;
            cfg.dwFlags = TDF_USE_COMMAND_LINKS | TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW;
            cfg.dwCommonButtons = TDCBF_CANCEL_BUTTON;
            cfg.pszWindowTitle = title.as_ptr();
            cfg.Anonymous1.pszMainIcon = TD_WARNING_ICON;
            cfg.pszMainInstruction = main_text.as_ptr();
            cfg.pszContent = content.as_ptr();
            cfg.cButtons = buttons.len() as u32;
            cfg.pButtons = buttons.as_ptr();
            cfg.nDefaultButton = buttons[0].nButtonID;
            cfg.pszVerificationText = verify.as_ptr();
            if offer_admin {
                cfg.pfCallback = Some(shield_callback);
            }
            let mut pressed: i32 = 0;
            let mut checked: i32 = 0;
            let hr = TaskDialogIndirect(&cfg, &mut pressed, std::ptr::null_mut(), &mut checked);
            if hr < 0 {
                // The dialog could not open: leave this one out and go on.
                return (ErrChoice::Skip, false);
            }
            let choice = match pressed {
                ID_ADMIN => ErrChoice::Admin,
                ID_RETRY => ErrChoice::Retry,
                ID_SKIP => ErrChoice::Skip,
                _ => ErrChoice::Cancel,
            };
            (choice, checked != 0)
        }
    }

    // ---------- run again as administrator ----------

    /// One argument quoted for the Windows command line (CommandLineToArgvW rules).
    fn push_quoted(out: &mut Vec<u16>, arg: &OsStr) {
        let (bs, quote) = (b'\\' as u16, b'"' as u16);
        out.push(quote);
        let mut slashes = 0usize;
        for c in arg.encode_wide() {
            if c == bs {
                slashes += 1;
                continue;
            }
            let n = if c == quote { slashes * 2 + 1 } else { slashes };
            out.extend(std::iter::repeat_n(bs, n));
            out.push(c);
            slashes = 0;
        }
        out.extend(std::iter::repeat_n(bs, slashes * 2));
        out.push(quote);
    }

    /// "--paste DEST --admin ITEM..." for the administrator run, or None when
    /// it does not fit on a command line.
    fn admin_command(dest: &std::path::Path, items: &[PathBuf]) -> Option<Vec<u16>> {
        let mut out: Vec<u16> = OsStr::new("--paste ").encode_wide().collect();
        push_quoted(&mut out, dest.as_os_str());
        out.extend(OsStr::new(" --admin").encode_wide());
        for it in items {
            out.push(b' ' as u16);
            push_quoted(&mut out, it.as_os_str());
        }
        if out.len() > 30_000 {
            return None;
        }
        out.push(0);
        Some(out)
    }

    /// Starts this program again with administrator permission (the UAC prompt).
    /// false = it did not start, for example the user said no.
    fn start_as_admin() -> bool {
        use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
        let Some(params) = app().admin_args.as_ref() else {
            return false;
        };
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let exe: Vec<u16> = exe.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let verb = wide("runas");
        unsafe {
            CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
            let r = ShellExecuteW(
                h(&H_MAIN),
                verb.as_ptr(),
                exe.as_ptr(),
                params.as_ptr(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
            r as isize > 32
        }
    }
}
