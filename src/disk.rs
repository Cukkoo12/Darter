//! Pick a worker count from the disk type (SSD or HDD).

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskKind {
    Ssd,
    Hdd,
    Unknown,
}

/// Drive letter of an absolute Windows path, like 'C'.
pub fn drive_letter(path: &Path) -> Option<char> {
    let s = path.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let mut chars = s.chars();
    let c = chars.next()?;
    if c.is_ascii_alphabetic() && chars.next() == Some(':') {
        Some(c.to_ascii_uppercase())
    } else {
        None
    }
}

#[cfg(windows)]
pub fn kind(path: &Path) -> DiskKind {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Ioctl::{
        PropertyStandardQuery, StorageDeviceSeekPenaltyProperty, DEVICE_SEEK_PENALTY_DESCRIPTOR,
        IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_PROPERTY_QUERY,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    let Some(letter) = drive_letter(path) else {
        return DiskKind::Unknown;
    };
    let name: Vec<u16> = format!(r"\\.\{letter}:")
        .encode_utf16()
        .chain([0])
        .collect();
    unsafe {
        let h = CreateFileW(
            name.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return DiskKind::Unknown;
        }
        let mut query: STORAGE_PROPERTY_QUERY = std::mem::zeroed();
        query.PropertyId = StorageDeviceSeekPenaltyProperty;
        query.QueryType = PropertyStandardQuery;
        let mut out: DEVICE_SEEK_PENALTY_DESCRIPTOR = std::mem::zeroed();
        let mut got = 0u32;
        let ok = DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            &query as *const _ as *const _,
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            &mut out as *mut _ as *mut _,
            std::mem::size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32,
            &mut got,
            std::ptr::null_mut(),
        );
        CloseHandle(h);
        if ok == 0 {
            return DiskKind::Unknown;
        }
        if out.IncursSeekPenalty != 0 {
            DiskKind::Hdd
        } else {
            DiskKind::Ssd
        }
    }
}

#[cfg(not(windows))]
pub fn kind(_path: &Path) -> DiskKind {
    DiskKind::Unknown
}

/// Default worker count.
/// SSD/NVMe: 8 workers (measured: 8 beat 4, 32 and 48 on 100k small files).
/// HDD: 1 on the same disk, else 2.
pub fn auto_workers(src: &Path, dst: &Path) -> (usize, DiskKind, DiskKind) {
    let ks = kind(src);
    let kd = kind(dst);
    let fast = 8;
    let n = if ks == DiskKind::Hdd || kd == DiskKind::Hdd {
        let same = drive_letter(src).is_some() && drive_letter(src) == drive_letter(dst);
        if same {
            1
        } else {
            2
        }
    } else {
        fast
    };
    (n, ks, kd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters() {
        assert_eq!(drive_letter(Path::new(r"C:\x")), Some('C'));
        assert_eq!(drive_letter(Path::new(r"\\?\d:\x")), Some('D'));
        assert_eq!(drive_letter(Path::new(r"\\server\share")), None);
        assert_eq!(drive_letter(Path::new("/tmp")), None);
    }
}
