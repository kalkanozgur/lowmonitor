//! Süreçler sekmesi: mantık + tarama `lowmon_deck::procs`'ta (LowDeck ADR-0009 telefonla ortak); burada metin biçimi.

pub use lowmon_deck::procs::*;

use crate::netuse::Data;

/// "12.3%"; < %0,05 → boş (liste sakin okunur; EMA kuyruğu "0.0%" göstermesin).
pub fn fmt_cpu(cpu: u16) -> String {
    if cpu < 5 {
        String::new()
    } else {
        format!("{:.1}%", cpu as f32 / 100.0)
    }
}

/// "1.20 MB/s"; < 1 KB/s → boş.
pub fn fmt_io(kbps: u32) -> String {
    if kbps == 0 {
        String::new()
    } else {
        lowmon_core::fmt::rate(u64::from(kbps) * 1024)
    }
}

/// GPU sütunu: `None` = süreç açılamadı ("—"); örnek henüz yoksa boş.
pub fn fmt_gpu(gpu: Option<u32>, sampled: bool) -> String {
    match gpu {
        _ if !sampled => String::new(),
        None => "—".into(),
        Some(v) => fmt_cpu(v.min(10_000) as u16),
    }
}

/// Toplu sonlandırılabilir mi: `svchost.exe` ayrı ayrı sistem servisleridir, hepsini kapatmak Windows'u bozar.
pub fn group_endable(name: &str) -> bool {
    !name.eq_ignore_ascii_case("svchost.exe")
}

/// `--kill` argümanları: `<pid> <ctime>` çiftleri; biri bozuksa `None` (hiçbiri uygulanmaz).
pub fn parse_targets(a: &[String]) -> Option<Vec<(u32, i64)>> {
    let (pairs, rest) = a.as_chunks::<2>();
    if pairs.is_empty() || !rest.is_empty() {
        return None;
    }
    pairs
        .iter()
        .map(|[p, c]| Some((p.parse().ok()?, c.parse().ok()?)))
        .collect()
}

/// Ada göre grup (ADR-0054): `rows` sıralı; tek üyeli grup tek satır gösterilir.
pub struct Group<'a> {
    pub name: &'a str,
    pub rows: Vec<&'a Row>,
    pub cpu: u32,
    pub ws_mb: u32,
    pub io_kbps: u32,
    /// Açılabilen üyelerin toplamı; hiçbiri açılamadıysa `None`.
    pub gpu: Option<u32>,
    /// Uygulamanın (exe adı) son 24 saatte indirdiği, gönderdiği bayt (ADR-0094).
    pub net: (u64, u64),
    /// Üyelerin saniyede alıp gönderdiği bayt (ADR-0095).
    pub rate: u64,
    /// Üyelerin başlangıçlarından beri yazdığı bayt.
    pub written: u64,
}

