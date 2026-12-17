use darter::{ErrorAsk, ErrorHook, OnError, Options};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Gives the answers in order (the last one repeats) and can run a fix first.
struct Answers {
    list: Vec<OnError>,
    asked: AtomicUsize,
    paths: Mutex<Vec<PathBuf>>,
    fix: Option<Box<dyn Fn() + Send + Sync>>,
}

impl ErrorAsk for Answers {
    fn ask(&self, path: &Path, _err: &io::Error, _can_retry: bool) -> OnError {
        let n = self.asked.fetch_add(1, Ordering::SeqCst);
        self.paths.lock().unwrap().push(path.to_path_buf());
        if let Some(f) = &self.fix {
            f();
        }
        self.list[n.min(self.list.len() - 1)]
    }
}

fn answers(list: &[OnError], fix: Option<Box<dyn Fn() + Send + Sync>>) -> Arc<Answers> {
    Arc::new(Answers { list: list.to_vec(), asked: AtomicUsize::new(0), paths: Mutex::new(Vec::new()), fix })
}

fn run(src: &Path, dst: &Path, a: &Arc<Answers>) -> darter::Summary {
    let mut o = Options::new(src, dst);
    o.retries = 0;
    o.on_error = Some(ErrorHook(a.clone()));
    darter::run(o, Arc::new(AtomicBool::new(false))).unwrap()
}

/// src with a.txt, c.txt and sub/b.txt; dst has a file named "sub" in the way.
fn blocked() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    fs::create_dir_all(src.join("sub")).unwrap();
    fs::write(src.join("a.txt"), b"a").unwrap();
    fs::write(src.join("c.txt"), b"c").unwrap();
    fs::write(src.join("sub/b.txt"), b"b").unwrap();
    fs::create_dir_all(&dst).unwrap();
    fs::write(dst.join("sub"), b"in the way").unwrap();
    (t, src, dst)
}

#[test]
fn skip_leaves_it_out_without_an_error() {
    let (_t, src, dst) = blocked();
    let a = answers(&[OnError::Skip], None);
    let s = run(&src, &dst, &a);
    assert_eq!(a.asked.load(Ordering::SeqCst), 1);
    assert_eq!(a.paths.lock().unwrap()[0], dst.join("sub"));
    assert!(s.errors.is_empty());
    assert_eq!(s.skipped, 1);
    assert_eq!(s.files, 2);
    assert!(!s.cancelled);
}

#[test]
fn retry_after_the_cause_is_fixed() {
    let (_t, src, dst) = blocked();
    let in_way = dst.join("sub");
    let a = answers(&[OnError::Retry], Some(Box::new(move || {
        let _ = fs::remove_file(&in_way);
    })));
    let s = run(&src, &dst, &a);
    assert_eq!(a.asked.load(Ordering::SeqCst), 1);
    assert!(s.errors.is_empty());
    assert_eq!(s.files, 3);
    assert_eq!(fs::read(dst.join("sub/b.txt")).unwrap(), b"b");
}

#[test]
fn cancel_stops_the_copy() {
    let (_t, src, dst) = blocked();
    let a = answers(&[OnError::Cancel], None);
    let s = run(&src, &dst, &a);
    assert!(s.cancelled);
    assert!(s.errors.is_empty());
}

#[test]
fn failed_file_is_asked_about() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"a").unwrap();
    fs::write(src.join("c.txt"), b"c").unwrap();
    // A folder where the file should go: copying a.txt fails.
    fs::create_dir_all(dst.join("a.txt")).unwrap();
    let a = answers(&[OnError::Skip], None);
    let s = run(&src, &dst, &a);
    assert_eq!(a.asked.load(Ordering::SeqCst), 1);
    assert_eq!(a.paths.lock().unwrap()[0], src.join("a.txt"));
    assert!(s.errors.is_empty());
    assert_eq!(s.files, 1);
    assert_eq!(s.skipped, 1);
}

#[test]
fn destination_root_is_asked_about() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"a").unwrap();
    let file = t.path().join("file");
    fs::write(&file, b"x").unwrap();
    let dst = file.join("dst");
    let a = answers(&[OnError::Skip], None);
    let s = run(&src, &dst, &a);
    assert_eq!(a.asked.load(Ordering::SeqCst), 1);
    assert_eq!(s.files, 0);
    assert_eq!(s.skipped, 1);
    assert!(!s.cancelled);
    let a = answers(&[OnError::Cancel], None);
    assert!(run(&src, &dst, &a).cancelled);
}

#[test]
fn without_a_hook_errors_are_listed() {
    let (_t, src, dst) = blocked();
    let mut o = Options::new(&src, &dst);
    o.retries = 0;
    let s = darter::run(o, Arc::new(AtomicBool::new(false))).unwrap();
    assert_eq!(s.errors.len(), 1);
    assert_eq!(s.files, 2);
}
