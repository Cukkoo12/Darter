//! Text.

use super::*;

pub(super) struct Text {
    pub(super) tr: bool,
}

impl Text {
    pub(super) fn t<'a>(&self, tr: &'a str, en: &'a str) -> &'a str {
        if self.tr {
            tr
        } else {
            en
        }
    }
    pub(super) fn int(&self, n: u64) -> String {
        let s = n.to_string();
        let sep = if self.tr { '.' } else { ',' };
        let mut out = String::new();
        for (i, c) in s.chars().enumerate() {
            if i > 0 && (s.len() - i) % 3 == 0 {
                out.push(sep);
            }
            out.push(c);
        }
        out
    }
    pub(super) fn num(&self, v: f64) -> String {
        let s = format!("{v:.1}");
        if self.tr {
            s.replace('.', ",")
        } else {
            s
        }
    }
    pub(super) fn size(&self, b: u64) -> String {
        let s = human_bytes(b);
        if self.tr {
            s.replace('.', ",")
        } else {
            s
        }
    }
    pub(super) fn pct(&self, p: u32) -> String {
        if self.tr {
            format!("%{p} tamamlandı")
        } else {
            format!("{p}% complete")
        }
    }
    pub(super) fn eta(&self, secs: f64) -> String {
        let s = secs.round().max(1.0) as u64;
        let (n, tr, en) = if s < 60 {
            (s, "saniye", if s == 1 { "second" } else { "seconds" })
        } else if s < 3600 {
            let m = (s + 30) / 60;
            (m, "dakika", if m == 1 { "minute" } else { "minutes" })
        } else {
            let h = (s + 1800) / 3600;
            (h, "saat", if h == 1 { "hour" } else { "hours" })
        };
        if self.tr {
            format!("Kalan süre: Yaklaşık {n} {tr}")
        } else {
            format!("Time remaining: About {n} {en}")
        }
    }
}
