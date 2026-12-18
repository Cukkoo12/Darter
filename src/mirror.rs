//! Mirror mode: after the copy, removes what is in the destination but not in
//! the source. Nothing is deleted unless the whole source was listed.

use crate::engine::{Mode, Shared};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

pub fn run(sh: &Shared) {
    if sh.incomplete.load(Ordering::Relaxed) {
        sh.error(
            &sh.src_root,
            "mirror: the source could not be listed completely, nothing was deleted",
        );
        return;
    }
    // An empty source is most likely a wrong or unavailable path: never empty the destination for it.
    match fs::read_dir(&sh.src_root) {
        Ok(mut rd) => {
            if rd.next().is_none() {
                sh.error(&sh.src_root, "mirror: the source is empty, nothing was deleted");
                return;
            }
        }
        Err(e) => {
            sh.error(&sh.src_root, format!("mirror: cannot read the source: {e}"));
            return;
        }
    }
    if !sh.dst_root.is_dir() {
        return;
    }
    let mut stack: Vec<(PathBuf, PathBuf)> = vec![(sh.src_root.clone(), sh.dst_root.clone())];
    while let Some((sdir, ddir)) = stack.pop() {
        if sh.stopped() {
            return;
        }
        let rd = match fs::read_dir(&ddir) {
            Ok(rd) => rd,
            Err(e) => {
                sh.error(&ddir, format!("mirror: cannot read folder: {e}"));
                continue;
            }
        };
        for ent in rd {
            let ent = match ent {
                Ok(e) => e,
                Err(e) => {
                    sh.error(&ddir, format!("mirror: cannot read folder entry: {e}"));
                    continue;
                }
            };
            let dst = ent.path();
            let src = sdir.join(ent.file_name());
            let Ok(ft) = ent.file_type() else {
                sh.error(&dst, "mirror: cannot read file type");
                continue;
            };
            if fs::symlink_metadata(&src).is_ok() {
                // Also in the source: keep it, and look inside real folders.
                if ft.is_dir() && !ft.is_symlink() && fs::metadata(&src).map(|m| m.is_dir()).unwrap_or(false) {
                    stack.push((src, dst));
                }
                continue;
            }
            remove(sh, &dst, ft.is_dir() && !ft.is_symlink(), &ft);
        }
    }
}

/// Deletes one entry (a folder with everything in it); in dry-run mode only lists it.
fn remove(sh: &Shared, path: &Path, is_dir: bool, ft: &fs::FileType) {
    let count = if is_dir { 1 + count_inside(path) } else { 1 };
    if sh.opts.mode == Mode::DryRun {
        if sh.opts.list {
            let _g = sh.out_lock.lock().unwrap();
            println!("delete: {}", crate::paths::rel(path, &sh.dst_root).display());
        }
        sh.stats.deleted.fetch_add(count, Ordering::Relaxed);
        return;
    }
    let res = if is_dir {
        remove_tree(path)
    } else {
        remove_file_or_link(path, ft)
    };
    match res {
        Ok(()) => {
            sh.stats.deleted.fetch_add(count, Ordering::Relaxed);
        }
        Err(e) => {
            sh.error(path, format!("mirror: cannot delete: {e}"));
        }
    }
}

fn remove_file_or_link(path: &Path, ft: &fs::FileType) -> io::Result<()> {
    crate::meta::clear_blocking_attrs(path);
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;
        if ft.is_symlink_dir() {
            return fs::remove_dir(path);
        }
    }
    let _ = ft;
    fs::remove_file(path)
}

/// Links inside are removed, never followed.
fn remove_tree(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(_) => {
            // A read-only file or folder inside: clear what blocks and try once more.
            clear_tree(path);
            fs::remove_dir_all(path)
        }
    }
}

fn clear_tree(path: &Path) {
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        crate::meta::clear_blocking_attrs(&dir);
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for ent in rd.flatten() {
            let p = ent.path();
            match ent.file_type() {
                Ok(t) if t.is_dir() && !t.is_symlink() => stack.push(p),
                _ => {
                    crate::meta::clear_blocking_attrs(&p);
                }
            }
        }
    }
}

/// Files and folders inside `dir` (links count once, not followed).
fn count_inside(dir: &Path) -> u64 {
    let mut n = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for ent in rd.flatten() {
            n += 1;
            if let Ok(t) = ent.file_type() {
                if t.is_dir() && !t.is_symlink() {
                    stack.push(ent.path());
                }
            }
        }
    }
    n
}
