//! Pipeline: scanner -> job queue -> copy workers.

use crate::bigcopy::{Engine, Plan};
use crate::queue::Queue;
use crate::{awake, copy, disk, space, verify, walk};
use anyhow::{bail, Context, Result};
use crossbeam_channel::bounded;
use std::fs::{self, Metadata};
use std::io;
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
    /// Which engine copies files from `large_limit` up.
    pub large_engine: LargeEngine,
    /// Block size for Darter's large-file engine (None = picked from the disks).
    pub large_block: Option<u64>,
    /// Source reads for large files: None = cached on one disk, direct otherwise.
    pub large_cached_read: Option<bool>,
    /// Several large files at the same time: None = by disk (SSD yes, HDD no).
    pub large_parallel: Option<bool>,
    /// What to do with symbolic links and junctions.
    pub links: Links,
    /// After copying, delete what is in the destination but not in the source.
    pub mirror: bool,
    /// Copy permissions (DACL) and, where allowed, owner and group.
    pub acl: bool,
    /// Keep half-copied large files and go on from there next time.
    pub resume: bool,
    pub progress: bool,
    /// Print each file in dry-run mode.
    pub list: bool,
    /// Live counters to watch from outside (for example a progress window).
    /// When None, run() makes its own.
    pub stats: Option<Arc<Stats>>,
    /// Asked when a file with the same name is already in the destination.
    /// When None, the file is overwritten (command-line behaviour).
    pub on_conflict: Option<ConflictHook>,
    /// Asked when a file or folder cannot be copied (Retry / Skip / Cancel).
    /// When None, the error is listed in the summary and the copy goes on.
    pub on_error: Option<ErrorHook>,
}

/// Engine choice for large files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LargeEngine {
    /// Darter's engine where it can be used, else the system engine.
    Auto,
    /// Darter's engine (still falls back to the system engine on errors).
    Darter,
    /// Always the system engine (CopyFileExW, unbuffered).
    System,
}

impl LargeEngine {
    pub fn parse(s: &str) -> Option<LargeEngine> {
        match s.to_ascii_lowercase().as_str() {
            "auto" => Some(LargeEngine::Auto),
            "darter" => Some(LargeEngine::Darter),
            "system" | "windows" => Some(LargeEngine::System),
            _ => None,
        }
    }
}

/// Symbolic links and junctions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Links {
    /// Count them, copy nothing (default).
    Skip,
    /// Copy what they point to (loops are cut).
    Follow,
    /// Recreate the link itself in the destination.
    Copy,
}

impl Links {
    pub fn parse(s: &str) -> Option<Links> {
        match s.to_ascii_lowercase().as_str() {
            "skip" => Some(Links::Skip),
            "follow" => Some(Links::Follow),
            "copy" => Some(Links::Copy),
            _ => None,
        }
    }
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

/// What to do with a file or folder that cannot be copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnError {
    /// Try the same item again.
    Retry,
    /// Leave it out and go on (counted as skipped, not as an error).
    Skip,
    /// Stop the whole copy.
    Cancel,
}

/// Decides copy errors; may block (for example while a dialog is open).
pub trait ErrorAsk: Send + Sync {
    /// `can_retry` is false where trying again cannot help (Retry then means Skip).
    fn ask(&self, path: &Path, err: &io::Error, can_retry: bool) -> OnError;
}

#[derive(Clone)]
pub struct ErrorHook(pub Arc<dyn ErrorAsk>);

impl std::fmt::Debug for ErrorHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ErrorHook")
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
            large_engine: LargeEngine::Auto,
            large_block: None,
            large_cached_read: None,
            large_parallel: None,
            links: Links::Skip,
            mirror: false,
            acl: false,
            resume: false,
            progress: false,
            list: false,
            stats: None,
            on_conflict: None,
            on_error: None,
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
    /// Files and folders removed from the destination (mirror mode).
    pub deleted: AtomicU64,
    pub errors: AtomicU64,
    /// Large files copied by Darter's engine / by the system engine.
    pub large_darter: AtomicU64,
    pub large_system: AtomicU64,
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
    /// How large files are copied.
    pub large: Plan,
    /// Held while a large file is copied when `large.one_at_a_time`.
    pub large_gate: Mutex<()>,
    pub stats: Arc<Stats>,
    pub stop: Arc<AtomicBool>,
    /// This run ends because the destination is too small (others may go on).
    pub no_space: AtomicBool,
    /// Someone is being asked about the free space: no new files meanwhile.
    pub asking_space: AtomicBool,
    errors: Mutex<Vec<ErrorItem>>,
    pub copied: Mutex<Vec<(PathBuf, PathBuf)>>,
    /// Destination folders and the source folder info to give them at the end
    /// (copying files into a folder changes its time, so this runs last).
    pub dirs: Mutex<Vec<(PathBuf, PathBuf, Metadata)>>,
    /// The scanner could not list something in the source (mirror then deletes nothing).
    pub incomplete: AtomicBool,
    pub out_lock: Mutex<()>,
}