/// Süzgeçten geçenleri ada göre gruplar, gruplar ve üyeleri `key` (0 ad, 1 PID, 2 CPU, 3 bellek, 4 G/Ç,
/// 5 GPU, 6 ağ 24 sa, 7 ağ hızı, 8 yazılan) ile sıralanır.
pub fn group<'a>(
    rows: &'a [Row],
    filter: &str,
    key: i32,
    desc: bool,
    net: &Data,
) -> Vec<Group<'a>> {
    let rate = |pid: u32| net.rates.get(&pid).map_or(0, |r| r.0 + r.1);
    let mut map: std::collections::HashMap<&str, Group> = std::collections::HashMap::new();
    for r in rows.iter().filter(|r| matches(r, filter)) {
        let g = map.entry(&r.name).or_insert_with(|| Group {
            name: &r.name,
            rows: Vec::new(),
            cpu: 0,
            ws_mb: 0,
            io_kbps: 0,
            gpu: None,
            net: net.day_of(&r.name),
            rate: 0,
            written: 0,
        });
        g.rate += rate(r.pid);
        g.written = g.written.saturating_add(r.written);
        g.io_kbps = g.io_kbps.saturating_add(r.io_kbps);
        if let Some(v) = r.gpu {
            g.gpu = Some(g.gpu.unwrap_or(0) + u32::from(v));
        }
        g.cpu += r.cpu as u32;
        g.ws_mb += r.ws_mb;
        g.rows.push(r);
    }
    let ord = |o: std::cmp::Ordering| if desc { o.reverse() } else { o };
    let mut out: Vec<Group> = map.into_values().collect();
    for g in &mut out {
        g.rows.sort_by(|a, b| {
            ord(match key {
                0 | 1 => a.pid.cmp(&b.pid),
                3 => a.ws_mb.cmp(&b.ws_mb),
                4 => a.io_kbps.cmp(&b.io_kbps),
                5 => a.gpu.cmp(&b.gpu),
                7 => rate(a.pid).cmp(&rate(b.pid)),
                8 => a.written.cmp(&b.written),
                _ => a.cpu.cmp(&b.cpu),
            })
        });
    }
    out.sort_by(|a, b| {
        ord(match key {
            0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            1 => a.rows[0].pid.cmp(&b.rows[0].pid),
            3 => a.ws_mb.cmp(&b.ws_mb),
            4 => a.io_kbps.cmp(&b.io_kbps),
            5 => a.gpu.cmp(&b.gpu),
            6 => (a.net.0 + a.net.1).cmp(&(b.net.0 + b.net.1)),
            7 => a.rate.cmp(&b.rate),
            8 => a.written.cmp(&b.written),
            _ => a.cpu.cmp(&b.cpu),
        })
        .then_with(|| a.name.cmp(b.name))
    });
    out
}

pub mod exit {
    pub use lowmon_deck::procs::exit::*;

    /// Birden çok sonuç → tek kod: ilk gerçek hata; yoksa `OK` (tek süreçte kendi kodu).
    pub fn combine(codes: &[i32]) -> i32 {
        match codes {
            [c] => *c,
            _ => codes
                .iter()
                .copied()
                .find(|c| *c != OK && *c != GONE)
                .unwrap_or(OK),
        }
    }

    pub fn text(code: i32, name: &str) -> String {
        use lowmon_ai::text::tr;
        match code {
            OK => format!("{name} {}", tr("sonlandırıldı", "ended")),
            GONE => format!(
                "{name}: {}",
                tr(
                    "süreç artık yok (ya da PID başka sürece geçti)",
                    "process is gone (or the PID now belongs to another process)"
                )
            ),
            PROTECTED => format!(
                "{name}: {}",
                tr(
                    "korumalı süreç, sonlandırılamaz",
                    "protected process, cannot be ended"
                )
            ),
            DENIED => format!("{name}: {}", tr("erişim reddedildi", "access denied")),
            CANCELLED => format!(
                "{name}: {}",
                tr(
                    "yönetici onayı verilmedi",
                    "administrator approval was not given"
                )
            ),
            c => format!(
                "{name}: {} ({} {c})",
                tr("sonlandırılamadı", "could not be ended"),
                tr("kod", "code")
            ),
        }
    }
}

/// "80 % · −14.2 W": eksi boşalıyor, artı doluyor; güç 0 ise yalnız yüzde.
pub fn fmt_battery(pct: u32, mw: i32) -> String {
    let w = mw as f32 / 1000.0;
    match mw {
        // 0,05 W altı "0.0 W" görünürdü
        -49..=49 => format!("{pct} %"),
        m if m < 0 => format!("{pct} % · −{:.1} W", -w),
        _ => format!("{pct} % · +{w:.1} W"),
    }
}

