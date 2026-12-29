//! Window.

use super::*;

pub(super) fn create_window() -> Result<(), i32> {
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

        const BS_AUTOCHECKBOX: u32 = 0x3;
        H_OFF.store(
            child(
                "BUTTON",
                a.text.t("Bitince bilgisayarı kapat", "Shut down the PC when done"),
                WS_TABSTOP | BS_AUTOCHECKBOX,
                16,
                208,
                330,
                20,
                ID_OFF,
                font,
            ),
            Ordering::Relaxed,
        );

        SetTimer(main, TIMER_ID, 200, None);
    }
    Ok(())
}

// PBM_* values (WM_USER based).
pub(super) const PBM_SETRANGE32_MSG: u32 = WM_USER + 6;
pub(super) const PBM_SETPOS_MSG: u32 = WM_USER + 2;
pub(super) const PBM_SETMARQUEE_MSG: u32 = WM_USER + 10;

pub(super) unsafe extern "system" fn wnd_proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wp == TIMER_OFF {
                off_tick();
            } else {
                tick();
            }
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

pub(super) fn on_button() {
    let a = app();
    if a.done.load(Ordering::Relaxed) {
        unsafe { DestroyWindow(h(&H_MAIN)) };
    } else if !a.stop.swap(true, Ordering::Relaxed) {
        set_text(h(&H_BTN), a.text.t("İptal ediliyor…", "Cancelling…"));
        unsafe { EnableWindow(h(&H_BTN), 0) };
    }
}

/// Files done (copied, skipped or failed) and bytes copied so far.
pub(super) fn done_counts() -> (u64, u64) {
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

pub(super) fn current_name() -> Option<String> {
    let cur = app().cur.lock().unwrap();
    let s = cur.as_ref()?;
    let p = s.current.try_lock().ok()?;
    p.file_name().map(|n| n.to_string_lossy().into_owned())
}

pub(super) fn tick() {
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

pub(super) fn finish() {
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
        if !cancelled && off_wanted() {
            drop(errors);
            start_countdown();
            return;
        }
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
        for hw in [&H_SPEED, &H_NAME, &H_LEFT, &H_ITEMS, &H_TITLE, &H_OFF] {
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
