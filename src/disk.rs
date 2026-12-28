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
/// SSD/NVMe: 16 workers (measured on 100k small files: 13% faster than 8, on one
/// disk and across two; 32 was no faster than 16).
/// HDD: 1 on the same disk, else 2.
pub fn auto_workers(src: &Path, dst: &Path) -> (usize, DiskKind, DiskKind) {
    let ks = kind(src);
    let kd = kind(dst);
    let fast = 16;
    let n = if ks == DiskKind::Hdd || kd == DiskKind::Hdd {
        if same_disk(src, dst) {
            1
        } else {
            2
        }
    } else {
        fast
    };
    (n, ks, kd)
}

/// True if both paths are on one physical disk (also two partitions of one disk).
pub fn same_disk(src: &Path, dst: &Path) -> bool {
    let (a, b) = (drive_letter(src), drive_letter(dst));
    if a.is_none() || b.is_none() {
        return false;
    }
    if a == b {
        return true;
    }
    match (disk_number(a.unwrap()), disk_number(b.unwrap())) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// Physical disk number of a drive letter (None for volumes on several disks).
#[cfg(windows)]
fn disk_number(letter: char) -> Option<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
        OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Ioctl::VOLUME_DISK_EXTENTS;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    let name: Vec<u16> = format!(r"\\.\{letter}:").encode_utf16().chain([0]).collect();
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
            return None;
        }
        let mut out: VOLUME_DISK_EXTENTS = std::mem::zeroed();
        let mut got = 0u32;
        let ok = DeviceIoControl(
            h,
            IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
            std::ptr::null(),
            0,
            &mut out as *mut _ as *mut _,
            std::mem::size_of::<VOLUME_DISK_EXTENTS>() as u32,
            &mut got,
            std::ptr::null_mut(),
        );
        CloseHandle(h);
        if ok == 0 || out.NumberOfDiskExtents != 1 {
            return None;
        }
        Some(out.Extents[0].DiskNumber)
    }
}

#[cfg(not(windows))]
fn disk_number(_letter: char) -> Option<u32> {
    None
}

/// Free bytes on the volume of a folder, for this user (quotas count).
#[cfg(windows)]
pub fn free_space(folder: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let w = crate::paths::wide_verbatim(folder);
    let mut free = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}

#[cfg(not(windows))]
pub fn free_space(_folder: &Path) -> Option<u64> {
    None
}

/// True for a local disk (internal or USB) with NTFS or FAT/exFAT, where
/// Darter's large-file engine is used. Network shares keep the system engine
/// (it can copy on the server side) and so does ReFS / Dev Drive (block
/// cloning makes copies there almost instant).
#[cfg(windows)]
pub fn plain_local_volume(path: &Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{
        GetDriveTypeW, GetVolumeInformationW, GetVolumePathNameW,
    };
    use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
    let Ok(abs) = std::path::absolute(path) else {
        return false;
    };
    let s = abs.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    if s.starts_with(r"\\") {
        return false;
    }
    let w: Vec<u16> = s.encode_utf16().chain([0]).collect();
    let mut root = [0u16; 1024];
    unsafe {
        if GetVolumePathNameW(w.as_ptr(), root.as_mut_ptr(), root.len() as u32) == 0 {
            return false;
        }
        let t = GetDriveTypeW(root.as_ptr());
        if t != DRIVE_FIXED && t != DRIVE_REMOVABLE {
            return false;
        }
        let mut fs = [0u16; 64];
        if GetVolumeInformationW(
            root.as_ptr(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            fs.as_mut_ptr(),
            fs.len() as u32,
        ) == 0
        {
            return false;
        }
        let end = fs.iter().position(|&c| c == 0).unwrap_or(fs.len());
        let name = String::from_utf16_lossy(&fs[..end]).to_ascii_uppercase();
        matches!(name.as_str(), "NTFS" | "EXFAT" | "FAT32" | "FAT")
    }
}

#[cfg(not(windows))]
pub fn plain_local_volume(_path: &Path) -> bool {
    true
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
