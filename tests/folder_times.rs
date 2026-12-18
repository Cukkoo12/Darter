use std::fs;
use std::sync::{atomic::AtomicBool, Arc};
use std::time::{Duration, SystemTime};

fn old_time(path: &std::path::Path, secs_ago: u64) -> SystemTime {
    let t = SystemTime::now() - Duration::from_secs(secs_ago);
    let m = fs::metadata(path).unwrap();
    // Build a metadata-like source by touching the folder itself.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let _ = m;
        let f = fs::OpenOptions::new()
            .access_mode(0x100) // FILE_WRITE_ATTRIBUTES
            .share_mode(7)
            .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS
            .open(path)
            .unwrap();
        f.set_times(fs::FileTimes::new().set_modified(t)).unwrap();
    }
    #[cfg(not(windows))]
    {
        let _ = m;
        fs::File::open(path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(t))
            .unwrap();
    }
    fs::metadata(path).unwrap().modified().unwrap()
}

#[test]
fn folders_keep_their_modified_time() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    fs::create_dir_all(src.join("a/b")).unwrap();
    fs::create_dir_all(src.join("empty")).unwrap();
    fs::write(src.join("a/b/f.txt"), b"hello").unwrap();
    fs::write(src.join("a/g.txt"), b"hi").unwrap();
    // Set folder times after the files exist (writing a file changes its folder).
    let t_b = old_time(&src.join("a/b"), 5 * 86_400);
    let t_a = old_time(&src.join("a"), 4 * 86_400);
    let t_e = old_time(&src.join("empty"), 3 * 86_400);
    let t_root = old_time(&src, 2 * 86_400);

    let dst = dir.path().join("dst");
    let s = darter::run(
        darter::Options::new(&src, &dst),
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert!(s.errors.is_empty(), "{:?}", s.errors);

    let mt = |p: &str| fs::metadata(dst.join(p)).unwrap().modified().unwrap();
    assert_eq!(mt("a/b"), t_b);
    assert_eq!(mt("a"), t_a);
    assert_eq!(mt("empty"), t_e);
    assert_eq!(fs::metadata(&dst).unwrap().modified().unwrap(), t_root);
}
