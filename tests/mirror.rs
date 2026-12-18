use darter::{Mode, Options};
use std::fs;
use std::path::Path;
use std::sync::{atomic::AtomicBool, Arc};

fn put(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

fn run(src: &Path, dst: &Path, mode: Mode) -> darter::Summary {
    let mut o = Options::new(src, dst);
    o.mirror = true;
    o.mode = mode;
    o.retries = 0;
    darter::run(o, Arc::new(AtomicBool::new(false))).unwrap()
}

fn setup(root: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let (src, dst) = (root.join("src"), root.join("dst"));
    put(&src.join("keep.txt"), b"new");
    put(&src.join("sub/inner.txt"), b"in");
    put(&dst.join("keep.txt"), b"old");
    put(&dst.join("extra.txt"), b"x");
    put(&dst.join("sub/stale.txt"), b"s");
    put(&dst.join("gone/deep/a.txt"), b"a");
    put(&dst.join("gone/b.txt"), b"b");
    let mut perm = fs::metadata(dst.join("gone/b.txt")).unwrap().permissions();
    perm.set_readonly(true);
    fs::set_permissions(dst.join("gone/b.txt"), perm).unwrap();
    (src, dst)
}

#[test]
fn mirror_deletes_what_the_source_lacks() {
    let t = tempfile::tempdir().unwrap();
    let (src, dst) = setup(t.path());
    let s = run(&src, &dst, Mode::Copy);
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    assert_eq!(fs::read(dst.join("keep.txt")).unwrap(), b"new");
    assert!(dst.join("sub/inner.txt").exists());
    assert!(!dst.join("extra.txt").exists());
    assert!(!dst.join("sub/stale.txt").exists());
    assert!(!dst.join("gone").exists());
    // extra.txt, sub/stale.txt, gone, gone/deep, gone/deep/a.txt, gone/b.txt
    assert_eq!(s.deleted, 6);
}

#[test]
fn dry_run_lists_but_deletes_nothing() {
    let t = tempfile::tempdir().unwrap();
    let (src, dst) = setup(t.path());
    let s = run(&src, &dst, Mode::DryRun);
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    assert_eq!(s.deleted, 6);
    assert!(dst.join("extra.txt").exists());
    assert!(dst.join("gone/deep/a.txt").exists());
    assert_eq!(fs::read(dst.join("keep.txt")).unwrap(), b"old");
}

#[test]
fn an_empty_source_never_empties_the_destination() {
    let t = tempfile::tempdir().unwrap();
    let (src, dst) = (t.path().join("src"), t.path().join("dst"));
    fs::create_dir_all(&src).unwrap();
    put(&dst.join("precious.txt"), b"p");
    let s = run(&src, &dst, Mode::Copy);
    assert_eq!(s.errors.len(), 1, "{:?}", s.errors);
    assert_eq!(s.deleted, 0);
    assert!(dst.join("precious.txt").exists());
}

#[test]
fn a_link_in_the_destination_is_removed_not_followed() {
    let t = tempfile::tempdir().unwrap();
    let (src, dst) = (t.path().join("src"), t.path().join("dst"));
    put(&src.join("a.txt"), b"a");
    let outside = t.path().join("outside");
    put(&outside.join("data.txt"), b"important");
    fs::create_dir_all(&dst).unwrap();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_dir(&outside, dst.join("lnk")).is_ok();
    #[cfg(not(windows))]
    let made = std::os::unix::fs::symlink(&outside, dst.join("lnk")).is_ok();
    if !made {
        eprintln!("cannot create links here, test skipped");
        return;
    }
    let s = run(&src, &dst, Mode::Copy);
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    assert!(fs::symlink_metadata(dst.join("lnk")).is_err());
    assert_eq!(fs::read(outside.join("data.txt")).unwrap(), b"important");
    assert_eq!(s.deleted, 1);
}

#[test]
fn mirror_with_check_or_a_single_file_is_refused() {
    let t = tempfile::tempdir().unwrap();
    put(&t.path().join("f.txt"), b"f");
    let mut o = Options::new(t.path().join("f.txt"), t.path().join("out"));
    o.mirror = true;
    assert!(darter::run(o, Arc::new(AtomicBool::new(false))).is_err());
}
