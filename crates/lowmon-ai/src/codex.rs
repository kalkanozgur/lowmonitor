//! Codex kullanımı (ADR-0047): ağ ve belirteç olmadan, Codex'in yerel oturum dosyasından.
//! `%USERPROFILE%\.codex\sessions\YYYY\MM\DD\rollout-*.jsonl` içindeki son
//! `event_msg` / `token_count` satırının `rate_limits.primary|secondary` nesneleri okunur
//! (`used_percent`, `window_minutes`, `resets_at` Unix s).
//! İki pencere varsa `primary` → `S` (`five_hour`), `secondary` → `W` (`seven_day`): ücretsiz planda ikisi de
//! günlük olabiliyor (1439 / 1440 dk, 2026-12-25). Tek pencere süresine göre: ≤ 12 sa → `S`, uzunu → `W`.
//! Süresi dolmuş pencere, yeni ölçüm gelene kadar ↻ olarak gösterilir.
//! shortcut: belgesiz dosya biçimi; alan adı değişirse "veri yok" (gri) olur, hata vermez.
use crate::{
    State,
    api::{Snapshot, Window, parse_iso8601},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

/// Dosya sonundan okunan en çok bayt (son `token_count` satırı sonda)
const TAIL: u64 = 256 * 1024;
/// Tek pencereli planda `S` üst sınırı (dk)
const SHORT_MAX_MIN: i64 = 12 * 60;
/// AI sekmesindeki "etkin" etiketi için son kayıt yaşı (sn).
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
    let (mut s, _) = record(line)?;
    expire(&mut s, now);
    Some(s)
}

fn expire(s: &mut Snapshot, now: i64) {
    for w in [&mut s.five_hour, &mut s.seven_day].into_iter().flatten() {
        if w.resets_at.is_some_and(|r| r <= now) {
            w.utilization = 0.0;
        }
    }
}

fn record(line: &str) -> Option<(Snapshot, Option<i64>)> {
    if !line.contains("\"token_count\"") {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let p = v.get("payload")?;
    if p.get("type")?.as_str()? != "token_count" {
        return None;
    }
    let rl = p.get("rate_limits").filter(|r| r.is_object())?;
    if rl
        .get("limit_id")
        .is_some_and(|id| !id.is_null() && id != "codex")
    {
        return None;
    }
    let mut s = Snapshot::default();
    let pair = rl.get("secondary").is_some_and(|w| w.is_object());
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
        let win = Window {
            utilization: used.clamp(0.0, 100.0),
            resets_at: w.get("resets_at").and_then(|x| x.as_i64()),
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
    if s.five_hour.is_none() && s.seven_day.is_none() {
        return None;
    }
    let at = v["timestamp"].as_str().and_then(parse_iso8601);
    Some((s, at))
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

// shortcut: en yeni 7 klasörden daha eski bir günde açılıp sürdürülen oturum kaçırılır.
fn newest_files(root: &Path) -> impl Iterator<Item = PathBuf> {
    num_dirs(root)
        .into_iter()
        .flat_map(|y| num_dirs(&y))
        .flat_map(|m| num_dirs(&m))
        .take(7)
        .flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten())
        .filter_map(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            (name.starts_with("rollout-") && name.ends_with(".jsonl")).then(|| e.path())
        })
}

fn read_tail(path: &Path, len: u64) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let cut = len > TAIL;
    if cut {
        f.seek(SeekFrom::Start(len - TAIL)).ok()?;
    }
    let mut buf = Vec::with_capacity(TAIL.min(len) as usize);
    f.take(TAIL.min(len)).read_to_end(&mut buf).ok()?;
    let s = String::from_utf8_lossy(&buf).into_owned();
    // kesildiyse ilk (yarım) satır atılır
    Some(if cut {
        s.split_once('\n').map_or(String::new(), |x| x.1.to_owned())
    } else {
        s
    })
}

/// Dosya boyu ve son ham ölçüm (geçerli kayıt bulunamaması da önbelleklenir).
type Cached = (u64, Option<(Snapshot, i64)>);

/// Açık dosyanın NTFS değişme zamanı donabilir; yalnız zaman damgası yoksa kullanılır.
pub fn latest(root: &Path, now: i64) -> Option<(Snapshot, i64)> {
    thread_local! {
        static CACHE: RefCell<HashMap<PathBuf, Cached>> = RefCell::new(HashMap::new());
    }
    let (mut s, at) = CACHE.with_borrow_mut(|cache| {
        let old = std::mem::take(cache);
        cache.reserve(old.len());
        newest_files(root)
            .filter_map(|path| {
                let meta = fs::metadata(&path).ok()?;
                let len = meta.len();
                let last = match old.get(&path) {
                    Some(&(size, last)) if size == len => last,
                    _ => {
                        let mtime = meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map_or(0, |d| d.as_secs() as i64);
                        // kayıtlar zaman sırasıyla eklenir: sondan ilk geçerli olan en yenisi
                        let found = read_tail(&path, len)
                            .and_then(|t| t.lines().rev().find_map(record))
                            .map(|(s, at)| (s, at.unwrap_or(mtime)));
                        // büyüyen dosyanın kuyruğunda kayıt kalmadıysa (ya da okunamadıysa) eskisi geçerli
                        found.or_else(|| {
                            old.get(&path)
                                .filter(|&&(size, _)| size < len)
                                .and_then(|&(_, last)| last)
                        })
                    }
                };
                cache.insert(path, (len, last));
                last
            })
            .max_by_key(|&(_, at)| at)
    })?;
    expire(&mut s, now);
    Some((s, at))
}

