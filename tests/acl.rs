#![cfg(windows)]

use darter::Options;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{atomic::AtomicBool, Arc};

/// `icacls` output without the file name, so two files can be compared.
fn acl_of(p: &Path) -> String {
    let out = Command::new("icacls").arg(p).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let name = p.display().to_string();
    text.replace(&name, "")
        .lines()
        .filter(|l| !l.contains("Successfully processed") && !l.trim().is_empty())
        .map(|l| l.trim().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn icacls(p: &Path, args: &[&str]) {
    let st = Command::new("icacls").arg(p).args(args).output().unwrap();
    assert!(st.status.success(), "{}", String::from_utf8_lossy(&st.stdout));
}

fn copy(src: &Path, dst: &Path, acl: bool) {
    let mut o = Options::new(src, dst);
    o.acl = acl;
    o.retries = 0;
    let s = darter::run(o, Arc::new(AtomicBool::new(false))).unwrap();
    assert!(s.errors.is_empty(), "{:?}", s.errors);
}

fn setup(root: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let src = root.join("src");
    fs::create_dir_all(src.join("sub")).unwrap();
    fs::write(src.join("a.txt"), b"data").unwrap();
    fs::write(src.join("sub/b.txt"), b"data").unwrap();
    // A permission set that differs from what a new file would inherit:
    // Everyone read-only plus the current user full control, with the inherited entries turned into plain ones (inheritance:d keeps them, so reading stays possible).
    let user = std::env::var("USERNAME").unwrap();
    for (p, inh) in [(src.join("a.txt"), ""), (src.join("sub"), "(OI)(CI)")] {
        icacls(&p, &["/grant", &format!("{user}:{inh}(F)")]);
        icacls(&p, &["/grant", &format!("*S-1-1-0:{inh}(R)")]);
        icacls(&p, &["/inheritance:d"]);
    }
    (src, root.join("dst"))
}

#[test]
fn acl_is_copied_for_files_and_folders() {
    let t = tempfile::tempdir().unwrap();
    let (src, dst) = setup(t.path());
    copy(&src, &dst, true);
    assert_eq!(acl_of(&dst.join("a.txt")), acl_of(&src.join("a.txt")));
    assert_eq!(acl_of(&dst.join("sub")), acl_of(&src.join("sub")));
    assert!(acl_of(&dst.join("a.txt")).contains("Everyone") || acl_of(&dst.join("a.txt")).contains("S-1-1-0"));
}

#[test]
fn without_acl_the_file_inherits_from_its_folder() {
    let t = tempfile::tempdir().unwrap();
    let (src, dst) = setup(t.path());
    copy(&src, &dst, false);
    assert_ne!(acl_of(&dst.join("a.txt")), acl_of(&src.join("a.txt")));
}
