//! Paste onto a phone (or another MTP device) from the right-click menu.
//!
//! Explorer shows a phone's folders, but they are not real folders on a drive, so the normal
//! copy engine cannot write there. This module copies over MTP (on Windows through WPD, the
//! same interface Explorer uses) one file after another, which is all one MTP connection allows,
//! but without Explorer's per-file overhead.
//!
//! The copy logic works on the [`PhoneFs`] trait so it can be tested without a phone;
//! [`MtpFs`] is the real one, on top of the `mtp-rs` crate.

use crate::engine::{Conflict, ErrorAsk, ErrorItem, OnError, Stats};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// One file or folder on the phone.
#[derive(Debug, Clone)]
pub struct Entry<H> {
    pub handle: H,
    pub name: String,
    pub folder: bool,
    pub size: u64,
}

/// What the copy needs from a phone. `None` as a parent means the storage root.
pub trait PhoneFs {
    type Handle: Copy + PartialEq + std::fmt::Debug;
    fn list(&self, parent: Option<Self::Handle>) -> io::Result<Vec<Entry<Self::Handle>>>;
    fn mkdir(&self, parent: Option<Self::Handle>, name: &str) -> io::Result<Self::Handle>;
    /// Uploads `src` as `name`; keeps `progress` at the bytes sent so far. Stops with
    /// `ErrorKind::Interrupted` when `stop` is set, leaving nothing behind.
    fn upload(
        &self,
        parent: Option<Self::Handle>,
        name: &str,
        src: &Path,
        size: u64,
        stop: &AtomicBool,
        progress: &AtomicU64,
    ) -> io::Result<Self::Handle>;
    fn delete(&self, h: Self::Handle) -> io::Result<()>;
    /// Renames in place; `Err(Unsupported)` when the device cannot.
    fn rename(&self, h: Self::Handle, name: &str) -> io::Result<()>;
}

/// Decides a name clash on the phone; may block while a dialog is open.
pub trait PhoneConflictAsk: Send + Sync {
    /// `folder`: the phone folder's name; `other`: the name "keep both" would use.
    fn ask(&self, src: &Path, folder: &str, name: &str, other: &str, src_size: u64, dst_size: u64) -> Conflict;
}

#[derive(Debug, Default)]
pub struct PhoneSummary {
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
    pub dirs_created: u64,
    pub errors: Vec<ErrorItem>,
    pub cancelled: bool,
}

/// Android's shared storage ignores letter case, so "a.jpg" and "A.JPG" are the same name.
pub fn same_name(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// "name (2).ext", "name (3).ext"... the first that is not in `taken`.
pub fn free_name<H>(name: &str, taken: &[Entry<H>]) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|c| !taken.iter().any(|e| same_name(&e.name, c)))
        .unwrap()
}

pub struct PhoneCopy<'a, F: PhoneFs> {
    pub fs: &'a F,
    pub stats: &'a Stats,
    pub stop: &'a AtomicBool,
    pub on_conflict: Option<&'a dyn PhoneConflictAsk>,
    pub on_error: Option<&'a dyn ErrorAsk>,
    /// A name clash with no `on_conflict`: what to do (the safe default is Skip).
    pub default_conflict: Conflict,
    sum: PhoneSummary,
}

impl<'a, F: PhoneFs> PhoneCopy<'a, F> {
    pub fn new(fs: &'a F, stats: &'a Stats, stop: &'a AtomicBool) -> Self {
        PhoneCopy {
            fs,
            stats,
            stop,
            on_conflict: None,
            on_error: None,
            default_conflict: Conflict::Skip,
            sum: PhoneSummary::default(),
        }
    }

    /// Copies each item (file or folder) into the phone folder `target`, named `target_name`.
    pub fn run(mut self, items: &[PathBuf], target: Option<F::Handle>, target_name: &str) -> PhoneSummary {
        let fs = self.fs;
        let mut here = match self.retry(Path::new(target_name), true, || fs.list(target)) {
            Some(v) => v,
            None => return self.finish(),
        };
        for src in items {
            if self.stopped() {
                break;
            }
            self.item(src, target, target_name, &mut here);
        }
        self.finish()
    }