/// Tray için durum: veri yoksa `State::default()` (gri `S —` / `W —`). `active` = son kayıt yeni mi.
pub fn state(root: &Path, now: i64) -> State {
    match latest(root, now) {
        Some((snapshot, fetched_at)) => State {
            snapshot: Some(snapshot),
            fetched_at,
            source: "Codex",
            error: String::new(),
            active: now - fetched_at < ACTIVE_SEC,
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
    fn only_codex_or_legacy_limits() {
        let l = line(r#"{"limit_id":"codex","primary":{"used_percent":14,"window_minutes":300}}"#);
        assert!(parse_line(&l, NOW).is_some());
        assert!(parse_line(&l.replace("codex", "premium"), NOW).is_none());
        assert!(parse_line(&l.replace("\"codex\"", "null"), NOW).is_some());
    }

    #[test]
    fn expired_window_and_missing_limits() {
        let l =
            line(r#"{"primary":{"used_percent":99,"window_minutes":300,"resets_at":1797999999}}"#);
        let s = parse_line(&l, NOW).unwrap();
        let w = s.five_hour.unwrap();
        assert_eq!((w.utilization, w.resets_at), (0.0, Some(NOW - 1)));
        assert_eq!(s.seven_day, None);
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
    fn stale_only_after_an_hour_without_a_live_short_window() {
        let mut st = State {
            source: "Codex",
            fetched_at: NOW,
            ..Default::default()
        };
        assert!(st.stale(NOW, 180));
        let mut s = parse_line(
            &line(r#"{"primary":{"used_percent":14,"window_minutes":300,"resets_at":1798007200},"secondary":{"used_percent":13,"window_minutes":10080}}"#),
            NOW,
        )
        .unwrap();
        st.snapshot = Some(s);
        assert!(!st.stale(NOW + 7199, 30));
        assert!(st.stale(NOW + 7200, 7200));
        assert!(st.measured(NOW + 7200).unwrap().five_hour.is_none());
        s.five_hour = None;
        st.snapshot = Some(s);
        assert!(!st.stale(NOW + 3600, 30));
        assert!(st.stale(NOW + 3601, 7200));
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
        let a = d1.join("rollout-a.jsonl");
        fs::write(&a, format!("{old}\n")).unwrap();
        let freeze = || {
            fs::File::options()
                .write(true)
                .open(&a)
                .unwrap()
                .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1000))
                .unwrap();
        };
        freeze();
        // yeni dosyada geçerli satır yok → eski güne düşer
        fs::write(
            d2.join("rollout-b.jsonl"),
            format!("{}\nfoo\n", line("null")),
        )
        .unwrap();
        let (s, at) = latest(&root, NOW).unwrap();
        assert_eq!(at, 1000);
        assert_eq!(s.five_hour.unwrap().utilization, 7.0);
        // yeni dosyada geçerli satır varsa en sondaki kazanır
        fs::write(d2.join("rollout-b.jsonl"), format!("{old}\n{newer}\nfoo\n")).unwrap();
        let (s, _) = latest(&root, NOW).unwrap();
        assert_eq!(s.five_hour.unwrap().utilization, 9.0);
        // Açık dosyanın mtime'ı donmuş, daha yeni klasörde 20'den fazla aday var.
        let ts = "2026-12-01T12:00:00.123Z";
        fs::write(&a, old.replace("\"t\"", &format!("\"{ts}\""))).unwrap();
        freeze();
        for i in 0..21 {
            fs::write(
                d2.join(format!("rollout-{i}.jsonl")),
                newer.replace("\"t\"", "\"2026-12-01T11:59:59Z\""),
            )
            .unwrap();
        }
        fs::write(d2.join("rollout-b.jsonl"), line("null")).unwrap();
        state(&root, NOW);
        // büyüyen dosyanın son 256 KiB'ında kayıt yoksa önceki ölçümü kalır
        let pad = "x".repeat(TAIL as usize + 1);
        let grown = format!("{}\n{pad}\n", fs::read_to_string(&a).unwrap().trim_end());
        fs::write(&a, grown).unwrap();
        let st = state(&root, NOW);
        assert_eq!(st.fetched_at, parse_iso8601(ts).unwrap());
        assert_eq!(st.snapshot.unwrap().five_hour.unwrap().utilization, 7.0);
        let (s, _) = latest(&root, NOW + 3600).unwrap();
        assert_eq!(s.five_hour.unwrap().utilization, 0.0);
        for day in 2..=7 {
            fs::create_dir_all(root.join(format!("2026/12/{day:02}"))).unwrap();
        }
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
