//! xxh3 hashing for --verify and --check.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use xxhash_rust::xxh3::Xxh3;

pub fn hash_file(path: &Path, buf: &mut [u8]) -> io::Result<(u64, u64)> {
    let mut f = File::open(path)?;
    let mut h = Xxh3::new();
    let mut total = 0u64;
    loop {
        let n = f.read(buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        total += n as u64;
    }
    Ok((h.digest(), total))
}

/// Ok(()) if both files have the same content.
pub fn same_content(a: &Path, b: &Path, buf: &mut [u8]) -> Result<(), String> {
    let (ha, la) = hash_file(a, buf).map_err(|e| format!("cannot read source: {e}"))?;
    let (hb, lb) = hash_file(b, buf).map_err(|e| format!("cannot read destination: {e}"))?;
    if la != lb {
        return Err(format!("size differs ({la} vs {lb} bytes)"));
    }
    if ha != hb {
        return Err("content differs (xxh3 mismatch)".into());
    }
    Ok(())
}