    fn finish(mut self) -> PhoneSummary {
        self.sum.cancelled = self.stopped();
        self.sum
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn error(&mut self, path: &Path, message: String) {
        self.stats.errors.fetch_add(1, Ordering::Relaxed);
        self.sum.errors.push(ErrorItem {
            path: path.to_path_buf(),
            message,
        });
    }

    /// Runs `f`, asking what to do when it fails. `None`: skipped or cancelled (already counted).
    fn retry<T>(&mut self, path: &Path, can_retry: bool, mut f: impl FnMut() -> io::Result<T>) -> Option<T> {
        loop {
            match f() {
                Ok(v) => return Some(v),
                Err(_) if self.stopped() => return None,
                Err(e) => {
                    let answer = match self.on_error {
                        Some(ask) => ask.ask(path, &e, can_retry),
                        None => OnError::Skip,
                    };
                    match answer {
                        OnError::Retry if can_retry => continue,
                        OnError::Cancel => {
                            self.stop.store(true, Ordering::Relaxed);
                            return None;
                        }
                        _ => {
                            self.error(path, e.to_string());
                            return None;
                        }
                    }
                }
            }
        }
    }

    fn item(&mut self, src: &Path, parent: Option<F::Handle>, parent_name: &str, here: &mut Vec<Entry<F::Handle>>) {
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            self.error(src, "skipped (no name)".into());
            return;
        };
        let meta = match std::fs::symlink_metadata(src) {
            Ok(m) => m,
            Err(e) => {
                self.error(src, e.to_string());
                return;
            }
        };
        if meta.file_type().is_symlink() {
            self.stats.symlinks.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if meta.is_dir() {
            self.folder(src, &name, parent, here);
        } else {
            self.file(src, &name, meta.len(), parent, parent_name, here);
        }
    }

    fn folder(&mut self, src: &Path, name: &str, parent: Option<F::Handle>, here: &mut Vec<Entry<F::Handle>>) {
        // A folder that is already there is merged into, like Explorer does.
        let fs = self.fs;
        let existing = here.iter().find(|e| same_name(&e.name, name)).cloned();
        let (h, mut inside) = match existing {
            Some(e) if e.folder => {
                let Some(list) = self.retry(src, true, || fs.list(Some(e.handle))) else { return };
                (e.handle, list)
            }
            Some(_) => {
                self.error(src, "a file with this name is already there".into());
                return;
            }
            None => {
                let Some(h) = self.retry(src, true, || fs.mkdir(parent, name)) else { return };
                self.sum.dirs_created += 1;
                self.stats.dirs.fetch_add(1, Ordering::Relaxed);
                here.push(Entry {
                    handle: h,
                    name: name.to_string(),
                    folder: true,
                    size: 0,
                });
                (h, Vec::new())
            }
        };
        let mut children: Vec<PathBuf> = match std::fs::read_dir(src) {
            Ok(rd) => rd.filter_map(|e| e.ok().map(|e| e.path())).collect(),
            Err(e) => {
                self.error(src, e.to_string());
                return;
            }
        };
        children.sort();
        for c in children {
            if self.stopped() {
                return;
            }
            self.item(&c, Some(h), name, &mut inside);
        }
    }

    fn file(
        &mut self,
        src: &Path,
        name: &str,
        size: u64,
        parent: Option<F::Handle>,
        parent_name: &str,
        here: &mut Vec<Entry<F::Handle>>,
    ) {
        let mut target = name.to_string();
        let mut replace: Option<F::Handle> = None;
        if let Some(e) = here.iter().find(|e| same_name(&e.name, name)).cloned() {
            if e.folder {
                self.error(src, "a folder with this name is already there".into());
                return;
            }
            let other = free_name(name, here);
            let answer = match self.on_conflict {
                Some(ask) => ask.ask(src, parent_name, name, &other, size, e.size),
                None => self.default_conflict,
            };
            match answer {
                Conflict::Cancel => {
                    self.stop.store(true, Ordering::Relaxed);
                    return;
                }
                Conflict::Skip => {
                    self.sum.skipped += 1;
                    self.stats.skipped.fetch_add(1, Ordering::Relaxed);
                    return;
                }
                Conflict::KeepBoth => target = other,
                Conflict::Replace => replace = Some(e.handle),
            }
        }
        *self.stats.current.lock().unwrap() = src.to_path_buf();
        // Replace safely: send the new file under a temporary name, then swap.
        // The old file is only removed once the new one is complete on the phone.
        let upload_name = match replace {
            Some(_) => format!("{name}.darter-part"),
            None => target.clone(),
        };
        let (fs, stats, stop) = (self.fs, self.stats, self.stop);
        let Some(h) = self.retry(src, true, || {
            stats.live.store(0, Ordering::Relaxed);
            let r = fs.upload(parent, &upload_name, src, size, stop, &stats.live);
            stats.live.store(0, Ordering::Relaxed);
            r
        }) else {
            return;
        };
        if let Some(old) = replace {
            let swapped = self.fs.delete(old).and_then(|_| self.fs.rename(h, &target));
            match swapped {
                Ok(()) => here.retain(|e| e.handle != old),
                Err(e) if e.kind() == io::ErrorKind::Unsupported => {
                    // The phone cannot rename: the old file is gone, send the new one under its own name.
                    here.retain(|e| e.handle != old);
                    let _ = self.fs.delete(h);
                    let Some(h2) = self.retry(src, true, || fs.upload(parent, &target, src, size, stop, &AtomicU64::new(0)))
                    else {
                        return;
                    };
                    return self.done(here, h2, target, size);
                }
                Err(e) => {
                    self.error(src, format!("copied as {upload_name}, but could not replace the old file: {e}"));
                    return;
                }
            }
        }
        self.done(here, h, target, size);
    }

    fn done(&mut self, here: &mut Vec<Entry<F::Handle>>, h: F::Handle, name: String, size: u64) {
        here.push(Entry {
            handle: h,
            name,
            folder: false,
            size,
        });
        self.sum.files += 1;
        self.sum.bytes += size;
        self.stats.files.fetch_add(1, Ordering::Relaxed);
        self.stats.bytes.fetch_add(size, Ordering::Relaxed);
    }
}

// ---------- where Explorer's right-click points ----------

/// The phone folder an Explorer item stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellTarget {
    /// From the device's interface path, e.g. vid_04e8 / pid_6860.
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    /// The device's display name in Explorer ("Galaxy A15").
    pub device_name: String,
    /// The storage's display name ("Dahili depolama"); None when the device itself was clicked.
    pub storage_name: Option<String>,
    /// Folder names below the storage root.
    pub folders: Vec<String>,
}

