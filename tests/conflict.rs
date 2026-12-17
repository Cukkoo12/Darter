use darter::{Conflict, ConflictAsk, ConflictHook, Options};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

struct Answer(Conflict, AtomicUsize);
impl ConflictAsk for Answer {
    fn ask(&self, _: &Path, _: &Path, _: &fs::Metadata, _: &fs::Metadata) -> Conflict {
        self.1.fetch_add(1, Ordering::SeqCst);
        self.0
    }
}

fn setup() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    fs::create_dir_all(src.join("sub")).unwrap();
    fs::create_dir_all(dst.join("sub")).unwrap();
    fs::write(src.join("a.txt"), b"new").unwrap();
    fs::write(src.join("sub/b.txt"), b"new b").unwrap();
    fs::write(src.join("c.txt"), b"only in source").unwrap();
    fs::write(dst.join("a.txt"), b"old").unwrap();
    fs::write(dst.join("sub/b.txt"), b"old b").unwrap();
    (t, src, dst)
}

fn run(src: &Path, dst: &Path, c: Conflict) -> (darter::Summary, usize) {
    let ans = Arc::new(Answer(c, AtomicUsize::new(0)));
    let mut o = Options::new(src, dst);
    o.on_conflict = Some(ConflictHook(ans.clone()));
    let s = darter::run(o, Arc::new(AtomicBool::new(false))).unwrap();
    (s, ans.1.load(Ordering::SeqCst))
}

#[test]
fn replace_overwrites() {
    let (_t, src, dst) = setup();
    let (s, asked) = run(&src, &dst, Conflict::Replace);
    assert_eq!(asked, 2);
    assert_eq!(s.files, 3);
    assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"new");
    assert_eq!(fs::read(dst.join("sub/b.txt")).unwrap(), b"new b");
}

#[test]
fn skip_keeps_old() {
    let (_t, src, dst) = setup();
    let (s, asked) = run(&src, &dst, Conflict::Skip);
    assert_eq!(asked, 2);
    assert_eq!(s.files, 1);
    assert_eq!(s.skipped, 2);
    assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"old");
    assert_eq!(fs::read(dst.join("c.txt")).unwrap(), b"only in source");
}

#[test]
fn keep_both_adds_numbered_copy() {
    let (_t, src, dst) = setup();
    fs::write(dst.join("a (2).txt"), b"taken").unwrap();
    let (s, _) = run(&src, &dst, Conflict::KeepBoth);
    assert_eq!(s.files, 3);
    assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"old");
    assert_eq!(fs::read(dst.join("a (2).txt")).unwrap(), b"taken");
    assert_eq!(fs::read(dst.join("a (3).txt")).unwrap(), b"new");
    assert_eq!(fs::read(dst.join("sub/b (2).txt")).unwrap(), b"new b");
}

#[test]
fn new_folder_is_never_asked() {
    let (t, src, _) = setup();
    let fresh = t.path().join("fresh");
    let (s, asked) = run(&src, &fresh, Conflict::Cancel);
    assert_eq!(asked, 0);
    assert_eq!(s.files, 3);
}

#[test]
fn cancel_stops() {
    let (_t, src, dst) = setup();
    let (s, _) = run(&src, &dst, Conflict::Cancel);
    assert!(s.cancelled);
    assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"old");
}

#[test]
fn update_does_not_ask_about_unchanged_files() {
    let (_t, src, dst) = setup();
    // Same content and time: c.txt is already there unchanged.
    fs::copy(src.join("c.txt"), dst.join("c.txt")).unwrap();
    let t = fs::metadata(src.join("c.txt")).unwrap().modified().unwrap();
    fs::File::options().write(true).open(dst.join("c.txt")).unwrap().set_modified(t).unwrap();
    // a.txt and sub/b.txt differ (an older time on the target).
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    for f in ["a.txt", "sub/b.txt"] {
        fs::File::options().write(true).open(dst.join(f)).unwrap().set_modified(old).unwrap();
    }
    let ans = Arc::new(Answer(Conflict::Skip, AtomicUsize::new(0)));
    let mut o = Options::new(&src, &dst);
    o.update = true;
    o.on_conflict = Some(ConflictHook(ans.clone()));
    let s = darter::run(o, Arc::new(AtomicBool::new(false))).unwrap();
    // Asked only about a.txt and sub/b.txt, which differ.
    assert_eq!(ans.1.load(Ordering::SeqCst), 2);
    assert_eq!(s.files, 0);
}
