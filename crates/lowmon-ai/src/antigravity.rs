//! Antigravity (Google Gemini) yerel kotası (ADR-0064):
//! `%USERPROFILE%\.gemini\antigravity\daemon\hub_<port>.json` dosyasından aktif `language_server`
//! port ve CSRF belirteci okunur (belirteç bellekte tutulur, diske/log'a yazılmaz),
//! `http://127.0.0.1:<port>/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary`
//! yerel Connect-RPC çağrısı ile model havuzu kotaları alınır.
//! Dış ağ isteği ve OAuth belirteci okuması yoktur (ADR-0047).
use crate::api::{Snapshot, Window, parse_iso8601};
use crate::json::{self, Span, str_member};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_HUB_FILE: u64 = 4096;
const RPC_PATH: &str = "/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary";
const RPC_BODY: &[u8] = br#"{"forceRefresh":false}"#;
const SHORT_MAX_SEC: i64 = 12 * 3600;
const LONG_MIN_SEC: i64 = 24 * 3600;

/// Bir Antigravity kota grubu (ör. "Gemini Models", "Claude/GPT Models").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuotaGroup {
    pub name: String,
    pub snapshot: Snapshot,
    pub fetched_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubEntry {
    pub pid: u32,
    pub port: u16,
    pub csrf_token: String,
    modified_ms: u128,
}

impl Drop for HubEntry {
    fn drop(&mut self) {
        // SAFETY: kendi String tamponumuz; bırakmadan önce sıfırlanır.
        unsafe {
            let bytes = self.csrf_token.as_bytes_mut();
            for b in bytes.iter_mut() {
                std::ptr::write_volatile(b, 0);
            }
        }
    }
}

/// `%USERPROFILE%\.gemini\antigravity\daemon`.
pub fn daemon_dir() -> PathBuf {
    let base = std::env::var_os("GEMINI_CLI_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".gemini")
        });
    base.join("antigravity").join("daemon")
}

/// `hub_<port>.json` dosya adından port numarasını döndürür.
fn hub_port_from_name(name: &str) -> Option<u16> {
    let rest = name.strip_prefix("hub_")?.strip_suffix(".json")?;
    let port: u16 = rest.parse().ok()?;
    (port > 0).then_some(port)
}

fn is_valid_token(s: &str) -> bool {
    s.len() >= 16
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

/// `daemon_dir` içindeki geçerli ve canlı `hub_<port>.json` girdilerini yeniden eskiye döndürür.
pub fn read_hubs(dir: &Path, is_alive: impl Fn(u32) -> bool) -> Vec<HubEntry> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name();
        let Some(port) = hub_port_from_name(&name.to_string_lossy()) else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_HUB_FILE {
            continue;
        }
        let Ok(raw) = fs::read(&path) else {
            continue;
        };
        let Some(root) = json::root(&raw).filter(|r| json::is_object(&raw, *r)) else {
            continue;
        };
        let Some(pid) = json::member(&raw, root, "pid")
            .and_then(|s| json::as_number(&raw, s))
            .and_then(|v| {
                (v > 0.0 && v <= u32::MAX as f64 && v.fract() == 0.0).then_some(v as u32)
            })
        else {
            continue;
        };
        let Some(http_port) = json::member(&raw, root, "httpPort")
            .and_then(|s| json::as_number(&raw, s))
            .and_then(|v| {
                (v > 0.0 && v <= u16::MAX as f64 && v.fract() == 0.0).then_some(v as u16)
            })
        else {
            continue;
        };
        if http_port != port {
            continue;
        }
        let Some(token) = str_member(&raw, root, "csrfToken").filter(|t| is_valid_token(t)) else {
            continue;
        };
        if !is_alive(pid) {
            continue;
        }
        let modified_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis());
        out.push(HubEntry {
            pid,
            port,
            csrf_token: token,
            modified_ms,
        });
    }
    out.sort_by_key(|h| std::cmp::Reverse(h.modified_ms));
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WinKind {
    Session,
    Weekly,
}

