//! Files that cannot be copied.

use super::*;

/// What the error dialog's buttons mean.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ErrChoice {
    Retry,
    Skip,
    Cancel,
    Admin,
}

/// Asks with a Windows task dialog when a file or folder cannot be copied:
/// try again, skip it, cancel, or continue as administrator.
#[derive(Default)]
pub(super) struct ErrAsker {
    pub(super) skip_rest: AtomicBool,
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
pub(super) fn needs_admin(err: &std::io::Error) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_PRIVILEGE_NOT_HELD};
    matches!(err.raw_os_error(), Some(c) if c as u32 == ERROR_ACCESS_DENIED || c as u32 == ERROR_PRIVILEGE_NOT_HELD)
}

/// Windows' own message for the error, without the " (os error 5)" tail.
pub(super) fn error_text(err: &std::io::Error) -> String {
    if let Some(e) = err.get_ref().and_then(|e| e.downcast_ref::<darter::space::NoSpace>()) {
        let t = &app().text;
        let (needed, free) = (t.size(e.needed), t.size(e.free));
        return if t.tr {
            format!("Hedefte yeterli yer yok. Gereken: {needed}, boş: {free}")
        } else {
            format!("Not enough space in the destination. Needed: {needed}, free: {free}")
        };
    }
    let s = err.to_string();
    match s.rfind(" (os error ") {
        Some(i) => s[..i].trim().to_string(),
        None => s,
    }
}

pub(super) const ID_RETRY: i32 = 201;
pub(super) const ID_SKIP: i32 = 202;
pub(super) const ID_ADMIN: i32 = 203;

/// Puts the administrator shield on the "continue as administrator" button.
pub(super) unsafe extern "system" fn shield_callback(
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

pub(super) fn error_dialog(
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