/// The interface class every WPD (phone, camera) device path ends with.
const WPD_GUID: &str = "{6ac27878-a6fa-4155-ba85-f98f491d4f33}";

/// Reads the target from Explorer's names of the clicked item and its parents, outermost first:
/// (parsing name, display name) pairs, as `SHGetNameFromIDList` gives them. `None` when the item
/// is not inside a phone.
pub fn shell_target(chain: &[(String, String)]) -> Option<ShellTarget> {
    let dev = chain
        .iter()
        .position(|(parsing, _)| parsing.to_ascii_lowercase().ends_with(WPD_GUID))?;
    let path = chain[dev].0.to_ascii_lowercase();
    let hex = |key: &str| {
        let i = path.find(key)? + key.len();
        u16::from_str_radix(path.get(i..i + 4)?, 16).ok()
    };
    Some(ShellTarget {
        vid: hex("vid_"),
        pid: hex("pid_"),
        device_name: chain[dev].1.clone(),
        storage_name: chain.get(dev + 1).map(|(_, d)| d.clone()),
        folders: chain.iter().skip(dev + 2).map(|(_, d)| d.clone()).collect(),
    })
}

// ---------- the real phone, over mtp-rs ----------

pub use mtp::{open_target, MtpFs, OpenedTarget};

mod mtp {
    use super::{same_name, Entry, PhoneFs, ShellTarget};
    use bytes::Bytes;
    use futures::executor::block_on;
    use mtp_rs::{MtpDevice, NewObjectInfo, ObjectHandle, Storage};
    use std::io::{self, Read};
    use std::ops::ControlFlow;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    const CHUNK: usize = 1 << 20;

