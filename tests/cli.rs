use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn darter() -> Command {
    Command::new(env!("CARGO_BIN_EXE_darter"))
}

/// Small deterministic pseudo-random bytes.
fn bytes(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

/// A tree with files on all three copy paths (limits 4K and 64K in tests).
fn make_tree(root: &Path) -> Vec<PathBuf> {
    let files = [
        ("a.txt", 10),
        ("empty.bin", 0),
        ("sub/b.bin", 4096),
        ("sub/deep/c.bin", 20_000),
        ("sub/deep/deeper/big.bin", 200_000),
        ("ünicode klasör/şçğ ı.txt", 123),
        ("many/0.dat", 1),
    ];
    let mut out = Vec::new();
    for (i, (name, len)) in files.iter().enumerate() {
        let p = root.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, bytes(*len, i as u64)).unwrap();
        out.push(PathBuf::from(name));
    }
    for i in 1..300 {
        let name = format!("many/{i}.dat");
        fs::write(root.join(&name), bytes(i * 7, i as u64)).unwrap();
        out.push(PathBuf::from(name));
    }
    fs::create_dir_all(root.join("empty dir")).unwrap();
    out
}

fn json(out: &std::process::Output) -> serde_json::Value {
    let text = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(text.trim()).unwrap_or_else(|_| panic!("bad json: {text}"))
}

fn args(src: &Path, dst: &Path) -> Vec<String> {
    vec![
        src.display().to_string(),
        dst.display().to_string(),
        "--json".into(),
        "-q".into(),
        "--small-limit".into(),
        "4K".into(),
        "--large-limit".into(),
        "64K".into(),
        "--wait".into(),
        "0".into(),
    ]
}

#[test]
fn copies_tree_exactly() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    let files = make_tree(&src);
    let out = darter()
        .args(args(&src, &dst))
        .args(["-j", "8"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let j = json(&out);
    assert_eq!(j["files"], files.len() as u64);
    assert_eq!(j["errors"], 0);
    for f in &files {
        let a = fs::read(src.join(f)).unwrap();
        let b = fs::read(dst.join(f)).unwrap();
        assert_eq!(a, b, "content differs: {}", f.display());
        let ma = fs::metadata(src.join(f)).unwrap().modified().unwrap();
        let mb = fs::metadata(dst.join(f)).unwrap().modified().unwrap();
        assert_eq!(ma, mb, "modified time differs: {}", f.display());
    }
    assert!(dst.join("empty dir").is_dir());
    // No temp files left behind.
    let big_dir = dst.join("sub/deep/deeper");
    let names: Vec<_> = fs::read_dir(big_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1);
}

#[test]
fn update_skips_unchanged() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    let files = make_tree(&src);
    assert!(darter()
        .args(args(&src, &dst))
        .output()
        .unwrap()
        .status
        .success());
    // Change one file.
    fs::write(src.join("a.txt"), b"changed content").unwrap();
    let out = darter()
        .args(args(&src, &dst))
        .arg("--update")
        .output()
        .unwrap();
    let j = json(&out);
    assert_eq!(j["files"], 1);
    assert_eq!(j["skipped"], files.len() as u64 - 1);
    assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"changed content");
}

#[test]
fn dry_run_writes_nothing() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    let files = make_tree(&src);
    let out = darter()
        .args(args(&src, &dst))
        .arg("--dry-run")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(json(&out)["files"], files.len() as u64);
    assert!(!dst.exists());
    // Text mode lists the files.
    let out = darter()
        .arg(&src)
        .arg(&dst)
        .args(["-n", "-q"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("a.txt"));
    assert!(!dst.exists());
}

#[test]
fn verify_and_check() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    let files = make_tree(&src);
    let out = darter()
        .args(args(&src, &dst))
        .arg("--verify")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(json(&out)["verified"], files.len() as u64);

    let ok = darter()
        .args(args(&src, &dst))
        .arg("--check")
        .output()
        .unwrap();
    assert!(ok.status.success());
    assert_eq!(json(&ok)["files"], files.len() as u64);

    // Break one file and remove another: check must fail.
    fs::write(dst.join("sub/b.bin"), b"broken").unwrap();
    fs::remove_file(dst.join("many/5.dat")).unwrap();
    let bad = darter()
        .args(args(&src, &dst))
        .arg("--check")
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    assert_eq!(json(&bad)["errors"], 2);
}

