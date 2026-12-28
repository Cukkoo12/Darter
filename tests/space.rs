//! Too little free space is noticed before the disk is full.
#![cfg(windows)]

use darter::space::NoSpace;
use darter::{ErrorAsk, ErrorHook, OnError, Options, Summary};
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

/// Takes no space itself, but says it is 8 TB big.
fn huge(path: &Path) {
    let f = File::create(path).unwrap();
    let ok = Command::new("fsutil").args(["sparse", "setflag"]).arg(path).output().unwrap().status.success();
    assert!(ok, "fsutil sparse setflag");
    f.set_len(8 << 40).unwrap();
}

struct Answer(OnError, AtomicUsize);
impl ErrorAsk for Answer {
    fn ask(&self, _p: &Path, err: &io::Error, can_retry: bool) -> OnError {
        let e = err.get_ref().and_then(|e| e.downcast_ref::<NoSpace>()).expect("another error");
        assert!(can_retry && e.needed >= 8 << 40 && e.free < e.needed);
        // Trying again without freeing anything asks again.
        if self.1.fetch_add(1, Ordering::SeqCst) == 0 { OnError::Retry } else { self.0 }
    }
}

fn run(src: &Path, dst: &Path, answer: Option<OnError>) -> (Summary, usize) {
    let mut o = Options::new(src, dst);
    let a = Arc::new(Answer(answer.unwrap_or(OnError::Skip), AtomicUsize::new(0)));
    if answer.is_some() {
        o.on_error = Some(ErrorHook(a.clone()));
    }
    let s = darter::run(o, Arc::new(AtomicBool::new(false))).unwrap();
    (s, a.1.load(Ordering::SeqCst))
}

#[test]
fn a_file_that_does_not_fit_is_not_begun() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("huge.bin");
    huge(&src);
    let (s, _) = run(&src, &t.path().join("copy.bin"), None);
    assert_eq!(s.errors.len(), 1, "{:?}", s.errors);
    assert!(s.errors[0].message.starts_with("not enough free space"), "{}", s.errors[0].message);
    assert!(!s.cancelled && s.files == 0);
    assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
}

#[test]
fn a_folder_that_does_not_fit_ends_the_copy() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    fs::create_dir(&src).unwrap();
    huge(&src.join("huge.bin"));
    fs::write(src.join("small"), b"x").unwrap();
    let (s, _) = run(&src, &t.path().join("dst"), None);
    assert!(!s.cancelled);
    assert!(s.errors.iter().any(|e| e.message.starts_with("not enough free space")), "{:?}", s.errors);
    assert!(!t.path().join("dst/huge.bin").exists());
}

#[test]
fn skip_and_cancel_are_kept_apart() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("huge.bin");
    huge(&src);
    let (s, asked) = run(&src, &t.path().join("a.bin"), Some(OnError::Skip));
    assert_eq!((asked, s.skipped, s.cancelled, s.errors.len()), (2, 1, false, 0));
    let (s, asked) = run(&src, &t.path().join("b.bin"), Some(OnError::Cancel));
    assert_eq!((asked, s.cancelled, s.errors.len()), (2, true, 0));
}

#[test]
fn what_fits_is_copied() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    fs::create_dir(&src).unwrap();
    for i in 0..50 {
        fs::write(src.join(i.to_string()), vec![1u8; 1000]).unwrap();
    }
    let (s, _) = run(&src, &t.path().join("dst"), None);
    assert_eq!((s.files, s.errors.len(), s.cancelled), (50, 0, false));
}

struct NeverNoSpace(AtomicUsize);
impl ErrorAsk for NeverNoSpace {
    fn ask(&self, _p: &Path, err: &io::Error, _can_retry: bool) -> OnError {
        if err.get_ref().is_some_and(|e| e.is::<NoSpace>()) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
        OnError::Skip
    }
}

/// The half copy already holds a part of the space the file needs.
#[test]
fn going_on_with_a_half_copy_is_not_refused() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("huge.bin");
    huge(&src);
    let mut o = Options::new(&src, t.path().join("copy.bin"));
    let a = Arc::new(NeverNoSpace(AtomicUsize::new(0)));
    o.on_error = Some(ErrorHook(a.clone()));
    o.resume = true;
    o.retries = 0;
    let s = darter::run(o, Arc::new(AtomicBool::new(false))).unwrap();
    assert_eq!((a.0.load(Ordering::SeqCst), s.files), (0, 0));
}