impl Shared {
    #[cfg(test)]
    pub fn for_test(large: Plan) -> Shared {
        Shared {
            opts: Options::new("a", "b"),
            src_root: PathBuf::new(),
            dst_root: PathBuf::new(),
            dst_fresh: true,
            large,
            large_gate: Mutex::new(()),
            stats: Arc::default(),
            stop: Arc::default(),
            no_space: AtomicBool::new(false),
            asking_space: AtomicBool::new(false),
            errors: Mutex::new(Vec::new()),
            copied: Mutex::new(Vec::new()),
            dirs: Mutex::new(Vec::new()),
            incomplete: AtomicBool::new(false),
            out_lock: Mutex::new(()),
        }
    }

    pub fn error(&self, path: &Path, message: impl Into<String>) {
        self.stats.errors.fetch_add(1, Ordering::Relaxed);
        self.errors.lock().unwrap().push(ErrorItem {
            path: path.to_path_buf(),
            message: message.into(),
        });
    }
    /// A file or folder could not be copied: asks the error hook if there is
    /// one, otherwise lists the error. Retry only comes back when `can_retry`.
    pub fn fail(&self, path: &Path, err: &io::Error, message: impl Into<String>, can_retry: bool) -> OnError {
        let Some(hook) = self.opts.on_error.as_ref() else {
            self.error(path, message);
            return OnError::Skip;
        };
        if self.stopped() {
            return OnError::Cancel;
        }
        match hook.0.ask(path, err, can_retry) {
            OnError::Retry if can_retry => OnError::Retry,
            OnError::Cancel => {
                self.stop.store(true, Ordering::Relaxed);
                OnError::Cancel
            }
            _ => {
                self.stats.skipped.fetch_add(1, Ordering::Relaxed);
                OnError::Skip
            }
        }
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || self.no_space.load(Ordering::Relaxed)
    }
    pub fn wait_while_asking(&self) {
        while self.asking_space.load(Ordering::Relaxed) && !self.stopped() {
            std::thread::sleep(Duration::from_millis(50));
        }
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
    /// Files and folders removed from the destination (mirror mode).
    pub deleted: u64,
    pub errors: Vec<ErrorItem>,
    pub seconds: f64,
    pub workers: usize,
    pub disks: (disk::DiskKind, disk::DiskKind),
    pub verified: u64,
    pub cancelled: bool,
    pub large_darter: u64,
    pub large_system: u64,
}

impl Summary {
    /// A run that copied nothing because its root was skipped or cancelled.
    fn nothing(mode: Mode, answer: OnError, start: Instant) -> Summary {
        Summary {
            mode,
            files: 0,
            bytes: 0,
            skipped: u64::from(answer == OnError::Skip),
            symlinks_skipped: 0,
            dirs_created: 0,
            deleted: 0,
            errors: Vec::new(),
            seconds: start.elapsed().as_secs_f64(),
            workers: 0,
            disks: (disk::DiskKind::Unknown, disk::DiskKind::Unknown),
            verified: 0,
            cancelled: answer == OnError::Cancel,
            large_darter: 0,
            large_system: 0,
        }
    }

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

/// The source or the destination root failed: asks the hook (None = no hook).
fn ask_root(opts: &Options, stop: &AtomicBool, path: &Path, err: &io::Error) -> Option<OnError> {
    let hook = opts.on_error.as_ref()?;
    let answer = hook.0.ask(path, err, true);
    if answer == OnError::Cancel {
        stop.store(true, Ordering::Relaxed);
    }
    Some(answer)
}

pub fn run(opts: Options, stop: Arc<AtomicBool>) -> Result<Summary> {
    let start = Instant::now();
    let _awake = awake::Awake::new();
    let src = std::path::absolute(&opts.src).context("bad source path")?;
    let mut dst = std::path::absolute(&opts.dst).context("bad destination path")?;
    let src_meta = loop {
        match fs::metadata(&src) {
            Ok(m) => break m,
            Err(e) => match ask_root(&opts, &stop, &src, &e) {
                Some(OnError::Retry) => continue,
                Some(answer) => return Ok(Summary::nothing(opts.mode, answer, start)),
                None => {
                    return Err(e).with_context(|| format!("cannot open source {}", src.display()))
                }
            },
        }
    };

    // A single file: copy it to DEST (or into DEST if that is a folder).
    let single = src_meta.is_file();
    if opts.mirror && (single || opts.mode == Mode::Check) {
        bail!("--mirror needs a source folder and cannot be used with --check");
    }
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
            while let Err(e) = fs::create_dir_all(&root) {
                match ask_root(&opts, &stop, &root, &e) {
                    Some(OnError::Retry) => continue,
                    Some(answer) => return Ok(Summary::nothing(mode, answer, start)),
                    None => {
                        return Err(e)
                            .with_context(|| format!("cannot create destination {}", root.display()))
                    }
                }
            }
        }
    } else if mode == Mode::Check && !dst.exists() {
        bail!("destination {} does not exist", dst.display());
    }

