use darter::{Links, Options};
use std::fs;
use std::path::Path;
use std::sync::{atomic::AtomicBool, Arc};

#[cfg(windows)]
fn dir_link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}
#[cfg(not(windows))]
fn dir_link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}
#[cfg(windows)]
fn file_link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}
#[cfg(not(windows))]
fn file_link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// src/real/a.txt, src/real/sub/b.txt, src/file_link -> real/a.txt,
/// src/dir_link -> real, src/real/sub/loop -> .. (a loop).
/// None when this machine may not create links.
fn setup(root: &Path) -> Option<std::path::PathBuf> {
    let src = root.join("src");
    fs::create_dir_all(src.join("real/sub")).unwrap();
    fs::write(src.join("real/a.txt"), b"aaa").unwrap();
    fs::write(src.join("real/sub/b.txt"), b"bb").unwrap();
    if file_link(&Path::new("real").join("a.txt"), &src.join("file_link")).is_err() {
        eprintln!("cannot create links here, test skipped");
        return None;
    }
    dir_link(Path::new("real"), &src.join("dir_link")).unwrap();
    dir_link(Path::new(".."), &src.join("real/sub/loop")).unwrap();
    Some(src)
}

fn run(src: &Path, dst: &Path, links: Links, update: bool) -> darter::Summary {
    let mut o = Options::new(src, dst);
    o.links = links;
    o.update = update;
    o.retries = 0;
    darter::run(o, Arc::new(AtomicBool::new(false))).unwrap()
}

#[test]
fn skip_counts_links_and_copies_nothing() {
    let t = tempfile::tempdir().unwrap();
    let Some(src) = setup(t.path()) else { return };
    let dst = t.path().join("dst");
    let s = run(&src, &dst, Links::Skip, false);
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    assert_eq!(s.files, 2);
    assert_eq!(s.symlinks_skipped, 3);
    assert!(!dst.join("file_link").exists());
    assert!(!dst.join("dir_link").exists());
}

#[test]
fn follow_copies_targets_and_cuts_loops() {
    let t = tempfile::tempdir().unwrap();
    let Some(src) = setup(t.path()) else { return };
    let dst = t.path().join("dst");
    let s = run(&src, &dst, Links::Follow, false);
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    // The link names are real files and folders now.
    assert_eq!(fs::read(dst.join("file_link")).unwrap(), b"aaa");
    assert_eq!(fs::read(dst.join("dir_link/a.txt")).unwrap(), b"aaa");
    assert_eq!(fs::read(dst.join("dir_link/sub/b.txt")).unwrap(), b"bb");
    assert!(!fs::symlink_metadata(dst.join("file_link"))
        .unwrap()
        .file_type()
        .is_symlink());
    // The loop was cut: no endless nesting.
    assert!(!dst.join("real/sub/loop/real/sub/loop").exists());
    assert!(s.symlinks_skipped >= 1);
}

#[test]
fn copy_makes_the_same_links() {
    let t = tempfile::tempdir().unwrap();
    let Some(src) = setup(t.path()) else { return };
    let dst = t.path().join("dst");
    let s = run(&src, &dst, Links::Copy, false);
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    for name in ["file_link", "dir_link", "real/sub/loop"] {
        let m = fs::symlink_metadata(dst.join(name)).unwrap();
        assert!(m.file_type().is_symlink(), "{name} is not a link");
        assert_eq!(
            fs::read_link(dst.join(name)).unwrap(),
            fs::read_link(src.join(name)).unwrap()
        );
    }
    assert_eq!(fs::read(dst.join("file_link")).unwrap(), b"aaa");
    assert_eq!(fs::read(dst.join("dir_link/sub/b.txt")).unwrap(), b"bb");
    // Second run with --update: links already there are skipped, not re-made.
    let s2 = run(&src, &dst, Links::Copy, true);
    assert!(s2.errors.is_empty(), "{:?}", s2.errors);
    assert!(s2.skipped >= 3);
}
