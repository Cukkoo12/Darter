//! Progress line and final summary (text or JSON).

use crate::engine::{Mode, Shared, Summary};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub fn progress_loop(sh: &Shared, done: &AtomicBool, start: Instant) {
    let mut err = std::io::stderr();
    let mut width = 0;
    while !done.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(250));
        let s = &sh.stats;
        let files = s.files.load(Ordering::Relaxed);
        let bytes = s.bytes.load(Ordering::Relaxed) + s.live.load(Ordering::Relaxed);
        let secs = start.elapsed().as_secs_f64().max(0.001);
        let line = format!(
            "{} files  {}  {:.1} MB/s  {} skipped  {} errors",
            files,
            human_bytes(bytes),
            bytes as f64 / 1e6 / secs,
            s.skipped.load(Ordering::Relaxed),
            s.errors.load(Ordering::Relaxed),
        );
        width = width.max(line.len());
        let _ = write!(err, "\r{line:<width$}");
        let _ = err.flush();
    }
    if width > 0 {
        let _ = write!(err, "\r{:width$}\r", "");
        let _ = err.flush();
    }
}

pub fn human_bytes(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1000.0 && i < U.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

pub fn print_text(s: &Summary) {
    let verb = match s.mode {
        Mode::Copy => "Copied",
        Mode::DryRun => "Would copy",
        Mode::Check => "Checked OK",
    };
    println!(
        "{verb} {} files ({}) in {:.2} s | {:.1} MB/s | {:.0} files/s",
        s.files,
        human_bytes(s.bytes),
        s.seconds,
        s.mb_per_s(),
        s.files_per_s()
    );
    let mut extra = vec![format!("workers {}", s.workers)];
    if s.skipped > 0 {
        extra.push(format!("{} unchanged skipped", s.skipped));
    }
    if s.dirs_created > 0 {
        extra.push(format!("{} folders created", s.dirs_created));
    }
    if s.symlinks_skipped > 0 {
        extra.push(format!("{} links not followed", s.symlinks_skipped));
    }
    if s.large_darter + s.large_system > 0 {
        extra.push(format!(
            "large files: {} Darter engine, {} system engine",
            s.large_darter, s.large_system
        ));
    }
    if s.deleted > 0 {
        let verb = if s.mode == Mode::DryRun { "would be deleted" } else { "deleted" };
        extra.push(format!("{} {verb} from the destination", s.deleted));
    }
    if s.verified > 0 {
        extra.push(format!("{} files verified", s.verified));
    }
    println!("{}", extra.join(" | "));
    if s.cancelled {
        eprintln!("Cancelled with Ctrl+C. Half-copied large files were removed.");
    }
    if !s.errors.is_empty() {
        eprintln!("{} errors:", s.errors.len());
        for e in s.errors.iter().take(50) {
            eprintln!("  {}: {}", e.path.display(), e.message);
        }
        if s.errors.len() > 50 {
            eprintln!(
                "  ... and {} more (use --json for the full list)",
                s.errors.len() - 50
            );
        }
    }
}

pub fn to_json(s: &Summary) -> serde_json::Value {
    let mode = match s.mode {
        Mode::Copy => "copy",
        Mode::DryRun => "dry-run",
        Mode::Check => "check",
    };
    serde_json::json!({
        "mode": mode,
        "files": s.files,
        "bytes": s.bytes,
        "seconds": s.seconds,
        "mb_per_s": s.mb_per_s(),
        "files_per_s": s.files_per_s(),
        "skipped": s.skipped,
        "symlinks_skipped": s.symlinks_skipped,
        "dirs_created": s.dirs_created,
        "deleted": s.deleted,
        "workers": s.workers,
        "disks": [format!("{:?}", s.disks.0), format!("{:?}", s.disks.1)],
        "verified": s.verified,
        "cancelled": s.cancelled,
        "large_darter": s.large_darter,
        "large_system": s.large_system,
        "errors": s.errors.len(),
        "error_list": s.errors.iter().map(|e| serde_json::json!({
            "path": e.path.display().to_string(),
            "error": e.message,
        })).collect::<Vec<_>>(),
    })
}
