//! `--resume`: a large file that Darter's engine could not finish keeps its
//! temp file and a small note next to it (".name.darter-part") saying how far
//! the target is complete and which source it belongs to. The next run goes on
//! from there, if the source is still the same size and modified time.

use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// A resumed copy starts this far before the saved point, so blocks that were
/// still in a disk cache when the run ended are written again.
pub const STEP_BACK: u64 = 8 << 20;

pub fn part_path(tmp: &Path) -> PathBuf {
    let name = tmp.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let base = name.strip_suffix(".darter-tmp").unwrap_or(&name).to_string();
    tmp.with_file_name(format!("{base}.darter-part"))
}

fn mtime_nanos(m: &Metadata) -> u128 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn note(len: u64, meta: &Metadata, done: u64) -> String {
    format!("darter-part 1\nlen={len}\nmtime={}\ndone={done}\n", mtime_nanos(meta))
}

/// Remembers that `tmp` is complete up to `done` bytes.
pub fn save(tmp: &Path, meta: &Metadata, done: u64) {
    let _ = fs::write(part_path(tmp), note(meta.len(), meta, done));
}

/// Where to go on from, if `tmp` and its note belong to this very source.
/// None = start over.
pub fn start(tmp: &Path, meta: &Metadata) -> Option<u64> {
    let text = fs::read_to_string(part_path(tmp)).ok()?;
    let mut lines = text.lines();
    if lines.next()? != "darter-part 1" {
        return None;
    }
    let get = |l: Option<&str>, key: &str| -> Option<String> {
        l?.strip_prefix(key)?.strip_prefix('=').map(str::to_string)
    };
    let len: u64 = get(lines.next(), "len")?.parse().ok()?;
    let mtime: u128 = get(lines.next(), "mtime")?.parse().ok()?;
    let done: u64 = get(lines.next(), "done")?.parse().ok()?;
    if len != meta.len() || mtime != mtime_nanos(meta) || done > len {
        return None;
    }
    let align = crate::bigcopy::ALIGN as u64;
    let from = done.saturating_sub(STEP_BACK) / align * align;
    if from == 0 || from >= len {
        return None;
    }
    // The temp file must really hold that much.
    if fs::metadata(tmp).ok()?.len() < from {
        return None;
    }
    Some(from)
}

/// Removes the note (and nothing else).
pub fn clear(tmp: &Path) {
    let _ = fs::remove_file(part_path(tmp));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_names() {
        assert_eq!(
            part_path(Path::new("/a/.big.iso.darter-tmp")),
            PathBuf::from("/a/.big.iso.darter-part")
        );
    }

    #[test]
    fn notes_round_trip_and_reject_other_sources() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("s");
        let tmp = dir.path().join(".s.darter-tmp");
        fs::write(&src, vec![1u8; 64 << 20]).unwrap();
        fs::write(&tmp, vec![1u8; 40 << 20]).unwrap();
        let meta = fs::metadata(&src).unwrap();
        assert_eq!(start(&tmp, &meta), None);
        save(&tmp, &meta, 32 << 20);
        assert_eq!(start(&tmp, &meta), Some(24 << 20));
        // A source that changed size is not resumed.
        fs::write(&src, vec![1u8; 65 << 20]).unwrap();
        assert_eq!(start(&tmp, &fs::metadata(&src).unwrap()), None);
        // A temp file shorter than the note claims is not resumed.
        save(&tmp, &fs::metadata(&src).unwrap(), 60 << 20);
        assert_eq!(start(&tmp, &fs::metadata(&src).unwrap()), None);
        clear(&tmp);
        assert!(!part_path(&tmp).exists());
    }
}
