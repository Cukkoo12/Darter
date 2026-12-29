//! Entry.

use super::*;

pub fn main() -> i32 {
    let tr = unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x1f;
    let text = Text { tr };

    // darterw --paste FOLDER  (a bare FOLDER works too)
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut admin_items: Option<Vec<PathBuf>> = None;
    let mut off = false;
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
                let msg = text.t(
                    "Buraya yapıştırılamaz. Bir klasöre, sürücüye ya da telefondaki bir klasöre sağ tıklayın.",
                    "Cannot paste here. Right-click a folder, a drive or a folder on a phone.",
                );
                message_box(&format!("{msg}\n\n({e})"), "Darter", MB_OK | MB_ICONINFORMATION);
                return 2;
            }
        },
        [flag, d] if flag == "--paste" => PathBuf::from(d),
        [d] if d != "--paste" => PathBuf::from(d),
        [flag, d, admin, rest @ ..] if flag == "--paste" && (admin == "--admin" || admin == "--admin-off") && !rest.is_empty() => {
            off = admin == "--admin-off";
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
            admin_command(&dest, &items, false).zip(admin_command(&dest, &items, true)).map(|(a, b)| [a, b])
        },
        elevate: AtomicBool::new(false),
        handed_over: AtomicBool::new(false),
        elevate_path: Mutex::new(None),
        countdown: Mutex::new(None),
    });

    if let Err(code) = create_window() {
        return code;
    }
    if off {
        want_off();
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
            let _awake = darter::awake::Awake::new();
            copy_from_phone(&pull, &dest, &err_asker);
            let a = app();
            a.done.store(true, Ordering::Relaxed);
            unsafe { PostMessageW(h(&H_MAIN), WM_DONE, 0, 0) };
        });
        return message_loop();
    }
    if let Some(target) = phone {
        std::thread::spawn(move || {
            let _awake = darter::awake::Awake::new();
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

pub(super) fn message_loop() -> i32 {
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