#[test]
fn errors_are_reported_and_copy_goes_on() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    let files = make_tree(&src);
    // A file in the target blocks the "sub" folder.
    fs::create_dir_all(&dst).unwrap();
    fs::write(dst.join("sub"), b"in the way").unwrap();
    let out = darter()
        .args(args(&src, &dst))
        .arg("--retries")
        .arg("0")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let j = json(&out);
    assert_eq!(j["errors"], 1);
    let msg = j["error_list"][0]["error"].as_str().unwrap();
    assert!(msg.contains("cannot create folder"), "{msg}");
    // Everything outside "sub" was still copied.
    let outside = files.iter().filter(|f| !f.starts_with("sub")).count() as u64;
    assert_eq!(j["files"], outside);
    assert!(dst.join("many/42.dat").is_file());
}

#[test]
fn overwrites_existing_and_readonly() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    make_tree(&src);
    assert!(darter()
        .args(args(&src, &dst))
        .output()
        .unwrap()
        .status
        .success());
    let target = dst.join("a.txt");
    let mut p = fs::metadata(&target).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(&target, p).unwrap();
    fs::write(src.join("a.txt"), b"new").unwrap();
    let out = darter().args(args(&src, &dst)).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(fs::read(&target).unwrap(), b"new");
}

#[test]
fn single_file_and_bad_args() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let files = make_tree(&src);
    let _ = files;
    // Single file into an existing folder.
    let into = t.path().join("into");
    fs::create_dir_all(&into).unwrap();
    let out = darter()
        .args(args(&src.join("sub/b.bin"), &into))
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        fs::read(into.join("b.bin")).unwrap(),
        fs::read(src.join("sub/b.bin")).unwrap()
    );

    // Destination inside source is refused.
    let out = darter()
        .args(args(&src, &src.join("sub/inside")))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    // Missing source.
    let out = darter()
        .args(args(&t.path().join("nope"), &into))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn long_paths() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    // About 330 characters deep.
    let mut deep = src.clone();
    for i in 0..11 {
        deep = deep.join(format!("folder_with_a_long_name_{i:02}"));
    }
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("small.txt"), b"hi").unwrap();
    fs::write(deep.join("mid.bin"), bytes(10_000, 1)).unwrap();
    fs::write(deep.join("big.bin"), bytes(100_000, 2)).unwrap();
    let out = darter().args(args(&src, &dst)).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(json(&out)["files"], 3);
}

#[test]
fn large_engine_copies_exact_bytes_and_times() {
    use darter::{LargeEngine, Options};
    use std::sync::{atomic::AtomicBool, Arc};
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    let sizes = [1usize, 4095, 4096, 4097, (3 << 20) + 17, 9 << 20];
    for (i, &n) in sizes.iter().enumerate() {
        let data: Vec<u8> = (0..n).map(|j| (j * 31 + i * 7) as u8).collect();
        std::fs::write(src.join("sub").join(format!("f{i}.bin")), data).unwrap();
    }
    let dst = dir.path().join("dst");
    let mut o = Options::new(&src, &dst);
    o.small_limit = 0;
    o.large_limit = 1;
    o.large_engine = LargeEngine::Darter;
    o.large_block = Some(1 << 20);
    let s = darter::run(o, Arc::new(AtomicBool::new(false))).unwrap();
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    assert_eq!(s.large_darter, sizes.len() as u64);
    for i in 0..sizes.len() {
        let a = src.join("sub").join(format!("f{i}.bin"));
        let b = dst.join("sub").join(format!("f{i}.bin"));
        assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
        let (ma, mb) = (std::fs::metadata(&a).unwrap(), std::fs::metadata(&b).unwrap());
        assert_eq!(ma.modified().unwrap(), mb.modified().unwrap());
        assert!(!dst.join("sub").join(format!(".f{i}.bin.darter-tmp")).exists());
    }
}