    let large = large_plan(&opts, &src, &dst, ks, kd);

    let sh = Arc::new(Shared {
        opts: opts.clone(),
        src_root: src.clone(),
        dst_root: dst.clone(),
        dst_fresh,
        large,
        large_gate: Mutex::new(()),
        stats: opts.stats.clone().unwrap_or_default(),
        stop,
        no_space: AtomicBool::new(false),
        asking_space: AtomicBool::new(false),
        errors: Mutex::new(Vec::new()),
        copied: Mutex::new(Vec::new()),
        dirs: Mutex::new(Vec::new()),
        incomplete: AtomicBool::new(false),
        out_lock: Mutex::new(()),
    });

    // Before anything is written: where the free space can be compared at all.
    // (A half copy to go on with already holds a part of the space.)
    let new = if single { !dst.exists() && !opts.resume } else { dst_fresh };
    let free = if mode == Mode::Copy && new { space::free_for(&sh) } else { None };
    if let (true, Some(free)) = (single, free) {
        space::check(&sh, src_meta.len(), free);
    }

    // On a hard disk the heads would jump between the folders.
    let hdd = ks == disk::DiskKind::Hdd || kd == disk::DiskKind::Hdd;
    let jobs = Arc::new(Queue::new(workers * 64, !hdd));

    // Copy workers.
    let mut worker_handles = Vec::new();
    for _ in 0..workers {
        let jobs = jobs.clone();
        let sh = sh.clone();
        worker_handles.push(std::thread::spawn(move || copy::worker(&sh, &jobs)));
    }

    // Counts next to the copy, which does not wait for it.
    let count_stop = Arc::new(AtomicBool::new(false));
    let counter = free.filter(|_| !single).map(|free| {
        let sh = sh.clone();
        let stop = count_stop.clone();
        std::thread::spawn(move || space::count_and_check(&sh, free, &stop))
    });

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
        jobs.send(0, job);
    } else {
        if mode == Mode::Copy {
            if let Ok(m) = fs::metadata(&src) {
                sh.dirs.lock().unwrap().push((dst.clone(), src.clone(), m));
            }
        }
        walk::scan(&sh, &jobs);
    }
    jobs.close();

    for h in worker_handles {
        let _ = h.join();
    }
    count_stop.store(true, Ordering::Relaxed);
    if let Some(c) = counter {
        let _ = c.join();
    }
    if opts.mirror && mode != Mode::Check && !single && !sh.stopped() {
        crate::mirror::run(&sh);
    }
    if mode == Mode::Copy && !sh.stopped() {
        apply_dir_times(&sh);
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
        deleted: s.deleted.load(Ordering::Relaxed),
        errors,
        seconds: start.elapsed().as_secs_f64(),
        workers,
        disks: (ks, kd),
        verified,
        cancelled: sh.stop.load(Ordering::Relaxed),
        large_darter: s.large_darter.load(Ordering::Relaxed),
        large_system: s.large_system.load(Ordering::Relaxed),
    })
}

/// Gives the destination folders the source folders' times, deepest first so
/// a child never changes its parent's time afterwards. Best effort: a folder
/// that cannot be opened (for example a drive root) is left as it is.
fn apply_dir_times(sh: &Shared) {
    let mut dirs = std::mem::take(&mut *sh.dirs.lock().unwrap());
    dirs.sort_by_key(|(p, _, _)| std::cmp::Reverse(p.components().count()));
    for (path, from, meta) in dirs {
        if sh.opts.acl {
            if let Err(e) = crate::acl::copy(&from, &path) {
                sh.error(&path, format!("cannot copy permissions: {e}"));
            }
        }
        let _ = crate::meta::apply_dir_times(&path, &meta);
    }
}

/// Picks the large-file engine and its block size for this run.
fn large_plan(opts: &Options, src: &Path, dst: &Path, ks: disk::DiskKind, kd: disk::DiskKind) -> Plan {
    let hdd = ks == disk::DiskKind::Hdd || kd == disk::DiskKind::Hdd;
    let mut plan = Plan::for_disks(hdd, disk::same_disk(src, dst));
    if let Some(b) = opts.large_block {
        plan = plan.with_block(b);
    }
    if let Some(p) = opts.large_parallel {
        plan = plan.with_parallel(p);
    }
    if let Some(c) = opts.large_cached_read {
        plan = plan.with_cached_read(c);
    }
    plan.engine = match opts.large_engine {
        LargeEngine::System => Engine::System,
        LargeEngine::Darter => Engine::Darter,
        LargeEngine::Auto => {
            let dst_vol = if dst.exists() { dst } else { dst.parent().unwrap_or(dst) };
            if disk::plain_local_volume(src) && disk::plain_local_volume(dst_vol) {
                Engine::Darter
            } else {
                Engine::System
            }
        }
    };
    plan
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