fn bucket_kind(doc: &[u8], b: Span, resets_at: Option<i64>, now: i64) -> Option<WinKind> {
    for key in ["window", "bucketId", "displayName"] {
        let Some(s) = str_member(doc, b, key) else {
            continue;
        };
        let norm = s.trim().to_ascii_lowercase().replace('_', "-");
        let base = norm.strip_suffix(" limit").unwrap_or(&norm);
        if base == "weekly" || base.ends_with("-weekly") || base.contains("weekly") {
            return Some(WinKind::Weekly);
        }
        if matches!(
            base,
            "session" | "5h" | "5-hour" | "five hour" | "five-hour"
        ) || base.ends_with("-session")
            || base.ends_with("-5h")
            || base.ends_with("-5-hour")
        {
            return Some(WinKind::Session);
        }
    }
    // Pencere adı belirsizse sıfırlanma süresine göre tahmin et
    if let Some(r) = resets_at {
        let rem = r - now;
        if rem > 0 && rem <= SHORT_MAX_SEC {
            return Some(WinKind::Session);
        }
        if rem >= LONG_MIN_SEC {
            return Some(WinKind::Weekly);
        }
    }
    None
}

fn opt_num(doc: &[u8], obj: Span, key: &str) -> Option<f64> {
    json::member(doc, obj, key)
        .and_then(|s| json::as_number(doc, s))
        .filter(|x| x.is_finite())
}

fn remaining_fraction(doc: &[u8], b: Span) -> Option<f64> {
    if let Some(v) = opt_num(doc, b, "remainingFraction") {
        return Some(v);
    }
    if let Some(rem) = json::member(doc, b, "remaining").filter(|s| json::is_object(doc, *s)) {
        if let Some(v) = opt_num(doc, rem, "remainingFraction") {
            return Some(v);
        }
        if str_member(doc, rem, "case").as_deref() == Some("remainingFraction")
            && let Some(v) = opt_num(doc, rem, "value")
        {
            return Some(v);
        }
    }
    None
}

fn is_disabled(doc: &[u8], b: Span) -> bool {
    json::member(doc, b, "disabled")
        .map(|s| doc.get(s.begin..s.end) == Some(b"true"))
        .unwrap_or(false)
}

fn short_group_name(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return "Gemini".into();
    }
    for suffix in [" Models", " models"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            let trimmed = stripped.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    s.to_string()
}

/// `RetrieveUserQuotaSummary` JSON yanıtını model gruplarına ayrıştırır.
pub fn parse_quota_summary(doc: &[u8], now: i64) -> Vec<QuotaGroup> {
    let Some(root) = json::root(doc).filter(|r| json::is_object(doc, *r)) else {
        return Vec::new();
    };
    let container = json::member(doc, root, "response")
        .or_else(|| json::member(doc, root, "summary"))
        .filter(|s| json::is_object(doc, *s))
        .unwrap_or(root);
    let Some(groups) = json::member(doc, container, "groups").filter(|s| json::is_array(doc, *s))
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for g in json::elements(doc, groups) {
        if !json::is_object(doc, g) {
            continue;
        }
        let name = short_group_name(&str_member(doc, g, "displayName").unwrap_or_default());
        let Some(buckets) = json::member(doc, g, "buckets").filter(|s| json::is_array(doc, *s))
        else {
            continue;
        };
        let mut snap = Snapshot::default();
        for b in json::elements(doc, buckets) {
            if !json::is_object(doc, b) || is_disabled(doc, b) {
                continue;
            }
            let Some(frac) = remaining_fraction(doc, b) else {
                continue;
            };
            let resets_at = str_member(doc, b, "resetTime").and_then(|s| parse_iso8601(&s));
            if resets_at.is_some_and(|r| r <= now) {
                continue;
            }
            let Some(kind) = bucket_kind(doc, b, resets_at, now) else {
                continue;
            };
            let win = Window {
                utilization: ((1.0 - frac) * 100.0).clamp(0.0, 100.0),
                resets_at,
            };
            match kind {
                WinKind::Session => {
                    snap.five_hour.get_or_insert(win);
                }
                WinKind::Weekly => {
                    snap.seven_day.get_or_insert(win);
                }
            }
        }
        if snap.five_hour.is_some() || snap.seven_day.is_some() {
            out.push(QuotaGroup {
                name,
                snapshot: snap,
                fetched_at: now,
            });
        }
    }
    out
}

