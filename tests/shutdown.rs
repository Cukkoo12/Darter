//! `--shutdown`. Only in debug builds: those write a file instead of turning the PC off.
#![cfg(all(windows, debug_assertions))]

use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, src: &str, extra: &[&str]) -> (Output, bool) {
    let mark = dir.join("off.txt");
    let out = Command::new(env!("CARGO_BIN_EXE_darter"))
        .arg(dir.join(src))
        .arg(dir.join("out"))
        .arg("--shutdown")
        .args(extra)
        .env("DARTER_TEST_SHUTDOWN_FILE", &mark)
        .env("DARTER_TEST_SHUTDOWN_SECS", "1")
        .output()
        .unwrap();
    (out, mark.exists())
}

#[test]
fn after_a_good_copy_only() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("src")).unwrap();
    std::fs::write(d.path().join("src/a.txt"), "a").unwrap();

    // The source is not there.
    let (out, off) = run(d.path(), "missing", &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(!off);

    // Nothing is copied: not allowed together.
    let (out, off) = run(d.path(), "src", &["--dry-run"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(!off);

    // One file cannot be read.
    {
        use std::os::windows::fs::OpenOptionsExt;
        let _held = std::fs::OpenOptions::new().read(true).share_mode(0).open(d.path().join("src/a.txt")).unwrap();
        let (out, off) = run(d.path(), "src", &["--retries", "0"]);
        assert_eq!(out.status.code(), Some(1));
        assert!(!off);
        assert!(String::from_utf8_lossy(&out.stderr).contains("Not shutting down"));
    }

    // While somebody else copies it waits, and goes on after that.
    let awake = darter::awake::Awake::new();
    let dir = d.path().to_path_buf();
    let t = std::thread::spawn(move || run(&dir, "src", &["--json"]));
    std::thread::sleep(std::time::Duration::from_secs(4));
    assert!(!d.path().join("off.txt").exists());
    drop(awake);
    let (out, off) = t.join().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(off);
    assert!(String::from_utf8_lossy(&out.stderr).contains("Waiting for another Darter copy"));
    // The summary for scripts stays clean.
    serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap();
    assert_eq!(std::fs::read(d.path().join("out/a.txt")).unwrap(), b"a");
}
