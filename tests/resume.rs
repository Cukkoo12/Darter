use darter::{resume, LargeEngine, Options};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{atomic::AtomicBool, Arc};

const LEN: usize = 48 << 20;

fn data() -> Vec<u8> {
    (0..LEN).map(|i| (i.wrapping_mul(2654435761) >> 11) as u8).collect()
}

fn run(src: &Path, dst: &Path, resume: bool) -> darter::Summary {
    let mut o = Options::new(src, dst);
    o.small_limit = 0;
    o.large_limit = 1;
    o.large_engine = LargeEngine::Darter;
    o.large_block = Some(1 << 20);
    o.resume = resume;
    o.retries = 0;
    darter::run(o, Arc::new(AtomicBool::new(false))).unwrap()
}

/// src/big.bin and a half copy of it as a previous run would have left it:
/// the first 30 MB written (with a marker in the first 4096 bytes, so a copy
/// that really goes on from there can be told from one that starts over).
fn setup(root: &Path) -> (PathBuf, PathBuf, PathBuf, Vec<u8>) {
    let src = root.join("src");
    let dst = root.join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();
    let want = data();
    fs::write(src.join("big.bin"), &want).unwrap();
    let tmp = dst.join(".big.bin.darter-tmp");
    let mut half = want[..30 << 20].to_vec();
    half[..4096].fill(0xEE);
    fs::write(&tmp, &half).unwrap();
    let meta = fs::metadata(src.join("big.bin")).unwrap();
    resume::save(&tmp, &meta, 30 << 20);
    (src, dst, tmp, want)
}

#[test]
fn resume_goes_on_from_the_saved_point() {
    let t = tempfile::tempdir().unwrap();
    let (src, dst, tmp, want) = setup(t.path());
    let s = run(&src, &dst, true);
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    assert_eq!(s.large_darter, 1);
    let got = fs::read(dst.join("big.bin")).unwrap();
    assert_eq!(got.len(), LEN);
    // The marker survives: the first part was not copied again ...
    assert!(got[..4096].iter().all(|&b| b == 0xEE));
    // ... and everything after it is the source.
    assert!(got[4096..] == want[4096..]);
    assert!(!tmp.exists());
    assert!(!resume::part_path(&tmp).exists());
}

#[test]
fn without_resume_the_half_copy_is_thrown_away() {
    let t = tempfile::tempdir().unwrap();
    let (src, dst, tmp, want) = setup(t.path());
    let s = run(&src, &dst, false);
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    assert!(fs::read(dst.join("big.bin")).unwrap() == want);
    assert!(!tmp.exists());
    assert!(!resume::part_path(&tmp).exists());
}

#[test]
fn a_changed_source_starts_over() {
    let t = tempfile::tempdir().unwrap();
    let (src, dst, tmp, _) = setup(t.path());
    // The source changes after the half copy was made.
    let mut other = data();
    other[100] ^= 0xFF;
    other.push(7);
    fs::write(src.join("big.bin"), &other).unwrap();
    let s = run(&src, &dst, true);
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    assert!(fs::read(dst.join("big.bin")).unwrap() == other);
    assert!(!tmp.exists());
}

/// A real run that is stopped part way, then a second run that finishes it.
/// (If this machine copies 160 MB before the stop is seen, there is nothing to resume and the test ends early.)
#[test]
fn a_stopped_copy_is_finished_by_the_next_run() {
    use std::sync::atomic::Ordering;
    let t = tempfile::tempdir().unwrap();
    let (src, dst) = (t.path().join("src"), t.path().join("dst"));
    fs::create_dir_all(&src).unwrap();
    let big: Vec<u8> = (0..160usize << 20).map(|i| (i.wrapping_mul(40503) >> 5) as u8).collect();
    fs::write(src.join("big.bin"), &big).unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let stats = Arc::new(darter::engine::Stats::default());
    let watcher = {
        let (stop, stats) = (stop.clone(), stats.clone());
        std::thread::spawn(move || {
            while stats.live.load(Ordering::Relaxed) < 48 << 20 {
                if stats.files.load(Ordering::Relaxed) > 0 {
                    return;
                }
                std::thread::yield_now();
            }
            stop.store(true, Ordering::Relaxed);
        })
    };
    let mut o = Options::new(&src, &dst);
    o.small_limit = 0;
    o.large_limit = 1;
    o.large_engine = LargeEngine::Darter;
    o.large_block = Some(1 << 20);
    o.resume = true;
    o.retries = 0;
    o.stats = Some(stats);
    let s = darter::run(o, stop).unwrap();
    watcher.join().unwrap();
    if !s.cancelled {
        eprintln!("copy finished before the stop was seen, nothing to resume");
        return;
    }
    let tmp = dst.join(".big.bin.darter-tmp");
    assert!(!dst.join("big.bin").exists());
    assert!(tmp.exists() && resume::part_path(&tmp).exists());

    let s2 = run(&src, &dst, true);
    assert!(s2.errors.is_empty(), "{:?}", s2.errors);
    assert!(fs::read(dst.join("big.bin")).unwrap() == big);
    assert!(!tmp.exists() && !resume::part_path(&tmp).exists());
}
