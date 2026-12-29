//! Turning the PC off when the copy is done.

use super::*;

const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;

/// Is the box ticked?
pub(super) fn off_wanted() -> bool {
    unsafe { SendMessageW(h(&H_OFF), BM_GETCHECK, 0, 0) == 1 }
}

pub(super) fn want_off() {
    unsafe { SendMessageW(h(&H_OFF), BM_SETCHECK, 1, 0) };
}

/// Everything was copied: the window stays and counts down. Cancel, Esc and closing the
/// window leave the PC on.
pub(super) fn start_countdown() {
    let a = app();
    let t = &a.text;
    a.exit_code.store(0, Ordering::Relaxed);
    let files = t.int(a.base_files.load(Ordering::Relaxed));
    let size = t.size(a.base_bytes.load(Ordering::Relaxed));
    set_text(
        h(&H_TITLE),
        &if t.tr { format!("{files} dosya kopyalandı ({size})") } else { format!("Copied {files} files ({size})") },
    );
    unsafe {
        for hw in [&H_SPEED, &H_NAME, &H_LEFT, &H_ITEMS, &H_OFF] {
            ShowWindow(h(hw), SW_HIDE);
        }
        // The copy may have ended before the first tick turned the moving bar into a filling one.
        let bar = h(&H_BAR);
        SendMessageW(bar, PBM_SETMARQUEE_MSG, 0, 0);
        SetWindowLongPtrW(bar, GWL_STYLE, GetWindowLongPtrW(bar, GWL_STYLE) & !0x08);
        SendMessageW(bar, PBM_SETRANGE32_MSG, 0, 1000);
        SendMessageW(bar, PBM_SETPOS_MSG, 1000, 0);
        set_text(h(&H_BTN), t.t("Vazgeç", "Cancel"));
        EnableWindow(h(&H_BTN), 1);
    }
    *a.countdown.lock().unwrap() = Some(shutdown::Countdown::new());
    unsafe {
        ShowWindow(h(&H_MAIN), SW_SHOWNORMAL);
        a.shown.store(true, Ordering::Relaxed);
        SetForegroundWindow(h(&H_MAIN));
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(h(&H_BTN));
        SetTimer(h(&H_MAIN), TIMER_OFF, 1000, None);
    }
    off_tick();
}

pub(super) fn off_tick() {
    let a = app();
    let t = &a.text;
    let step = match a.countdown.lock().unwrap().as_mut() {
        Some(c) => c.step(),
        None => return,
    };
    let line = match step {
        shutdown::Step::Waiting => t.t("Diğer kopya bekleniyor…", "Waiting for another copy…").to_string(),
        shutdown::Step::Left(n) if t.tr => format!("Bilgisayar {n} saniye sonra kapanacak"),
        shutdown::Step::Left(1) => "The PC shuts down in 1 second".into(),
        shutdown::Step::Left(n) => format!("The PC shuts down in {n} seconds"),
        shutdown::Step::Now => {
            unsafe { KillTimer(h(&H_MAIN), TIMER_OFF) };
            *a.countdown.lock().unwrap() = None;
            if let Err(e) = shutdown::now() {
                let msg = t.t("Bilgisayar kapatılamadı", "Could not shut down the PC");
                message_box(&format!("{msg}: {e}"), "Darter", MB_OK | MB_ICONWARNING);
            }
            unsafe { DestroyWindow(h(&H_MAIN)) };
            return;
        }
    };
    set_text(h(&H_PCT), &line);
    set_text(h(&H_MAIN), &format!("{line} - Darter"));
}