    fn io_err(e: impl std::fmt::Display) -> io::Error {
        io::Error::other(e.to_string())
    }

    pub struct MtpFs {
        // Keep the device open as long as the storage is used.
        _device: MtpDevice,
        storage: Storage,
    }

    /// An opened phone folder, ready to paste into.
    pub struct OpenedTarget {
        pub fs: MtpFs,
        pub folder: Option<ObjectHandle>,
        /// e.g. "Galaxy A15 > Dahili depolama > Download"
        pub label: String,
        pub folder_name: String,
    }

    fn open_device(t: &ShellTarget) -> io::Result<MtpDevice> {
        let builder = || {
            let b = MtpDevice::builder();
            #[cfg(windows)]
            let b = b.backend(mtp_rs::Backend::Wpd);
            b
        };
        // Pick the device by its USB ids when more than one is connected.
        if let (Some(vid), Some(pid)) = (t.vid, t.pid) {
            if let Ok(list) = MtpDevice::list_devices() {
                let same: Vec<_> = list.iter().filter(|d| d.vendor_id == vid && d.product_id == pid).collect();
                if list.len() > 1 && same.len() == 1 {
                    if let Some(serial) = same[0].serial_number.as_deref() {
                        return block_on(builder().open_by_serial(serial)).map_err(io_err);
                    }
                }
            }
        }
        block_on(builder().open_first()).map_err(io_err)
    }

