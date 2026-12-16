//! Pipeline: scanner -> job queue -> copy workers.

use crate::{copy, disk, verify, walk};
use anyhow::{bail, Context, Result};
use crossbeam_channel::bounded;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Normal copy.
    Copy,
    /// Show what would be copied, write nothing.
    DryRun,
    /// Compare source and destination by xxh3, write nothing.
    Check,
}

#[derive(Debug, Clone)]
pub struct Options {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub mode: Mode,
    pub threads: Option<usize>,
    pub update: bool,
    pub verify: bool,
    pub retries: u32,
    pub wait: Duration,
    pub small_limit: u64,
    pub large_limit: u64,
    pub progress: bool,
    /// Print each file in dry-run mode.
    pub list: bool,
    /// Live counters to watch from outside (for example a progress window).
    /// When None, run() makes its own.
    pub stats: Option<Arc<Stats>>,
    /// Asked when a file with the same name is already in the destination.
    /// When None, the file is overwritten (command-line behaviour).
    pub on_conflict: Option<ConflictHook>,
}

/// What to do with a file whose name is already taken in the destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conflict {
    Replace,
    Skip,
    /// Copy it under a new name, like "name (2).txt".
    KeepBoth,
    /// Stop the whole copy.
    Cancel,
}

/// Decides name clashes; may block (for example while a dialog is open).
pub trait ConflictAsk: Send + Sync {
    fn ask(&self, src: &Path, dst: &Path, src_meta: &Metadata, dst_meta: &Metadata) -> Conflict;
}

#[derive(Clone)]
pub struct ConflictHook(pub Arc<dyn ConflictAsk>);

impl std::fmt::Debug for ConflictHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ConflictHook")
    }
}

