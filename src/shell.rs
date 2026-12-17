//! Explorer integration: paste the files copied in Explorer (Ctrl+C) with
//! Darter, and add or remove the right-click menu entries (current user only).

use std::path::PathBuf;

/// Paths that Explorer put on the clipboard with Ctrl+C or Ctrl+X.
#[cfg(windows)]
pub fn clipboard_paths() -> Result<Vec<PathBuf>, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::UI::Shell::DragQueryFileW;
    const CF_HDROP: u32 = 15;

    // Another program may hold the clipboard for a moment: try a few times.
    let mut opened = false;
    for _ in 0..20 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            opened = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    if !opened {
        return Err("the clipboard is busy, try again".into());
    }
    let mut out = Vec::new();
    unsafe {
        let h = GetClipboardData(CF_HDROP);
        if !h.is_null() {
            let count = DragQueryFileW(h, u32::MAX, std::ptr::null_mut(), 0);
            for i in 0..count {
                let len = DragQueryFileW(h, i, std::ptr::null_mut(), 0);
                let mut buf = vec![0u16; len as usize + 1];
                let got = DragQueryFileW(h, i, buf.as_mut_ptr(), buf.len() as u32);
                buf.truncate(got as usize);
                out.push(PathBuf::from(OsString::from_wide(&buf)));
            }
        }
        CloseClipboard();
    }
    if out.is_empty() {
        return Err("no files on the clipboard. Copy files or folders in Explorer first (Ctrl+C)".into());
    }
    Ok(out)
}

#[cfg(not(windows))]
pub fn clipboard_paths() -> Result<Vec<PathBuf>, String> {
    Err("--paste works only on Windows".into())
}

/// Menu language: Turkish or English.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuLang {
    Tr,
    En,
}

impl MenuLang {
    /// From a name such as "tr", "tr-TR", "en" or "English".
    pub fn parse(s: &str) -> Option<MenuLang> {
        let s = s.trim().to_ascii_lowercase();
        if s.starts_with("tr") || s == "turkish" || s == "türkçe" {
            Some(MenuLang::Tr)
        } else if s.starts_with("en") {
            Some(MenuLang::En)
        } else {
            None
        }
    }

    /// The Windows display language of this user (Turkish or else English).
    pub fn from_system() -> MenuLang {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
            if unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x1f {
                return MenuLang::Tr;
            }
        }
        MenuLang::En
    }
}

/// Text of the menu entries: empty space in a folder, on a folder, on a drive.
pub fn menu_labels(lang: MenuLang) -> [&'static str; 3] {
    match lang {
        MenuLang::Tr => ["Darter ile yapıştır", "Darter ile bu klasöre yapıştır", "Darter ile bu sürücüye yapıştır"],
        MenuLang::En => ["Paste with Darter", "Paste into this folder with Darter", "Paste into this drive with Darter"],
    }
}

/// Registry keys of the menu entries, under HKCU\Software\Classes, with the
/// argument Explorer passes.
#[cfg(windows)]
const KEYS: [(&str, &str); 3] = [
    // Right-click on empty space inside a folder.
    (r"Directory\Background\shell\Darter", "%V"),
    // Right-click on a folder.
    (r"Directory\shell\Darter", "%1"),
    // Right-click on a drive in "This PC" (USB sticks and external disks too).
    (r"Drive\shell\Darter", "%1"),
];

