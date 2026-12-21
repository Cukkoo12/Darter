//! Explorer integration: paste the files copied in Explorer (Ctrl+C) with
//! Darter, and add or remove the right-click menu entries (current user only).

use std::path::PathBuf;

/// Paths that Explorer put on the clipboard with Ctrl+C or Ctrl+X.
#[cfg(windows)]
pub fn clipboard_paths() -> Result<Vec<PathBuf>, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData};
    use windows_sys::Win32::UI::Shell::DragQueryFileW;
    const CF_HDROP: u32 = 15;

    open_clipboard()?;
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

/// Another program may hold the clipboard for a moment: tries a few times.
#[cfg(windows)]
fn open_clipboard() -> Result<(), String> {
    use windows_sys::Win32::System::DataExchange::OpenClipboard;
    for _ in 0..20 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err("the clipboard is busy, try again".into())
}

/// Items copied in a phone folder with Ctrl+C. Explorer puts no file paths on the clipboard
/// for them (they are not on a drive), only its own item list, "Shell IDList Array": a count,
/// then offsets to the parent folder's ID list and to each item's ID list below it.
/// Empty when the clipboard holds no phone items.
#[cfg(windows)]
pub fn clipboard_phone_items() -> Result<Vec<crate::phone::ShellTarget>, String> {
    use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, RegisterClipboardFormatW};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows_sys::Win32::UI::Shell::{ILCombine, ILFree};

    let format: Vec<u16> = "Shell IDList Array\0".encode_utf16().collect();
    let format = unsafe { RegisterClipboardFormatW(format.as_ptr()) };
    if format == 0 {
        return Ok(Vec::new());
    }
    open_clipboard()?;
    // Copy the bytes out, so the clipboard is closed again at once.
    let data: Vec<u8> = unsafe {
        let h = GetClipboardData(format);
        let mut v = Vec::new();
        if !h.is_null() {
            let p = GlobalLock(h as _) as *const u8;
            if !p.is_null() {
                v = std::slice::from_raw_parts(p, GlobalSize(h as _)).to_vec();
                GlobalUnlock(h as _);
            }
        }
        CloseClipboard();
        v
    };
    let u32_at = |i: usize| -> Option<usize> {
        let b = data.get(i..i + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let Some(count) = u32_at(0) else {
        return Ok(Vec::new());
    };
    if count == 0 || count > 100_000 {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let at = |off: usize| -> Option<*const ITEMIDLIST> {
            // An ID list is at least its 2-byte terminator.
            (off + 2 <= data.len()).then(|| data.as_ptr().add(off) as *const ITEMIDLIST)
        };
        let Some(parent) = u32_at(4).and_then(at) else {
            return Ok(Vec::new());
        };
        for i in 1..=count {
            let Some(child) = u32_at(4 + 4 * i).and_then(at) else {
                return Ok(Vec::new());
            };
            let full = ILCombine(parent, child);
            if full.is_null() {
                return Ok(Vec::new());
            }
            let chain = pidl_chain(full);
            ILFree(full);
            match crate::phone::shell_target(&chain) {
                Some(t) => out.push(t),
                // Not a phone item: this is not a phone copy.
                None => return Ok(Vec::new()),
            }
        }
    }
    Ok(out)
}

#[cfg(not(windows))]
pub fn clipboard_phone_items() -> Result<Vec<crate::phone::ShellTarget>, String> {
    Ok(Vec::new())
}

/// The name Explorer shows for an item ID list, in the form `kind` asks for.
#[cfg(windows)]
unsafe fn pidl_name(
    pidl: *const windows_sys::Win32::UI::Shell::Common::ITEMIDLIST,
    kind: windows_sys::Win32::UI::Shell::SIGDN,
) -> Option<String> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetNameFromIDList;
    let mut out: windows_sys::core::PWSTR = std::ptr::null_mut();
    if SHGetNameFromIDList(pidl, kind, &mut out) != 0 || out.is_null() {
        return None;
    }
    let mut len = 0;
    while *out.add(len) != 0 {
        len += 1;
    }
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(out, len));
    CoTaskMemFree(out as *const _);
    Some(s)
}