/// Pil hücresi (etiket, değer). Dolu pilde akım yoktur, pilin gücü hep 0 W olurdu: işlemcininki yazılır.
pub fn battery_cell(pct: u32, mw: i32, cpu_w: Option<f32>) -> (String, String) {
    let label = lowmon_ai::text::tr("Pil", "Battery");
    match cpu_w {
        Some(w) if pct >= 100 && mw.abs() < 50 => {
            (format!("{label} {pct} %"), format!("CPU {w:.0} W"))
        }
        _ => (label.into(), fmt_battery(pct, mw)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_battery_shows_cpu_power() {
        let (label, value) = battery_cell(100, 0, Some(18.4));
        assert!(label.ends_with(" 100 %"), "{label}");
        assert_eq!(value, "CPU 18 W");
        // Sayaç yok, dolu değil ya da prizden yeni çekildi: pilin kendi değeri
        assert_eq!(battery_cell(100, 0, None).1, "100 %");
        assert_eq!(battery_cell(80, 0, Some(18.4)).1, "80 %");
        assert_eq!(battery_cell(100, -14_240, Some(18.4)).1, "100 % · −14.2 W");
    }

    #[test]
    fn battery_text() {
        assert_eq!(fmt_battery(80, -14_240), "80 % · −14.2 W");
        assert_eq!(fmt_battery(80, 30_000), "80 % · +30.0 W");
        assert_eq!(fmt_battery(100, 0), "100 %");
        assert_eq!(fmt_battery(100, -30), "100 %");
    }

    #[test]
    fn texts() {
        // Dil başka testte (main.rs) paralel değişebilir: metne değil biçime bak
        assert!(exit::text(exit::GONE, "a").starts_with("a: "));
        assert_ne!(exit::text(exit::GONE, "a"), exit::text(exit::DENIED, "a"));
        assert_eq!(fmt_cpu(0), "");
        assert_eq!(fmt_cpu(4), "");
        assert_eq!(fmt_cpu(5), "0.1%");
        assert_eq!(fmt_cpu(1234), "12.3%");
    }

    #[test]
    fn end_many() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse_targets(&a(&["1", "2", "3", "4"])),
            Some(vec![(1, 2), (3, 4)])
        );
        assert_eq!(parse_targets(&a(&["1", "2", "3"])), None);
        assert_eq!(parse_targets(&a(&["1", "2", "x", "4"])), None);
        assert_eq!(parse_targets(&[]), None);
        assert_eq!(exit::combine(&[exit::GONE]), exit::GONE);
        assert_eq!(exit::combine(&[exit::OK, exit::GONE]), exit::OK);
        assert_eq!(
            exit::combine(&[exit::OK, exit::PROTECTED, exit::DENIED]),
            exit::PROTECTED
        );
        assert!(!group_endable("SvcHost.exe") && group_endable("chrome.exe"));
    }

    #[test]
    fn grouping() {
        let r = |pid, name: &str, cpu, ws_mb| Row {
            pid,
            ctime: 0,
            name: name.into(),
            cpu,
            ws_mb,
            io_kbps: cpu as u32,
            io_total: 0,
            written: 0,
            gpu: (pid != 5).then_some(cpu),
        };
        let rows = [
            r(10, "chrome.exe", 100, 50),
            r(11, "chrome.exe", 300, 20),
            r(5, "a.exe", 350, 900),
        ];
        let g = group(&rows, "", 2, true, &Data::default());
        assert_eq!(
            g.iter()
                .map(|g| (g.name, g.cpu, g.rows.len()))
                .collect::<Vec<_>>(),
            [("chrome.exe", 400, 2), ("a.exe", 350, 1)]
        );
        assert_eq!(g[0].rows[0].pid, 11); // üyeler de CPU'ya göre
        let g = group(&rows, "", 3, true, &Data::default());
        assert_eq!(g[0].name, "a.exe");
        let g = group(&rows, "", 0, false, &Data::default());
        assert_eq!(g[0].name, "a.exe");
        assert_eq!(
            group(&rows, "11", 2, true, &Data::default())[0].rows.len(),
            1
        ); // PID süzgeci
        // G/Ç ve GPU toplanır; açılamayan süreç GPU'da en sona düşer
        let g = group(&rows, "", 4, true, &Data::default());
        assert_eq!((g[0].name, g[0].io_kbps), ("chrome.exe", 400));
        let g = group(&rows, "", 5, true, &Data::default());
        assert_eq!((g[0].gpu, g[1].gpu), (Some(400), None));
        assert_eq!(fmt_gpu(None, true), "—");
        assert_eq!(fmt_gpu(Some(1234), false), "");
        assert_eq!(
            (fmt_io(0), fmt_gpu(Some(1234), true)),
            ("".into(), "12.3%".into())
        );
    }
}
