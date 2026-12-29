use clap::Parser;
use darter::{paths::parse_size, report, shell, shutdown, LargeEngine, Links, Mode, Options};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Fast parallel file copy. Copies SOURCE folder contents into DEST.
#[derive(Parser)]
#[command(name = "darter", version)]
struct Cli {
    /// Source folder (or a single file)
    #[arg(required_unless_present_any = ["paste", "install_menu", "uninstall_menu"])]
    source: Option<PathBuf>,
    /// Destination folder
    #[arg(required_unless_present_any = ["paste", "install_menu", "uninstall_menu"])]
    dest: Option<PathBuf>,
    /// Paste the files copied in Explorer (Ctrl+C) into this folder
    #[arg(long, value_name = "FOLDER", conflicts_with_all = ["source", "check"])]
    paste: Option<PathBuf>,
    /// Add "Paste with Darter" to the Explorer right-click menu (current user)
    #[arg(long, conflicts_with_all = ["source", "dest", "paste", "uninstall_menu"])]
    install_menu: bool,
    /// Menu language for --install-menu: tr or en (default: the Windows language)
    #[arg(long, value_name = "LANG", requires = "install_menu", value_parser = parse_lang)]
    menu_lang: Option<shell::MenuLang>,
    /// Remove the right-click menu entries
    #[arg(long, exclusive = true)]
    uninstall_menu: bool,
    /// Number of copy workers (default: picked from disk type)
    #[arg(short = 'j', long = "threads")]
    threads: Option<usize>,
    /// Skip files whose size and modified time already match
    #[arg(short, long)]
    update: bool,
    /// After copying, compare every copied file with xxh3
    #[arg(long)]
    verify: bool,
    /// Show what would be copied, write nothing
    #[arg(short = 'n', long)]
    dry_run: bool,
    /// Only compare SOURCE and DEST with xxh3, write nothing
    #[arg(long, conflicts_with_all = ["dry_run", "verify", "update"])]
    check: bool,
    /// After copying, delete files and folders in DEST that are not in SOURCE (with --dry-run: only list them)
    #[arg(long, conflicts_with = "check")]
    mirror: bool,
    /// Also copy permissions (ACL) and, when allowed, owner and group (Windows)
    #[arg(long)]
    acl: bool,
    /// Keep a half-copied large file when a copy stops, and go on from there next time
    #[arg(long)]
    resume: bool,
    /// Turn the PC off when everything was copied without errors (60 seconds to cancel with Ctrl+C)
    #[arg(long, conflicts_with_all = ["dry_run", "check", "install_menu"])]
    shutdown: bool,
    /// Print the summary as JSON (for scripts)
    #[arg(long)]
    json: bool,
    /// No progress line
    #[arg(short, long)]
    quiet: bool,
    /// Extra tries per failed file
    #[arg(long, default_value_t = 2)]
    retries: u32,
    /// Symbolic links and junctions: skip (default), follow (copy what they point to) or copy (make the link)
    #[arg(long, value_name = "MODE", default_value = "skip", value_parser = parse_links)]
    links: Links,
    /// Seconds to wait between tries
    #[arg(long, default_value_t = 1.0)]
    wait: f64,
    /// Files up to this size use the one-read-one-write path
    /// (0 = off; on Windows the system copy engine was much faster here)
    #[cfg_attr(windows, arg(long, default_value = "0", value_parser = parse_size))]
    #[cfg_attr(not(windows), arg(long, default_value = "1M", value_parser = parse_size))]
    small_limit: u64,
    /// Files from this size use the unbuffered path
    #[arg(long, default_value = "256M", value_parser = parse_size)]
    large_limit: u64,
    /// Engine for large files: auto (Darter's where it can), darter, or system (Windows CopyFileEx)
    #[arg(long, default_value = "auto", value_name = "ENGINE", value_parser = parse_engine)]
    large_engine: LargeEngine,
    /// Block size for Darter's large-file engine, like 8M (default: picked from the disks)
    #[arg(long, value_name = "SIZE", value_parser = parse_size)]
    large_block: Option<u64>,
    /// How large files are read: auto (through the cache when both sides share a disk), cached or direct
    #[arg(long, value_name = "MODE", default_value = "auto", value_parser = parse_read)]
    large_read: ReadMode,
    /// Several large files at the same time: auto (yes on SSDs, no on HDDs), on or off
    #[arg(long, value_name = "MODE", default_value = "auto", num_args = 0..=1,
          default_missing_value = "on", value_parser = parse_toggle)]
    large_parallel: Toggle,
}

