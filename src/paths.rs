use std::path::Path;

/// Parse sizes like "4096", "64K", "1M", "2G" (binary units).
pub fn parse_size(s: &str) -> Result<u64, String> {
    let s = s.trim();
    let (num, mult) = match s.chars().last().map(|c| c.to_ascii_uppercase()) {
        Some('K') => (&s[..s.len() - 1], 1u64 << 10),
        Some('M') => (&s[..s.len() - 1], 1u64 << 20),
        Some('G') => (&s[..s.len() - 1], 1u64 << 30),
        Some('B') => (&s[..s.len() - 1], 1),
        _ => (s, 1),
    };
    let n: u64 = num.trim().parse().map_err(|_| format!("bad size: {s}"))?;
    n.checked_mul(mult)
        .ok_or_else(|| format!("size too big: {s}"))
}

/// Windows: turn an absolute path into a NUL-ended wide string with the
/// \\?\ prefix, so paths longer than 260 chars work.
#[cfg(windows)]
pub fn wide_verbatim(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    let s: Vec<u16> = path.as_os_str().encode_wide().collect();
    let text = String::from_utf16_lossy(&s);
    let mut out: Vec<u16> = Vec::with_capacity(s.len() + 8);
    if text.starts_with(r"\\?\") || text.starts_with(r"\\.\") {
        out.extend_from_slice(&s);
    } else if let Some(rest) = text.strip_prefix(r"\\") {
        out.extend(r"\\?\UNC\".encode_utf16());
        out.extend(rest.encode_utf16());
    } else {
        out.extend(r"\\?\".encode_utf16());
        out.extend_from_slice(&s);
    }
    out.push(0);
    out
}

/// Windows: the same as `wide_verbatim`, as a path (for std::fs calls on long paths).
#[cfg(windows)]
pub fn verbatim(path: &Path) -> std::path::PathBuf {
    use std::os::windows::ffi::OsStringExt;
    let mut w = wide_verbatim(path);
    w.pop();
    std::path::PathBuf::from(std::ffi::OsString::from_wide(&w))
}

/// Short name for messages: path relative to root when possible.
pub fn rel<'a>(path: &'a Path, root: &Path) -> &'a Path {
    path.strip_prefix(root).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(parse_size("4096").unwrap(), 4096);
        assert_eq!(parse_size("64K").unwrap(), 65536);
        assert_eq!(parse_size("1m").unwrap(), 1 << 20);
        assert_eq!(parse_size("2G").unwrap(), 2 << 30);
        assert!(parse_size("abc").is_err());
    }
}