    /// Opens the phone and finds the clicked folder on it.
    pub fn open_target(t: &ShellTarget) -> io::Result<OpenedTarget> {
        let device = open_device(t)?;
        let storages = block_on(device.storages()).map_err(io_err)?;
        let writable: Vec<Storage> = storages.into_iter().filter(|s| s.info().is_writable).collect();
        let storage = match &t.storage_name {
            Some(name) => writable.into_iter().find(|s| same_name(s.info().description.trim(), name.trim())),
            None if writable.len() == 1 => writable.into_iter().next(),
            None => None,
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "storage"))?;
        let mut folder: Option<ObjectHandle> = None;
        for name in &t.folders {
            let list = block_on(storage.list_objects(folder)).map_err(io_err)?;
            let next = list
                .into_iter()
                .find(|o| o.is_folder() && same_name(&o.filename, name))
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, name.clone()))?;
            folder = Some(next.handle);
        }
        let mut parts = vec![t.device_name.clone(), storage.info().description.clone()];
        parts.extend(t.folders.iter().cloned());
        let folder_name = parts.last().cloned().unwrap_or_default();
        Ok(OpenedTarget {
            fs: MtpFs {
                _device: device,
                storage,
            },
            folder,
            label: parts.join(" > "),
            folder_name,
        })
    }

    impl PhoneFs for MtpFs {
        type Handle = ObjectHandle;

        fn list(&self, parent: Option<ObjectHandle>) -> io::Result<Vec<Entry<ObjectHandle>>> {
            let list = block_on(self.storage.list_objects(parent)).map_err(io_err)?;
            Ok(list
                .into_iter()
                .map(|o| Entry {
                    handle: o.handle,
                    folder: o.is_folder(),
                    size: o.size,
                    name: o.filename,
                })
                .collect())
        }

        fn mkdir(&self, parent: Option<ObjectHandle>, name: &str) -> io::Result<ObjectHandle> {
            block_on(self.storage.create_folder(parent, name)).map_err(io_err)
        }

        fn upload(
            &self,
            parent: Option<ObjectHandle>,
            name: &str,
            src: &Path,
            size: u64,
            stop: &AtomicBool,
            progress: &AtomicU64,
        ) -> io::Result<ObjectHandle> {
            let file = std::fs::File::open(src)?;
            let stream = futures::stream::unfold(Some(file), |state| async move {
                let mut f = state?;
                let mut buf = vec![0u8; CHUNK];
                match f.read(&mut buf) {
                    Ok(0) => None,
                    Ok(n) => {
                        buf.truncate(n);
                        Some((Ok(Bytes::from(buf)), Some(f)))
                    }
                    Err(e) => Some((Err(e), None)),
                }
            });
            let info = NewObjectInfo::file(name.to_string(), size);
            let r = block_on(self.storage.upload_with_progress(parent, info, Box::pin(stream), |p| {
                progress.store(p.bytes_transferred, Ordering::Relaxed);
                if stop.load(Ordering::Relaxed) {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            }));
            match r {
                Ok(h) => Ok(h),
                Err(e) => {
                    // Never leave a half-written file behind.
                    if let Some(partial) = e.partial {
                        let _ = block_on(self.storage.delete(partial));
                    }
                    if stop.load(Ordering::Relaxed) {
                        Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"))
                    } else {
                        Err(io_err(e.source))
                    }
                }
            }
        }

        fn delete(&self, h: ObjectHandle) -> io::Result<()> {
            block_on(self.storage.delete(h)).map_err(io_err)
        }

        fn rename(&self, h: ObjectHandle, name: &str) -> io::Result<()> {
            block_on(self.storage.rename(h, name)).map_err(|e| match e {
                mtp_rs::Error::Unsupported => io::Error::new(io::ErrorKind::Unsupported, e.to_string()),
                e => io_err(e),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::Arc;

    /// One object: (handle, parent, name, folder, data).
    type Item = (u32, Option<u32>, String, bool, Vec<u8>);

    /// A phone in memory.
    #[derive(Default)]
    struct FakePhone {
        items: RefCell<Vec<Item>>,
        next: RefCell<u32>,
        fail_uploads: RefCell<u32>,
        no_rename: bool,
    }

    impl FakePhone {
        fn add(&self, parent: Option<u32>, name: &str, folder: bool, data: &[u8]) -> u32 {
            let mut n = self.next.borrow_mut();
            *n += 1;
            self.items.borrow_mut().push((*n, parent, name.into(), folder, data.to_vec()));
            *n
        }
        fn find(&self, parent: Option<u32>, name: &str) -> Option<(u32, bool, Vec<u8>)> {
            self.items
                .borrow()
                .iter()
                .find(|i| i.1 == parent && i.2 == name)
                .map(|i| (i.0, i.3, i.4.clone()))
        }
        fn names(&self, parent: Option<u32>) -> Vec<String> {
            let mut v: Vec<String> = self.items.borrow().iter().filter(|i| i.1 == parent).map(|i| i.2.clone()).collect();
            v.sort();
            v
        }
    }

    impl PhoneFs for FakePhone {
        type Handle = u32;
        fn list(&self, parent: Option<u32>) -> io::Result<Vec<Entry<u32>>> {
            Ok(self
                .items
                .borrow()
                .iter()
                .filter(|i| i.1 == parent)
                .map(|i| Entry {
                    handle: i.0,
                    name: i.2.clone(),
                    folder: i.3,
                    size: i.4.len() as u64,
                })
                .collect())
        }
        fn mkdir(&self, parent: Option<u32>, name: &str) -> io::Result<u32> {
            Ok(self.add(parent, name, true, b""))
        }
        fn upload(
            &self,
            parent: Option<u32>,
            name: &str,
            src: &Path,
            _size: u64,
            _stop: &AtomicBool,
            progress: &AtomicU64,
        ) -> io::Result<u32> {
            let mut f = self.fail_uploads.borrow_mut();
            if *f > 0 {
                *f -= 1;
                return Err(io::Error::other("usb hiccup"));
            }
            let data = std::fs::read(src)?;
            progress.store(data.len() as u64, Ordering::Relaxed);
            Ok(self.add(parent, name, false, &data))
        }
        fn delete(&self, h: u32) -> io::Result<()> {
            self.items.borrow_mut().retain(|i| i.0 != h);
            Ok(())
        }
        fn rename(&self, h: u32, name: &str) -> io::Result<()> {
            if self.no_rename {
                return Err(io::Error::new(io::ErrorKind::Unsupported, "no"));
            }
            for i in self.items.borrow_mut().iter_mut() {
                if i.0 == h {
                    i.2 = name.into();
                }
            }
            Ok(())
        }
    }

    struct Always(Conflict);
    impl PhoneConflictAsk for Always {
        fn ask(&self, _: &Path, _: &str, _: &str, _: &str, _: u64, _: u64) -> Conflict {
            self.0
        }
    }

    struct RetryOnce(std::sync::Mutex<u32>);
    impl ErrorAsk for RetryOnce {
        fn ask(&self, _: &Path, _: &io::Error, _: bool) -> OnError {
            *self.0.lock().unwrap() += 1;
            OnError::Retry
        }
    }

    fn source() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("Tatil");
        std::fs::create_dir_all(src.join("alt")).unwrap();
        std::fs::write(src.join("a.jpg"), b"new-a").unwrap();
        std::fs::write(src.join("alt").join("b.txt"), b"bb").unwrap();
        (t, src)
    }

    fn run_with(phone: &FakePhone, items: &[PathBuf], target: Option<u32>, ask: Option<&dyn PhoneConflictAsk>) -> PhoneSummary {
        let stats = Stats::default();
        let stop = AtomicBool::new(false);
        let mut c = PhoneCopy::new(phone, &stats, &stop);
        c.on_conflict = ask;
        let s = c.run(items, target, "Download");
        assert_eq!(stats.files.load(Ordering::Relaxed), s.files);
        s
    }

    #[test]
    fn copies_folders_and_files() {
        let (_t, src) = source();
        let phone = FakePhone::default();
        let dl = phone.add(None, "Download", true, b"");
        let s = run_with(&phone, std::slice::from_ref(&src), Some(dl), None);
        assert_eq!((s.files, s.bytes, s.dirs_created), (2, 7, 2));
        let tatil = phone.find(Some(dl), "Tatil").unwrap().0;
        assert_eq!(phone.find(Some(tatil), "a.jpg").unwrap().2, b"new-a");
        let alt = phone.find(Some(tatil), "alt").unwrap().0;
        assert_eq!(phone.find(Some(alt), "b.txt").unwrap().2, b"bb");
    }

    #[test]
    fn merges_into_existing_folder_and_asks_on_same_name() {
        let (_t, src) = source();
        for (answer, expect_a, names) in [
            (Conflict::Skip, &b"old"[..], vec!["a.jpg", "alt", "keep.txt"]),
            (Conflict::Replace, &b"new-a"[..], vec!["a.jpg", "alt", "keep.txt"]),
            (Conflict::KeepBoth, &b"old"[..], vec!["A.JPG", "a (2).jpg", "alt", "keep.txt"]),
        ] {
            let phone = FakePhone::default();
            let tatil = phone.add(None, "tatil", true, b""); // other case: same folder
            let old_name = if answer == Conflict::KeepBoth { "A.JPG" } else { "a.jpg" };
            phone.add(Some(tatil), old_name, false, b"old");
            phone.add(Some(tatil), "keep.txt", false, b"k");
            let s = run_with(&phone, std::slice::from_ref(&src), None, Some(&Always(answer)));
            assert_eq!(phone.names(None), vec!["tatil"], "{answer:?}");
            assert_eq!(phone.names(Some(tatil)), names, "{answer:?}");
            assert_eq!(phone.find(Some(tatil), old_name).unwrap().2, expect_a, "{answer:?}");
            assert_eq!(s.skipped, u64::from(answer == Conflict::Skip));
            assert!(s.errors.is_empty());
        }
    }

    #[test]
    fn no_dialog_means_the_phone_file_is_kept() {
        let (_t, src) = source();
        let phone = FakePhone::default();
        phone.add(None, "a.jpg", false, b"old");
        let s = run_with(&phone, &[src.join("a.jpg")], None, None);
        assert_eq!((s.files, s.skipped), (0, 1));
        assert_eq!(phone.find(None, "a.jpg").unwrap().2, b"old");
    }

    #[test]
    fn replace_without_rename_still_ends_with_one_file() {
        let (_t, src) = source();
        let phone = FakePhone {
            no_rename: true,
            ..Default::default()
        };
        phone.add(None, "a.jpg", false, b"old");
        let s = run_with(&phone, &[src.join("a.jpg")], None, Some(&Always(Conflict::Replace)));
        assert_eq!(s.files, 1);
        assert_eq!(phone.names(None), vec!["a.jpg"]);
        assert_eq!(phone.find(None, "a.jpg").unwrap().2, b"new-a");
    }

    #[test]
    fn failed_upload_is_retried_when_asked() {
        let (_t, src) = source();
        let phone = FakePhone::default();
        *phone.fail_uploads.borrow_mut() = 1;
        let stats = Stats::default();
        let stop = AtomicBool::new(false);
        let asker = Arc::new(RetryOnce(Default::default()));
        let mut c = PhoneCopy::new(&phone, &stats, &stop);
        c.on_error = Some(asker.as_ref());
        let s = c.run(&[src.join("a.jpg")], None, "Phone");
        assert_eq!((s.files, s.errors.len()), (1, 0));
        assert_eq!(*asker.0.lock().unwrap(), 1);
    }

    #[test]
    fn a_failed_upload_with_no_dialog_is_listed() {
        let (_t, src) = source();
        let phone = FakePhone::default();
        *phone.fail_uploads.borrow_mut() = 1;
        let s = run_with(&phone, &[src.join("a.jpg"), src.join("alt")], None, None);
        assert_eq!((s.files, s.errors.len()), (1, 1));
        assert!(phone.find(None, "a.jpg").is_none());
    }

    #[test]
    fn free_names() {
        let taken = vec![
            Entry { handle: 1, name: "IMG.jpg".into(), folder: false, size: 0 },
            Entry { handle: 2, name: "img (2).JPG".into(), folder: false, size: 0 },
        ];
        assert_eq!(free_name("IMG.jpg", &taken), "IMG (3).jpg");
        assert_eq!(free_name("notes", &taken), "notes (2)");
        assert_eq!(free_name(".nomedia", &taken), ".nomedia (2)");
    }

    #[test]
    fn reads_the_phone_folder_from_explorer_names() {
        let pc = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
        let dev = format!(r"{pc}\\?\usb#vid_04e8&pid_6860&ms_comp_mtp&samsung_android#6&1a2b3c&0&0000#{{6ac27878-a6fa-4155-ba85-f98f491d4f33}}");
        let chain = vec![
            (pc.to_string(), "Bu bilgisayar".to_string()),
            (dev.clone(), "Galaxy A15".to_string()),
            (format!(r"{dev}\SID-{{10001,,119453663232}}"), "Dahili depolama".to_string()),
            (format!(r"{dev}\SID-{{10001,,119453663232}}\{{0000}}"), "Download".to_string()),
            (format!(r"{dev}\SID-{{10001,,119453663232}}\{{0000}}\{{0001}}"), "Fotoğraflar".to_string()),
        ];
        let t = shell_target(&chain).unwrap();
        assert_eq!((t.vid, t.pid), (Some(0x04e8), Some(0x6860)));
        assert_eq!(t.device_name, "Galaxy A15");
        assert_eq!(t.storage_name.as_deref(), Some("Dahili depolama"));
        assert_eq!(t.folders, vec!["Download", "Fotoğraflar"]);
        // The phone itself (no storage picked yet).
        let t = shell_target(&chain[..2]).unwrap();
        assert_eq!((t.storage_name, t.folders.len()), (None, 0));
        // A normal folder is not a phone.
        assert!(shell_target(&[(r"C:\Users".into(), "Users".into())]).is_none());
    }
}