impl Options {
    pub fn new(src: impl Into<PathBuf>, dst: impl Into<PathBuf>) -> Self {
        Options {
            src: src.into(),
            dst: dst.into(),
            mode: Mode::Copy,
            threads: None,
            update: false,
            verify: false,
            retries: 2,
            wait: Duration::from_secs(1),
            small_limit: 1 << 20,
            large_limit: 256 << 20,
            progress: false,
            list: false,
            stats: None,
            on_conflict: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ErrorItem {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Default, Debug)]
pub struct Stats {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    /// Bytes of large files still in flight (for the progress line only).
    pub live: AtomicU64,
    pub skipped: AtomicU64,
    pub symlinks: AtomicU64,
    pub dirs: AtomicU64,
    pub errors: AtomicU64,
    /// The file a worker started last (for a progress window).
    pub current: Mutex<PathBuf>,
}

pub struct Job {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub meta: Metadata,
    /// The destination folder was created by this run, so nothing can clash.
    pub fresh: bool,
}

pub struct Shared {
    pub opts: Options,
    pub src_root: PathBuf,
    pub dst_root: PathBuf,
    /// The destination root did not exist before this run.
    pub dst_fresh: bool,
    pub stats: Arc<Stats>,
    pub stop: Arc<AtomicBool>,
    errors: Mutex<Vec<ErrorItem>>,
    pub copied: Mutex<Vec<(PathBuf, PathBuf)>>,
    pub out_lock: Mutex<()>,
}

impl Shared {
    pub fn error(&self, path: &Path, message: impl Into<String>) {
        self.stats.errors.fetch_add(1, Ordering::Relaxed);
        self.errors.lock().unwrap().push(ErrorItem {
            path: path.to_path_buf(),
            message: message.into(),
        });
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

#[derive(Debug, Clone)]
pub struct Summary {
    pub mode: Mode,
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
    pub symlinks_skipped: u64,
    pub dirs_created: u64,
    pub errors: Vec<ErrorItem>,
    pub seconds: f64,
    pub workers: usize,
    pub disks: (disk::DiskKind, disk::DiskKind),
    pub verified: u64,
    pub cancelled: bool,
}

impl Summary {
    pub fn mb_per_s(&self) -> f64 {
        if self.seconds > 0.0 {
            self.bytes as f64 / 1e6 / self.seconds
        } else {
            0.0
        }
    }
    pub fn files_per_s(&self) -> f64 {
        if self.seconds > 0.0 {
            self.files as f64 / self.seconds
        } else {
            0.0
        }
    }
}

pub fn run(opts: Options, stop: Arc<AtomicBool>) -> Result<Summary> {
    let start = Instant::now();
    let src = std::path::absolute(&opts.src).context("bad source path")?;
    let mut dst = std::path::absolute(&opts.dst).context("bad destination path")?;
    let src_meta =
        fs::metadata(&src).with_context(|| format!("cannot open source {}", src.display()))?;

    // A single file: copy it to DEST (or into DEST if that is a folder).
    let single = src_meta.is_file();
    if single {
        if dst.is_dir() {
            if let Some(name) = src.file_name() {
                dst = dst.join(name);
            }
        }
    } else {
        if same_or_inside(&dst, &src) {
            bail!("destination is the source folder or inside it");
        }
    }

    let (auto, ks, kd) = disk::auto_workers(&src, &dst);
    let workers = opts.threads.unwrap_or(auto).clamp(1, 256);
    let mode = opts.mode;

    let mut dst_fresh = false;
    if mode == Mode::Copy {
        let root = if single {
            dst.parent().map(Path::to_path_buf)
        } else {
            Some(dst.clone())
        };
        if let Some(root) = root {
            dst_fresh = !single && !root.exists();
            fs::create_dir_all(&root)
                .with_context(|| format!("cannot create destination {}", root.display()))?;
        }
    } else if mode == Mode::Check && !dst.exists() {
        bail!("destination {} does not exist", dst.display());
    }

    let sh = Arc::new(Shared {
        opts: opts.clone(),
        src_root: src.clone(),
        dst_root: dst.clone(),
        dst_fresh,
        stats: opts.stats.clone().unwrap_or_default(),
        stop,
        errors: Mutex::new(Vec::new()),
        copied: Mutex::new(Vec::new()),
        out_lock: Mutex::new(()),
    });

    let (job_tx, job_rx) = bounded::<Job>(workers * 64);

    // Copy workers.
    let mut worker_handles = Vec::new();
    for _ in 0..workers {
        let rx = job_rx.clone();
        let sh = sh.clone();
        worker_handles.push(std::thread::spawn(move || copy::worker(&sh, rx)));
    }
    drop(job_rx);

    // Progress line.
    let done = Arc::new(AtomicBool::new(false));
    let progress = if opts.progress {
        let sh = sh.clone();
        let done = done.clone();
        Some(std::thread::spawn(move || {
            crate::report::progress_loop(&sh, &done, start)
        }))
    } else {
        None
    };

    // Scanner runs here; copying starts while it is still listing.
    if single {
        let job = Job {
            src: src.clone(),
            dst: dst.clone(),
            meta: src_meta,
            fresh: !dst.exists(),
        };
        let _ = job_tx.send(job);
        drop(job_tx);
    } else {
        walk::scan(&sh, job_tx);
    }

    for h in worker_handles {
        let _ = h.join();
    }

    // Optional verify pass, after every file is closed.
    let mut verified = 0;
    if opts.verify && mode == Mode::Copy && !sh.stopped() {
        verified = verify_all(&sh, workers);
    }

    done.store(true, Ordering::Relaxed);
    if let Some(p) = progress {
        let _ = p.join();
    }

    let s = &sh.stats;
    let errors = std::mem::take(&mut *sh.errors.lock().unwrap());
    Ok(Summary {
        mode,
        files: s.files.load(Ordering::Relaxed),
        bytes: s.bytes.load(Ordering::Relaxed),
        skipped: s.skipped.load(Ordering::Relaxed),
        symlinks_skipped: s.symlinks.load(Ordering::Relaxed),
        dirs_created: s.dirs.load(Ordering::Relaxed),
        errors,
        seconds: start.elapsed().as_secs_f64(),
        workers,
        disks: (ks, kd),
        verified,
        cancelled: sh.stopped(),
    })
}

fn verify_all(sh: &Arc<Shared>, workers: usize) -> u64 {
    let pairs = std::mem::take(&mut *sh.copied.lock().unwrap());
    let count = pairs.len() as u64;
    let (tx, rx) = bounded::<(PathBuf, PathBuf)>(1024);
    let n = workers.clamp(1, 16);
    let mut hs = Vec::new();
    for _ in 0..n {
        let rx = rx.clone();
        let sh = sh.clone();
        hs.push(std::thread::spawn(move || {
            let mut buf = vec![0u8; 1 << 20];
            for (a, b) in rx {
                if sh.stopped() {
                    break;
                }
                if let Err(m) = verify::same_content(&a, &b, &mut buf) {
                    sh.error(&b, format!("verify failed: {m}"));
                }
            }
        }));
    }
    drop(rx);
    for p in pairs {
        if tx.send(p).is_err() {
            break;
        }
    }
    drop(tx);
    for h in hs {
        let _ = h.join();
    }
    count
}

/// True if `inner` is `outer` or inside it (case-insensitive on Windows).
fn same_or_inside(inner: &Path, outer: &Path) -> bool {
    if cfg!(windows) {
        let i = inner.to_string_lossy().to_lowercase();
        let o = outer.to_string_lossy().to_lowercase();
        Path::new(&i).starts_with(Path::new(&o))
    } else {
        inner.starts_with(outer)
    }
}
