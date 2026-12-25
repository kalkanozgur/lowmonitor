//! Codex kullanımı (ADR-0047): ağ ve belirteç olmadan, Codex'in yerel oturum dosyasından.
//! `%USERPROFILE%\.codex\sessions\YYYY\MM\DD\rollout-*.jsonl` içindeki son
//! `event_msg` / `token_count` satırının `rate_limits.primary|secondary` nesneleri okunur
//! (`used_percent`, `window_minutes`, `resets_at` Unix s).
//! İki pencere varsa `primary` → `S` (`five_hour`), `secondary` → `W` (`seven_day`): ücretsiz planda ikisi de
//! günlük olabiliyor (1439 / 1440 dk, 2026-12-25). Tek pencere süresine göre: ≤ 12 sa → `S`, uzunu → `W`.
//! Süresi dolmuş pencere (`resets_at` geçmiş) atlanır.
//! shortcut: belgesiz dosya biçimi; alan adı değişirse "veri yok" (gri) olur, hata vermez.
use crate::{
    State,
    api::{Snapshot, Window},
};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

/// Dosya sonundan okunan en çok bayt (son `token_count` satırı sonda)
const TAIL: u64 = 256 * 1024;
/// Bakılan en yeni dosya sayısı (yeni gün klasörü boşsa / `rate_limits: null` ise geriye gider)
const MAX_FILES: usize = 20; // art arda `codex exec` kayıtları (penceresiz) gerçek anlık görüntüyü gömmesin
/// Tek pencereli planda `S` üst sınırı (dk)
const SHORT_MAX_MIN: i64 = 12 * 60;
/// Son kayıt bundan eskiyse (sn) Codex "etkin değil" sayılır → gri
const ACTIVE_SEC: i64 = 600;

/// `CODEX_HOME` ya da `%USERPROFILE%\.codex`.
pub fn home_dir() -> PathBuf {
    std::env::var_os("CODEX_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".codex")
        })
}

/// Bir satır `token_count` olayı ve `rate_limits` nesnesi taşıyorsa anlık görüntü.
/// `rate_limits: null` (ör. `codex exec`) → `None` (daha eski satıra bakılır).
pub fn parse_line(line: &str, now: i64) -> Option<Snapshot> {
    if !line.contains("\"token_count\"") {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let p = v.get("payload")?;
    if p.get("type")?.as_str()? != "token_count" {
        return None;
    }
    let rl = p.get("rate_limits").filter(|r| r.is_object())?;
    let has = |k| rl.get(k).is_some_and(|w| w.is_object());
    // Penceresiz kayıt (limit dolunca `codex exec`): daha eski satıra bakılır
    if !has("primary") && !has("secondary") {
        return None;
    }
    let mut s = Snapshot::default();
    let pair = has("secondary");
    for key in ["primary", "secondary"] {
        let Some(w) = rl.get(key).filter(|w| w.is_object()) else {
            continue;
        };
        let (Some(used), Some(mins)) = (
            w.get("used_percent").and_then(|x| x.as_f64()),
            w.get("window_minutes").and_then(|x| x.as_i64()),
        ) else {
            continue;
        };
        let resets = w.get("resets_at").and_then(|x| x.as_i64());
        if resets.is_some_and(|r| r <= now) {
            continue; // pencere yenilenmiş, son kayıttaki yüzde artık geçerli değil
        }
        let win = Window {
            utilization: used.clamp(0.0, 100.0),
            resets_at: resets,
        };
        let short = if pair {
            key == "primary"
        } else {
            mins <= SHORT_MAX_MIN
        };
        if short {
            s.five_hour = Some(win);
        } else {
            s.seven_day = Some(win);
        }
    }
    Some(s)
}

/// Alt klasörleri (yalnız rakam adlı: yıl / ay / gün) büyükten küçüğe.
fn num_dirs(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<(u32, PathBuf)> = fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_str()?.parse::<u32>().ok()?;
            e.path().is_dir().then(|| (n, e.path()))
        })
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v.into_iter().map(|x| x.1).collect()
}

/// En yeni `rollout-*.jsonl` dosyaları (değişme zamanı, yol), yeniden eskiye, en çok `MAX_FILES`.
fn newest_files(root: &Path) -> Vec<(i64, PathBuf)> {
    let mut out: Vec<(i64, PathBuf)> = Vec::new();
    'all: for y in num_dirs(root) {
        for m in num_dirs(&y) {
            for d in num_dirs(&m) {
                for e in fs::read_dir(&d).into_iter().flatten().flatten() {
                    let name = e.file_name();
                    let name = name.to_string_lossy();
                    if !(name.starts_with("rollout-") && name.ends_with(".jsonl")) {
                        continue;
                    }
                    let t = e
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs() as i64);
                    out.push((t, e.path()));
                }
                if out.len() >= MAX_FILES {
                    break 'all;
                }
            }
        }
    }
    out.sort_by_key(|x| std::cmp::Reverse(x.0));
    out.truncate(MAX_FILES);
    out
}

fn read_tail(path: &Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let cut = len > TAIL;
    if cut {
        f.seek(SeekFrom::Start(len - TAIL)).ok()?;
    }
    let mut buf = Vec::with_capacity(TAIL.min(len) as usize);
    f.take(TAIL).read_to_end(&mut buf).ok()?;
    let s = String::from_utf8_lossy(&buf).into_owned();
    // kesildiyse ilk (yarım) satır atılır
    Some(if cut {
        s.split_once('\n').map_or(String::new(), |x| x.1.to_owned())
    } else {
        s
    })
}

