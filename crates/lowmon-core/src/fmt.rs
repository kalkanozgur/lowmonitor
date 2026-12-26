//! Taskbar ve UI'ın ortak metin biçimleri.

/// "0.67 KB/s", "22.6 KB/s", "118 KB/s", "1.24 MB/s": 3 anlamlı basamak, en küçük birim KB.
pub fn rate(bytes_per_s: u64) -> String {
    let mut v = bytes_per_s as f64 / 1024.0;
    let mut unit = "KB/s";
    for u in ["MB/s", "GB/s"] {
        if v < 999.5 {
            break;
        }
        v /= 1024.0;
        unit = u;
    }
    let prec = if v < 9.995 {
        2
    } else if v < 99.95 {
        1
    } else {
        0
    };
    format!("{v:.prec$} {unit}")
}

/// "1.24 MB": `rate` ile aynı basamaklar.
pub fn size(bytes: u64) -> String {
    let mut s = rate(bytes);
    s.truncate(s.len() - 2);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates() {
        assert_eq!(rate(0), "0.00 KB/s");
        assert_eq!(rate(686), "0.67 KB/s");
        assert_eq!(rate(23_142), "22.6 KB/s");
        assert_eq!(rate(120_832), "118 KB/s");
        assert_eq!(rate(1_023_000), "999 KB/s");
        assert_eq!(rate(1_024_000), "0.98 MB/s");
        assert_eq!(rate(1_300_234), "1.24 MB/s");
        assert_eq!(rate(3 * 1024 * 1024 * 1024), "3.00 GB/s");
        assert_eq!(size(1_300_234), "1.24 MB");
    }
}
