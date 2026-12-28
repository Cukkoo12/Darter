//! The source changes between being listed and being copied.

use darter::{Conflict, ConflictAsk, ConflictHook, LargeEngine, Options};
use std::fs::{self, File, Metadata, OpenOptions};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// The question about the taken name comes after listing: the moment to change the file.
struct Change(u64);
impl ConflictAsk for Change {
    fn ask(&self, src: &Path, _d: &Path, _sm: &Metadata, _dm: &Metadata) -> Conflict {
        let old = fs::read(src).unwrap();
        let mut new = old.clone();
        new.resize(self.0 as usize, 7);
        fs::write(src, new).unwrap();
        let f = OpenOptions::new().write(true).open(src).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(5000)).unwrap();
        Conflict::Replace
    }
}

fn copy_changing(from: usize, to: u64, large_limit: u64) {
    let t = tempfile::tempdir().unwrap();
    let (src, dst) = (t.path().join("src"), t.path().join("dst"));
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();
    fs::write(src.join("a.bin"), (0..from).map(|i| i as u8).collect::<Vec<_>>()).unwrap();
    File::create(dst.join("a.bin")).unwrap();
    let mut o = Options::new(&src, &dst);
    o.small_limit = o.small_limit.min(large_limit - 1);
    o.large_limit = large_limit;
    o.large_engine = LargeEngine::Darter;
    o.on_conflict = Some(ConflictHook(Arc::new(Change(to))));
    let s = darter::run(o, Arc::new(AtomicBool::new(false))).unwrap();
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    assert_eq!(s.bytes, to);
    let (a, b) = (src.join("a.bin"), dst.join("a.bin"));
    assert!(fs::read(&a).unwrap() == fs::read(&b).unwrap(), "content differs");
    assert_eq!(fs::metadata(a).unwrap().modified().unwrap(), fs::metadata(b).unwrap().modified().unwrap());
}

#[test]
fn a_big_file_that_grew_is_copied_whole() {
    copy_changing(3_000_000, 9_000_001, 1_000_000);
}

#[test]
fn a_big_file_that_shrank_is_copied() {
    copy_changing(9_000_000, 3_000_001, 1_000_000);
}

#[test]
fn a_small_file_that_grew_keeps_its_new_time() {
    copy_changing(1000, 5000, 1_000_000);
}
