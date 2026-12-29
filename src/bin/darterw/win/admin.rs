//! Run again as administrator.

use super::*;

/// One argument quoted for the Windows command line (CommandLineToArgvW rules).
pub(super) fn push_quoted(out: &mut Vec<u16>, arg: &OsStr) {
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

/// "--paste DEST --admin ITEM..." for the administrator run (--admin-off: and turn the PC
/// off after it), or None when it does not fit on a command line.
pub(super) fn admin_command(dest: &std::path::Path, items: &[PathBuf], off: bool) -> Option<Vec<u16>> {
    let mut out: Vec<u16> = OsStr::new("--paste ").encode_wide().collect();
    push_quoted(&mut out, dest.as_os_str());
    out.extend(OsStr::new(if off { " --admin-off" } else { " --admin" }).encode_wide());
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
pub(super) fn start_as_admin() -> bool {
    use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    let Some(params) = app().admin_args.as_ref().map(|a| &a[off_wanted() as usize]) else {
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
