//! Scanner: walks the source tree, creates destination folders first,
//! and queues files while it is still listing.

use crate::engine::{Job, Mode, OnError, Shared};
use crossbeam_channel::Sender;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::Ordering;

pub fn scan(sh: &Shared, tx: Sender<Job>) {
    let mode = sh.opts.mode;
    let mut stack = vec![(sh.src_root.clone(), sh.dst_root.clone(), sh.dst_fresh)];
    while let Some((sdir, ddir, fresh)) = stack.pop() {
        if sh.stopped() {
            return;
        }
        let rd = loop {
            match fs::read_dir(&sdir) {
                Ok(rd) => break Some(rd),
                Err(e) => match sh.fail(&sdir, &e, format!("cannot read folder: {e}"), true) {
                    OnError::Retry => continue,
                    OnError::Skip | OnError::Cancel => break None,
                },
            }
        };
        let Some(rd) = rd else {
            continue;
        };
        for ent in rd {
            let ent = match ent {
                Ok(e) => e,
                Err(e) => {
                    sh.fail(&sdir, &e, format!("cannot read folder entry: {e}"), false);
                    continue;
                }
            };
            let src = ent.path();
            let ft = match ent.file_type() {
                Ok(t) => t,
                Err(e) => {
                    sh.fail(&src, &e, format!("cannot read file type: {e}"), false);
                    continue;
                }
            };
            let dst = ddir.join(ent.file_name());
            if ft.is_symlink() {
                // Links and junctions are not followed in this version.
                sh.stats.symlinks.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            if ft.is_dir() {
                let mut child_fresh = false;
                if mode == Mode::Copy {
                    let made = loop {
                        match make_dir(&dst) {
                            Ok(fresh) => break Some(fresh),
                            Err(e) => match sh.fail(&dst, &e, format!("cannot create folder: {e}"), true) {
                                OnError::Retry => continue,
                                OnError::Skip | OnError::Cancel => break None,
                            },
                        }
                    };
                    match made {
                        Some(true) => {
                            sh.stats.dirs.fetch_add(1, Ordering::Relaxed);
                            child_fresh = true;
                        }
                        Some(false) => {}
                        None => continue,
                    }
                    // On Windows this comes from the directory listing, no extra call.
                    if let Ok(m) = ent.metadata() {
                        sh.dirs.lock().unwrap().push((dst.clone(), m));
                    }
                }
                stack.push((src, dst, child_fresh));
            } else if ft.is_file() {
                // On Windows this comes from the directory listing, no extra call.
                let meta = match ent.metadata() {
                    Ok(m) => m,
                    Err(e) => {
                        sh.fail(&src, &e, format!("cannot read file info: {e}"), false);
                        continue;
                    }
                };
                if tx.send(Job { src, dst, meta, fresh }).is_err() {
                    return;
                }
            }
        }
    }
}

/// Ok(true) = created, Ok(false) = already there.
fn make_dir(path: &Path) -> io::Result<bool> {
    match fs::create_dir(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            if path.is_dir() {
                Ok(false)
            } else {
                Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "a file with this name exists",
                ))
            }
        }
        Err(e) => Err(e),
    }
}

/// Counts the files and bytes under `paths` (links are not followed), adding to
/// `files` and `bytes` as it goes, so a progress window can show a total.
pub fn count(
    paths: &[std::path::PathBuf],
    files: &std::sync::atomic::AtomicU64,
    bytes: &std::sync::atomic::AtomicU64,
    stop: &std::sync::atomic::AtomicBool,
) {
    let mut stack: Vec<std::path::PathBuf> = Vec::new();
    for p in paths {
        match fs::symlink_metadata(p) {
            Ok(m) if m.is_dir() => stack.push(p.clone()),
            Ok(m) if m.is_file() => {
                files.fetch_add(1, Ordering::Relaxed);
                bytes.fetch_add(m.len(), Ordering::Relaxed);
            }
            _ => {}
        }
    }
    while let Some(dir) = stack.pop() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for ent in rd.flatten() {
            let Ok(ft) = ent.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(ent.path());
            } else if ft.is_file() {
                if let Ok(m) = ent.metadata() {
                    files.fetch_add(1, Ordering::Relaxed);
                    bytes.fetch_add(m.len(), Ordering::Relaxed);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    #[test]
    fn count_adds_files_and_bytes() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join("a/b")).unwrap();
        std::fs::write(t.path().join("a/x"), vec![0u8; 10]).unwrap();
        std::fs::write(t.path().join("a/b/y"), vec![0u8; 5]).unwrap();
        std::fs::write(t.path().join("z"), vec![0u8; 1]).unwrap();
        let (f, b, s) = (AtomicU64::new(0), AtomicU64::new(0), AtomicBool::new(false));
        super::count(&[t.path().join("a"), t.path().join("z")], &f, &b, &s);
        assert_eq!(f.load(Ordering::Relaxed), 3);
        assert_eq!(b.load(Ordering::Relaxed), 16);
    }
}