#[cfg(windows)]
fn reg(args: &[&str]) -> Result<(), String> {
    let out = std::process::Command::new("reg")
        .args(args)
        .output()
        .map_err(|e| format!("cannot run reg.exe: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Add (or refresh) the menu entries. Running it again replaces the text,
/// the icon and the command, so a new language or a moved exe takes effect.
#[cfg(windows)]
pub fn install_menu(lang: MenuLang) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_s = exe.display().to_string();
    // The copy window (darterw.exe) when it is next to darter.exe, else the console.
    let runner = exe.with_file_name("darterw.exe");
    let runner = if runner.is_file() { runner } else { exe.clone() };
    let runner_s = runner.display().to_string();
    for ((key, arg), label) in KEYS.into_iter().zip(menu_labels(lang)) {
        let base = format!(r"HKCU\Software\Classes\{key}");
        reg(&["add", &base, "/ve", "/d", label, "/f"])?;
        // Older versions set only the default value; MUIVerb wins over it if
        // some other tool wrote one, so keep both the same.
        reg(&["add", &base, "/v", "MUIVerb", "/d", label, "/f"])?;
        reg(&["add", &base, "/v", "Icon", "/d", &format!("{exe_s},0"), "/f"])?;
        let cmd = format!("\"{runner_s}\" --paste \"{arg}\"");
        reg(&["add", &format!(r"{base}\command"), "/ve", "/d", &cmd, "/f"])?;
    }
    Ok(exe)
}

#[cfg(windows)]
pub fn uninstall_menu() -> Result<(), String> {
    for (key, _) in KEYS {
        // A key that is not there is fine.
        let _ = reg(&["delete", &format!(r"HKCU\Software\Classes\{key}"), "/f"]);
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn install_menu(_lang: MenuLang) -> Result<PathBuf, String> {
    Err("the right-click menu is only for Windows".into())
}

#[cfg(not(windows))]
pub fn uninstall_menu() -> Result<(), String> {
    Err("the right-click menu is only for Windows".into())
}

/// Explorer passes a drive root as `D:\"` (the `\"` eats the closing quote): undo it.
pub fn fix_explorer_dir(p: &std::path::Path) -> PathBuf {
    let d = p.to_string_lossy();
    if let Some(stripped) = d.strip_suffix('"') {
        PathBuf::from(format!("{stripped}\\"))
    } else {
        p.to_path_buf()
    }
}

/// What a paste will copy: (source, destination) pairs, and the items it skips.
#[derive(Debug, Default)]
pub struct PastePlan {
    pub jobs: Vec<(PathBuf, PathBuf)>,
    pub skipped: Vec<crate::engine::ErrorItem>,
}

/// Plans pasting `items` into the folder `dest`: a folder goes to `dest\name`,
/// a file goes into `dest`. An item already in `dest` is skipped.
pub fn paste_plan(items: &[PathBuf], dest: &std::path::Path) -> PastePlan {
    let mut plan = PastePlan::default();
    for src in items {
        let Some(name) = src.file_name() else {
            plan.skipped.push(crate::engine::ErrorItem {
                path: src.clone(),
                message: "skipped (no name)".into(),
            });
            continue;
        };
        let target = dest.join(name);
        if same_path(src, &target) {
            plan.skipped.push(crate::engine::ErrorItem {
                path: src.clone(),
                message: "skipped (already in this folder)".into(),
            });
            continue;
        }
        let dst = if src.is_dir() { target } else { dest.to_path_buf() };
        plan.jobs.push((src.clone(), dst));
    }
    plan
}

fn same_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// Copy settings for a paste from the right-click menu (same defaults as the command line).
pub fn paste_options(src: PathBuf, dst: PathBuf) -> crate::Options {
    let mut o = crate::Options::new(src, dst);
    if cfg!(windows) {
        // On Windows the system copy engine was much faster for small files.
        o.small_limit = 0;
    }
    o
}

#[cfg(test)]
mod tests {
    #[test]
    fn menu_lang_names() {
        assert_eq!(MenuLang::parse("tr"), Some(MenuLang::Tr));
        assert_eq!(MenuLang::parse("tr-TR"), Some(MenuLang::Tr));
        assert_eq!(MenuLang::parse("EN"), Some(MenuLang::En));
        assert_eq!(MenuLang::parse("de"), None);
        assert_eq!(menu_labels(MenuLang::Tr)[0], "Darter ile yapıştır");
        assert_eq!(menu_labels(MenuLang::En)[0], "Paste with Darter");
        assert_eq!(menu_labels(MenuLang::Tr)[2], "Darter ile bu sürücüye yapıştır");
    }

    use super::*;

    #[test]
    fn drive_root_quote_is_fixed() {
        assert_eq!(fix_explorer_dir(std::path::Path::new("D:\"")), PathBuf::from("D:\\"));
        assert_eq!(fix_explorer_dir(std::path::Path::new("D:\\x")), PathBuf::from("D:\\x"));
    }

    #[test]
    fn plan_puts_folders_under_dest_and_skips_same_folder() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("src");
        let dest = t.path().join("dest");
        std::fs::create_dir_all(src.join("folder")).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(src.join("a.txt"), b"a").unwrap();
        std::fs::write(dest.join("b.txt"), b"b").unwrap();
        let items = vec![src.join("folder"), src.join("a.txt"), dest.join("b.txt")];
        let plan = paste_plan(&items, &dest);
        assert_eq!(
            plan.jobs,
            vec![
                (src.join("folder"), dest.join("folder")),
                (src.join("a.txt"), dest.clone()),
            ]
        );
        assert_eq!(plan.skipped.len(), 1);
    }
}