/// (parsing name, display name) of an item and each of its parents, outermost first.
/// Shortens `pidl` in place down to the desktop.
#[cfg(windows)]
unsafe fn pidl_chain(pidl: *mut windows_sys::Win32::UI::Shell::Common::ITEMIDLIST) -> Vec<(String, String)> {
    use windows_sys::Win32::UI::Shell::{ILGetSize, ILRemoveLastID, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY};
    let mut chain = Vec::new();
    loop {
        if ILGetSize(pidl) <= 2 {
            break;
        }
        let parsing = pidl_name(pidl, SIGDN_DESKTOPABSOLUTEPARSING).unwrap_or_default();
        let shown = pidl_name(pidl, SIGDN_NORMALDISPLAY).unwrap_or_default();
        chain.push((parsing, shown));
        if ILRemoveLastID(pidl) == 0 {
            break;
        }
    }
    chain.reverse();
    chain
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

/// Text of the menu entries: (empty space in a folder, on a folder, drive or phone folder).
pub fn menu_labels(lang: MenuLang) -> [&'static str; 2] {
    match lang {
        MenuLang::Tr => ["Darter ile yapıştır", "Darter ile bu klasöre yapıştır"],
        MenuLang::En => ["Paste with Darter", "Paste into this folder with Darter"],
    }
}

/// Registry keys of the menu entries, under HKCU\Software\Classes, with the
/// arguments Explorer passes to darterw.
#[cfg(windows)]
const KEYS: [(&str, &str); 4] = [
    // Right-click on empty space inside a folder.
    (r"Directory\Background\shell\Darter", r#"--paste "%V""#),
    // Right-click on a folder or a drive.
    (r"Directory\shell\Darter", r#"--paste "%1""#),
    (r"Drive\shell\Darter", r#"--paste "%1""#),
    // Right-click on a folder on a phone, which is neither of the above. %I passes the item itself.
    (PHONE_KEY, "--paste-item %I"),
];

/// "Folder" is the only class a phone's folders have, but it also covers zip and rar files, the
/// Recycle Bin, This PC and libraries: `PHONE_ONLY` hides the entry everywhere but on a phone.
#[cfg(windows)]
const PHONE_KEY: &str = r"Folder\shell\Darter";

/// Matches items inside a portable device by the device class ID in their parsing name.
#[cfg(windows)]
const PHONE_ONLY: &str = r#"System.ParsingPath:~="{6ac27878-a6fa-4155-ba85-f98f491d4f33}""#;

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
    let windowed = runner.is_file();
    let runner = if windowed { runner } else { exe.clone() };
    let runner_s = runner.display().to_string();
    // Start clean: nothing an older version wrote may stay behind.
    uninstall_menu()?;
    let [background, on_folder] = menu_labels(lang);
    for (i, (key, arg)) in KEYS.into_iter().enumerate() {
        // Only darterw reads %I, so the console version gets no phone entry.
        if key == PHONE_KEY && !windowed {
            continue;
        }
        let label = if i == 0 { background } else { on_folder };
        let base = format!(r"HKCU\Software\Classes\{key}");
        if key == PHONE_KEY {
            // First, so the entry never exists without its limit.
            reg(&["add", &base, "/v", "AppliesTo", "/d", PHONE_ONLY, "/f"])?;
        }
        reg(&["add", &base, "/ve", "/d", label, "/f"])?;
        // Older versions set only the default value; MUIVerb wins over it if
        // some other tool wrote one, so keep both the same.
        reg(&["add", &base, "/v", "MUIVerb", "/d", label, "/f"])?;
        reg(&["add", &base, "/v", "Icon", "/d", &format!("{exe_s},0"), "/f"])?;
        let cmd = format!("\"{runner_s}\" {arg}");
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

/// What the right-click menu was opened on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClickedItem {
    /// A folder or drive on disk.
    Folder(PathBuf),
    /// A folder (or the storage, or the device) inside a phone.
    Phone(crate::phone::ShellTarget),
    /// Anything else (a zip file, a library...): its display name.
    Other(String),
}

/// Reads the item Explorer passes with `%I` (":handle:process" of a shared item ID list).
#[cfg(windows)]
pub fn clicked_item(token: &str) -> Result<ClickedItem, String> {
    use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows_sys::Win32::UI::Shell::{
        ILClone, ILFree, SHLockShared, SHUnlockShared, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
    };
    let name = |p, k| unsafe { pidl_name(p, k) };

    let mut parts = token.trim().trim_start_matches(':').split(':');
    let handle: usize = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let pid: u32 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    if handle == 0 {
        return Err("Explorer did not say which item was clicked".into());
    }

    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let shared = SHLockShared(handle as _, pid);
        if shared.is_null() {
            return Err("could not read the clicked item from Explorer".into());
        }
        let pidl = ILClone(shared as *const ITEMIDLIST);
        SHUnlockShared(shared);
        if pidl.is_null() {
            return Err("could not read the clicked item from Explorer".into());
        }

        let display = name(pidl, SIGDN_NORMALDISPLAY).unwrap_or_default();
        if let Some(p) = name(pidl, SIGDN_FILESYSPATH) {
            let p = PathBuf::from(p);
            ILFree(pidl);
            return Ok(if p.is_dir() { ClickedItem::Folder(p) } else { ClickedItem::Other(display) });
        }

        // Not on disk: the names of the item and its parents tell which phone folder it is.
        let chain = pidl_chain(pidl);
        ILFree(pidl);
        Ok(match crate::phone::shell_target(&chain) {
            Some(t) => ClickedItem::Phone(t),
            None => ClickedItem::Other(display),
        })
    }
}

#[cfg(not(windows))]
pub fn clicked_item(_token: &str) -> Result<ClickedItem, String> {
    Err("--paste-item works only on Windows".into())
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
        assert_eq!(menu_labels(MenuLang::Tr)[1], "Darter ile bu klasöre yapıştır");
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