/// Çalışan Antigravity yerel RPC sunucusundan kota gruplarını okur.
/// Antigravity çalışmıyorsa `Ok(vec![])` döner.
#[cfg(windows)]
pub fn fetch_groups() -> Result<Vec<QuotaGroup>, String> {
    let hubs = read_hubs(&daemon_dir(), crate::win::is_language_server_pid);
    if hubs.is_empty() {
        return Ok(Vec::new());
    }
    let http = crate::win::Http::new("LowMonitor/1.0");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let mut last_err = String::new();
    for hub in &hubs {
        let mut hdr = crate::win::wide(&format!(
            "Content-Type: application/json\r\nConnect-Protocol-Version: 1\r\nX-Codeium-Csrf-Token: {}\r\n",
            hub.csrf_token
        ));
        let res = http.request_http("POST", "127.0.0.1", hub.port, RPC_PATH, &hdr, RPC_BODY);
        crate::win::wipe(&mut hdr);
        match res {
            Ok(r) if r.status == 200 => {
                let groups = parse_quota_summary(&r.body, now);
                if !groups.is_empty() {
                    return Ok(groups);
                }
                last_err = "empty quota summary".into();
            }
            Ok(r) => {
                last_err = format!("RPC HTTP {}", r.status);
            }
            Err(e) => {
                last_err = e;
            }
        }
    }
    Err(last_err)
}

#[cfg(not(windows))]
pub fn fetch_groups() -> Result<Vec<QuotaGroup>, String> {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_and_multi_group_summary() {
        let raw = br#"{
          "response": {
            "groups": [
              {
                "displayName": "Gemini Models",
                "buckets": [
                  {
                    "bucketId": "gemini-weekly",
                    "displayName": "Weekly Limit Remaining",
                    "window": "weekly",
                    "remainingFraction": 0.3142616,
                    "resetTime": "2026-12-17T18:07:55Z"
                  }
                ]
              },
              {
                "displayName": "Claude / GPT Models",
                "buckets": [
                  {
                    "bucketId": "claude-5h",
                    "window": "5-hour",
                    "remainingFraction": 0.75,
                    "resetTime": "2026-12-14T12:00:00Z"
                  },
                  {
                    "bucketId": "claude-weekly",
                    "window": "weekly",
                    "remainingFraction": 0.5,
                    "resetTime": "2026-12-20T00:00:00Z"
                  },
                  {
                    "bucketId": "disabled-bucket",
                    "window": "weekly",
                    "remainingFraction": 0.0,
                    "disabled": true,
                    "resetTime": "2026-12-20T00:00:00Z"
                  }
                ]
              }
            ]
          }
        }"#;
        // 2026-12-14T08:00:00Z
        let now = parse_iso8601("2026-12-14T08:00:00Z").unwrap();
        let groups = parse_quota_summary(raw, now);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].name, "Gemini");
        assert!(groups[0].snapshot.five_hour.is_none());
        let w0 = groups[0].snapshot.seven_day.unwrap();
        assert!((w0.utilization - 68.57384).abs() < 0.001);
        assert_eq!(
            w0.resets_at,
            Some(parse_iso8601("2026-12-17T18:07:55Z").unwrap())
        );

        assert_eq!(groups[1].name, "Claude / GPT");
        assert!((groups[1].snapshot.five_hour.unwrap().utilization - 25.0).abs() < 0.001);
        assert!((groups[1].snapshot.seven_day.unwrap().utilization - 50.0).abs() < 0.001);
    }

    #[test]
    fn skips_expired_buckets_and_invalid_json() {
        let now = parse_iso8601("2026-12-18T00:00:00Z").unwrap();
        let raw = br#"{"response":{"groups":[{"displayName":"Gemini","buckets":[{"window":"weekly","remainingFraction":0.2,"resetTime":"2026-12-17T18:07:55Z"}]}]}}"#;
        assert!(parse_quota_summary(raw, now).is_empty());
        assert!(parse_quota_summary(b"not json", now).is_empty());
    }

    #[test]
    fn filters_hubs_by_port_and_liveness() {
        let dir = std::env::temp_dir().join(format!("lowmon-ag-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        fs::write(
            dir.join("hub_51611.json"),
            br#"{"pid":101,"httpPort":51611,"csrfToken":"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"}"#,
        )
        .unwrap();
        // Port uyuşmazlığı
        fs::write(
            dir.join("hub_51612.json"),
            br#"{"pid":102,"httpPort":59999,"csrfToken":"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"}"#,
        )
        .unwrap();
        // Ölü PID
        fs::write(
            dir.join("hub_51613.json"),
            br#"{"pid":999,"httpPort":51613,"csrfToken":"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"}"#,
        )
        .unwrap();

        let hubs = read_hubs(&dir, |pid| pid == 101 || pid == 102);
        assert_eq!(hubs.len(), 1);
        assert_eq!(hubs[0].port, 51611);
        assert_eq!(hubs[0].pid, 101);

        let _ = fs::remove_dir_all(&dir);
    }
}