#[derive(Clone, Copy, Debug)]
struct ReadMode(Option<bool>);

fn parse_read(s: &str) -> Result<ReadMode, String> {
    match s.to_ascii_lowercase().as_str() {
        "auto" => Ok(ReadMode(None)),
        "cached" => Ok(ReadMode(Some(true))),
        "direct" => Ok(ReadMode(Some(false))),
        _ => Err(format!("unknown read mode '{s}' (use auto, cached or direct)")),
    }
}

#[derive(Clone, Copy, Debug)]
struct Toggle(Option<bool>);

fn parse_toggle(s: &str) -> Result<Toggle, String> {
    match s.to_ascii_lowercase().as_str() {
        "auto" => Ok(Toggle(None)),
        "on" | "yes" => Ok(Toggle(Some(true))),
        "off" | "no" => Ok(Toggle(Some(false))),
        _ => Err(format!("unknown value '{s}' (use auto, on or off)")),
    }
}

fn parse_engine(s: &str) -> Result<LargeEngine, String> {
    LargeEngine::parse(s).ok_or_else(|| format!("unknown engine '{s}' (use auto, darter or system)"))
}

fn parse_links(s: &str) -> Result<Links, String> {
    Links::parse(s).ok_or_else(|| format!("unknown links mode '{s}' (use skip, follow or copy)"))
}

fn parse_lang(s: &str) -> Result<shell::MenuLang, String> {
    shell::MenuLang::parse(s).ok_or_else(|| format!("unknown language '{s}' (use tr or en)"))
}

fn main() {
    let cli = Cli::parse();
    let stop = Arc::new(AtomicBool::new(false));
    {
        let stop = stop.clone();
        let _ = ctrlc::set_handler(move || {
            if stop.swap(true, Ordering::SeqCst) {
                std::process::exit(130);
            }
            eprintln!("\nStopping... (press Ctrl+C again to quit now)");
        });
    }

    if cli.install_menu {
        let lang = cli.menu_lang.unwrap_or_else(shell::MenuLang::from_system);
        match shell::install_menu(lang) {
            Ok(exe) => {
                println!("Added \"{}\" to the right-click menu.", shell::menu_labels(lang)[0]);
                println!("It runs {}; if you move this file, run --install-menu again.", exe.display());
                println!("On Windows 11 it is under \"Show more options\".");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("darter: {e}");
                std::process::exit(2);
            }
        }
    }
    if cli.uninstall_menu {
        match shell::uninstall_menu() {
            Ok(()) => {
                println!("Removed the right-click menu entries.");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("darter: {e}");
                std::process::exit(2);
            }
        }
    }

    if let Some(dest) = cli.paste.clone() {
        let dest = shell::fix_explorer_dir(&dest);
        let code = paste(&cli, &dest, &stop);
        if cli.shutdown && shutdown_after(code, &stop) {
            std::process::exit(code);
        }
        if std::io::stdin().is_terminal() {
            eprintln!("\nPress Enter to close.");
            let mut line = String::new();
            let _ = std::io::stdin().read_line(&mut line);
        }
        std::process::exit(code);
    }

    let opts = make_opts(&cli, cli.source.clone().unwrap(), cli.dest.clone().unwrap());
    let code = run_one(&cli, opts, &stop);
    if cli.shutdown {
        shutdown_after(code, &stop);
    }
    std::process::exit(code);
}