/// En yeni dosyalarda sondan başa ilk geçerli `token_count` → (anlık görüntü, dosyanın değişme zamanı).
pub fn latest(root: &Path, now: i64) -> Option<(Snapshot, i64)> {
    for (mtime, path) in newest_files(root) {
        let Some(text) = read_tail(&path) else {
            continue;
        };
        if let Some(s) = text.lines().rev().find_map(|l| parse_line(l, now)) {
            return Some((s, mtime));
        }
    }
    None
}

/// Tray için durum: veri yoksa `State::default()` (gri `S —` / `W —`). `active` = son kayıt yeni mi.
pub fn state(root: &Path, now: i64) -> State {
    match latest(root, now) {
        Some((snapshot, mtime)) => State {
            snapshot: Some(snapshot),
            fetched_at: mtime,
            source: "Codex",
            error: String::new(),
            active: now - mtime < ACTIVE_SEC,
            accounts: Vec::new(),
        },
        None => State::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_798_000_000;

    fn line(rl: &str) -> String {
        format!(
            r#"{{"timestamp":"t","ordinal":1,"type":"event_msg","payload":{{"type":"token_count","info":{{}},"rate_limits":{rl}}}}}"#
        )
    }

    #[test]
    fn free_plan_monthly_goes_to_w() {
        // gerçek biçim (ücretsiz plan): primary 30 gün, secondary null
        let l = line(
            r#"{"limit_id":"codex","primary":{"used_percent":1.0,"window_minutes":43200,"resets_at":1798730154},"secondary":null,"plan_type":"free"}"#,
        );
        let s = parse_line(&l, NOW).unwrap();
        assert_eq!(s.five_hour, None);
        let w = s.seven_day.unwrap();
        assert_eq!((w.utilization, w.resets_at), (1.0, Some(1_798_730_154)));
    }

    #[test]
    fn two_daily_windows_fill_both() {
        // gerçek biçim (2026-12-25, ücretsiz plan): iki günlük pencere
        let l = line(
            r#"{"primary":{"used_percent":8.0,"window_minutes":1439,"resets_at":1798003600},"secondary":{"used_percent":51.0,"window_minutes":1440,"resets_at":1798003660}}"#,
        );
        let s = parse_line(&l, NOW).unwrap();
        assert_eq!(s.five_hour.unwrap().utilization, 8.0);
        assert_eq!(s.seven_day.unwrap().utilization, 51.0);
    }

    #[test]
    fn paid_plan_maps_by_window_length() {
        let l = line(
            r#"{"primary":{"used_percent":42.5,"window_minutes":300,"resets_at":1798003600},"secondary":{"used_percent":10,"window_minutes":10080,"resets_at":1798500000}}"#,
        );
        let s = parse_line(&l, NOW).unwrap();
        assert_eq!(s.five_hour.unwrap().utilization, 42.5);
        assert_eq!(s.seven_day.unwrap().resets_at, Some(1_798_500_000));
    }

    #[test]
    fn expired_window_and_missing_limits() {
        let l =
            line(r#"{"primary":{"used_percent":99,"window_minutes":300,"resets_at":1797999999}}"#);
        let s = parse_line(&l, NOW).unwrap();
        assert_eq!((s.five_hour, s.seven_day), (None, None));
        assert_eq!(parse_line(&line("null"), NOW), None); // codex exec: rate_limits null
        assert_eq!(
            parse_line(&line(r#"{"primary":null,"secondary":null}"#), NOW),
            None
        );
        assert_eq!(
            parse_line(
                r#"{"type":"event_msg","payload":{"type":"task_started"}}"#,
                NOW
            ),
            None
        );
        assert_eq!(parse_line("not json token_count", NOW), None);
    }

    #[test]
    fn latest_reads_newest_valid_line_and_falls_back() {
        let root = std::env::temp_dir().join(format!("lowmon-codex-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (d1, d2) = (root.join("2026/11/30"), root.join("2026/12/01"));
        fs::create_dir_all(&d1).unwrap();
        fs::create_dir_all(&d2).unwrap();
        let old =
            line(r#"{"primary":{"used_percent":7,"window_minutes":300,"resets_at":1798003600}}"#);
        let newer =
            line(r#"{"primary":{"used_percent":9,"window_minutes":300,"resets_at":1798003600}}"#);
        fs::write(d1.join("rollout-a.jsonl"), format!("{old}\n")).unwrap();
        // yeni dosyada geçerli satır yok → eski güne düşer
        fs::write(
            d2.join("rollout-b.jsonl"),
            format!("{}\nfoo\n", line("null")),
        )
        .unwrap();
        let (s, _) = latest(&root, NOW).unwrap();
        assert_eq!(s.five_hour.unwrap().utilization, 7.0);
        // yeni dosyada geçerli satır varsa en sondaki kazanır
        fs::write(d2.join("rollout-b.jsonl"), format!("{old}\n{newer}\nfoo\n")).unwrap();
        let (s, _) = latest(&root, NOW).unwrap();
        assert_eq!(s.five_hour.unwrap().utilization, 9.0);
        assert_eq!(state(&root.join("yok"), NOW), State::default());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    #[ignore = "gerçek ~/.codex/sessions okur"]
    fn live() {
        let now = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let st = state(&home_dir().join("sessions"), now);
        println!("{st:?}");
        assert!(
            st.snapshot.is_some(),
            "Codex oturum dosyası / rate_limits bulunamadı"
        );
    }
}
