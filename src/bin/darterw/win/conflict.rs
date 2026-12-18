//! Same-name files.

use super::*;

/// Asks with a Windows task dialog when a file is already in the destination.
/// One question at a time; "do the same for the rest" is remembered.
#[derive(Default)]
pub(super) struct Asker {
    pub(super) for_all: Mutex<Option<darter::Conflict>>,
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
pub(super) fn conflict_dialog(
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
pub(super) fn conflict_dialog_parts(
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