/// Counts down and turns the PC off. true = Windows was asked to shut down.
fn shutdown_after(code: i32, stop: &AtomicBool) -> bool {
    if code != 0 {
        eprintln!("\nNot shutting down: not everything was copied.");
        return false;
    }
    let mut count = shutdown::Countdown::new();
    let mut waiting = false;
    let mut told = false;
    loop {
        if stop.load(Ordering::SeqCst) {
            eprintln!("\nShutdown cancelled.");
            return false;
        }
        match count.step() {
            shutdown::Step::Waiting => {
                if !waiting {
                    eprintln!("\nWaiting for another Darter copy before shutting down (Ctrl+C to cancel)...");
                }
                (waiting, told) = (true, false);
            }
            shutdown::Step::Left(n) => {
                // One line when it starts, then a counter on a real console.
                if std::io::stderr().is_terminal() {
                    eprint!("\rShutting down in {n} s (Ctrl+C to cancel)  ");
                } else if !told {
                    eprintln!("Shutting down in {n} s (Ctrl+C to cancel)");
                }
                (waiting, told) = (false, true);
            }
            shutdown::Step::Now => {
                eprintln!("\nShutting down.");
                return match shutdown::now() {
                    Ok(()) => true,
                    Err(e) => {
                        eprintln!("darter: could not shut down: {e}");
                        false
                    }
                };
            }
        }
        // In small steps, so that Ctrl+C works at once.
        for _ in 0..10 {
            if !stop.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn make_opts(cli: &Cli, src: PathBuf, dst: PathBuf) -> Options {
    let mut opts = Options::new(src, dst);
    opts.mode = if cli.check {
        Mode::Check
    } else if cli.dry_run {
        Mode::DryRun
    } else {
        Mode::Copy
    };
    opts.threads = cli.threads;
    opts.update = cli.update;
    opts.verify = cli.verify;
    opts.links = cli.links;
    opts.mirror = cli.mirror;
    opts.acl = cli.acl;
    opts.resume = cli.resume;
    opts.retries = cli.retries;
    opts.wait = Duration::from_secs_f64(cli.wait.max(0.0));
    opts.small_limit = cli.small_limit;
    opts.large_limit = cli.large_limit.max(cli.small_limit + 1);
    opts.large_engine = cli.large_engine;
    opts.large_block = cli.large_block;
    opts.large_cached_read = cli.large_read.0;
    opts.large_parallel = cli.large_parallel.0;
    opts.progress = !cli.quiet && std::io::stderr().is_terminal();
    opts.list = !cli.json;
    opts
}

/// One copy job; returns the exit code (0 ok, 1 errors, 2 fatal, 130 cancelled).
fn run_one(cli: &Cli, opts: Options, stop: &Arc<AtomicBool>) -> i32 {
    match darter::run(opts, stop.clone()) {
        Ok(summary) => {
            if cli.json {
                println!("{}", report::to_json(&summary));
            } else {
                report::print_text(&summary);
            }
            if summary.cancelled {
                130
            } else if !summary.errors.is_empty() {
                1
            } else {
                0
            }
        }
        Err(e) => {
            if cli.json {
                println!("{}", serde_json::json!({ "fatal": format!("{e:#}") }));
            } else {
                eprintln!("darter: {e:#}");
            }
            2
        }
    }
}

/// Copy every file and folder on the clipboard into `dest`.
fn paste(cli: &Cli, dest: &Path, stop: &Arc<AtomicBool>) -> i32 {
    let items = match shell::clipboard_paths() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("darter: {e}");
            return 2;
        }
    };
    let plan = shell::paste_plan(&items, dest);
    let mut worst = 0;
    for e in &plan.skipped {
        eprintln!("darter: {} {}", e.message, e.path.display());
        worst = 1;
    }
    for (src, dst) in plan.jobs {
        if stop.load(Ordering::Relaxed) {
            return 130;
        }
        if !cli.json {
            println!("\n{}  ->  {}", src.display(), dest.display());
        }
        let code = run_one(cli, make_opts(cli, src, dst), stop);
        if code == 130 {
            return 130;
        }
        worst = worst.max(code);
    }
    worst
}
