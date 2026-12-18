//! `--acl`: copies the permissions (DACL) of a file or folder, and its owner
//! and group when Windows allows it.

use std::io;
use std::path::Path;

/// Copies the DACL (as it is, not inherited again) and, if the process may set
/// them, the owner and group. A failing owner or group is not an error.
#[cfg(windows)]
pub fn copy(src: &Path, dst: &Path) -> io::Result<()> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{LocalFree, ERROR_SUCCESS};
    use windows_sys::Win32::Security::Authorization::{
        GetNamedSecurityInfoW, SetNamedSecurityInfoW, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        DACL_SECURITY_INFORMATION, GROUP_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION,
    };

    enable_restore_privilege();
    let s = crate::paths::wide_verbatim(&std::path::absolute(src)?);
    let mut d = crate::paths::wide_verbatim(&std::path::absolute(dst)?);
    let (mut owner, mut group, mut dacl) = (null_mut(), null_mut(), null_mut());
    let mut sd = null_mut();
    let info = OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let err = unsafe {
        GetNamedSecurityInfoW(
            s.as_ptr(),
            SE_FILE_OBJECT,
            info,
            &mut owner,
            &mut group,
            &mut dacl,
            null_mut(),
            &mut sd,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(err as i32));
    }
    let mut set = |info: u32, owner, group| unsafe {
        SetNamedSecurityInfoW(
            d.as_mut_ptr(),
            SE_FILE_OBJECT,
            info | PROTECTED_DACL_SECURITY_INFORMATION,
            owner,
            group,
            dacl,
            std::ptr::null(),
        )
    };
    let mut err = set(info, owner, group);
    if err != ERROR_SUCCESS {
        // Owner and group need a right most users do not have: keep the permissions at least.
        err = set(DACL_SECURITY_INFORMATION, null_mut(), null_mut());
    }
    unsafe { LocalFree(sd as _) };
    if err != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(err as i32));
    }
    Ok(())
}

/// Lets an administrator set any owner (best effort, once per process).
#[cfg(windows)]
fn enable_restore_privilege() {
    use std::sync::Once;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
        TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token) == 0 {
            return;
        }
        let name: Vec<u16> = "SeRestorePrivilege\0".encode_utf16().collect();
        let mut tp = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: std::mem::zeroed(),
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        if LookupPrivilegeValueW(std::ptr::null(), name.as_ptr(), &mut tp.Privileges[0].Luid) != 0 {
            AdjustTokenPrivileges(token, 0, &tp, 0, std::ptr::null_mut(), std::ptr::null_mut());
        }
        CloseHandle(token);
    });
}

#[cfg(not(windows))]
pub fn copy(_src: &Path, _dst: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "--acl works on Windows only",
    ))
}
