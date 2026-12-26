//! Antigravity (Google Gemini) yerel kotası (ADR-0064):
//! `%USERPROFILE%\.gemini\antigravity\daemon\hub_<port>.json` dosyasından aktif `language_server`
//! port ve CSRF belirteci okunur (belirteç bellekte tutulur, diske/log'a yazılmaz),
//! `http://127.0.0.1:<port>/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary`
//! yerel Connect-RPC çağrısı ile model havuzu kotaları alınır.
//! Dış ağ isteği ve OAuth belirteci okuması yoktur (ADR-0047).
//! Yedek (ADR-0065): hub yoksa / RPC başarısızsa ve `agy.exe` çalışıyorsa `agy usage` çıktısı
//! (TSV) okunur; `refresh_sec` başına en çok bir kez.
//! Son başarılı sonuç `ai\antigravity-last.tsv`'de saklanır; kaynak kapalıyken o gösterilir (ADR-0077).
use crate::api::{Snapshot, Window, parse_iso8601};
use crate::json::{self, Span, str_member};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_HUB_FILE: u64 = 4096;
const RPC_PATH: &str = "/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary";
const RPC_BODY: &[u8] = br#"{"forceRefresh":false}"#;
const SHORT_MAX_SEC: i64 = 12 * 3600;
const LONG_MIN_SEC: i64 = 24 * 3600;
const LAST_FILE: &str = "antigravity-last.tsv";

/// Antigravity turu bitti (`Stop` hook'u): `agy` kapanmış olsa da bir sorgu daha yapılır.
static TURN_ENDED: AtomicBool = AtomicBool::new(false);

pub fn turn_ended() {
    TURN_ENDED.store(true, Ordering::Relaxed);
}

/// Bir Antigravity kota grubu (ör. "Gemini Models", "Claude/GPT Models").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuotaGroup {
    pub name: String,
    pub snapshot: Snapshot,
    pub fetched_at: i64,
    /// "antigravity" (yerel RPC) | "agy" (`agy usage`)
    pub source: &'static str,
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

/// Pencere adından tür: "weekly", "Weekly Limit Remaining" → hafta; "5-hour", "Five Hour Limit …" → oturum.
fn name_kind(s: &str) -> Option<WinKind> {
    let norm = s.trim().to_ascii_lowercase().replace('_', "-");
    let base = norm.strip_suffix(" limit").unwrap_or(&norm);
    if base.contains("weekly") {
        return Some(WinKind::Weekly);
    }
    if matches!(base, "session" | "5h" | "5-hour")
        || base.contains("five hour")
        || base.contains("five-hour")
        || base.ends_with("-session")
        || base.ends_with("-5h")
        || base.ends_with("-5-hour")
    {
        return Some(WinKind::Session);
    }
    None
}

fn bucket_kind(doc: &[u8], b: Span, resets_at: Option<i64>, now: i64) -> Option<WinKind> {
    ["window", "bucketId", "displayName"]
        .iter()
        .find_map(|key| str_member(doc, b, key).and_then(|s| name_kind(&s)))
        .or_else(|| time_kind(resets_at, now))
}

/// Pencere adı belirsizse sıfırlanma süresine göre tahmin.
fn time_kind(resets_at: Option<i64>, now: i64) -> Option<WinKind> {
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
                source: "antigravity",
            });
        }
    }
    out
}

/// `agy usage` çıktısı: satır başına `grup \t pencere \t NN% (kalan) \t sıfırlanma (boş olabilir)`.
pub fn parse_agy_usage(text: &str, now: i64) -> Vec<QuotaGroup> {
    let mut out: Vec<QuotaGroup> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').map(str::trim).collect();
        let [group, window, pct, rest @ ..] = f.as_slice() else {
            continue;
        };
        let Some(left) = pct
            .strip_suffix('%')
            .and_then(|p| p.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
        else {
            continue;
        };
        let resets_at = rest.first().and_then(|s| parse_iso8601(s));
        if resets_at.is_some_and(|r| r <= now) {
            continue;
        }
        let Some(kind) = name_kind(window).or_else(|| time_kind(resets_at, now)) else {
            continue;
        };
        let win = Window {
            utilization: (100.0 - left).clamp(0.0, 100.0),
            resets_at,
        };
        let name = short_group_name(group);
        let i = match out.iter().position(|g| g.name == name) {
            Some(i) => i,
            None => {
                out.push(QuotaGroup {
                    name,
                    fetched_at: now,
                    source: "agy",
                    ..Default::default()
                });
                out.len() - 1
            }
        };
        let s = &mut out[i].snapshot;
        match kind {
            WinKind::Session => s.five_hour.get_or_insert(win),
            WinKind::Weekly => s.seven_day.get_or_insert(win),
        };
    }
    out
}

/// Satır: `ad \t okunma \t kaynak \t S% \t S sıfırlanma \t W% \t W sıfırlanma` (yoksa boş).
fn encode_last(groups: &[QuotaGroup]) -> String {
    let win = |w: Option<Window>| match w {
        Some(w) => format!(
            "{}\t{}",
            w.utilization,
            w.resets_at.map_or(String::new(), |r| r.to_string())
        ),
        None => "\t".into(),
    };
    groups
        .iter()
        .map(|g| {
            format!(
                "{}\t{}\t{}\t{}\t{}\n",
                g.name.replace(['\t', '\r', '\n'], " "),
                g.fetched_at,
                g.source,
                win(g.snapshot.five_hour),
                win(g.snapshot.seven_day)
            )
        })
        .collect()
}

/// Sıfırlanma anı geçmiş pencere düşer (grup kalır: blok sayısı değişmez).
fn decode_last(text: &str, now: i64) -> Vec<QuotaGroup> {
    let win = |pct: &str, reset: &str| {
        let utilization = pct.parse::<f64>().ok().filter(|v| v.is_finite())?;
        let resets_at = reset.parse::<i64>().ok();
        (!resets_at.is_some_and(|r| r <= now)).then_some(Window {
            utilization: utilization.clamp(0.0, 100.0),
            resets_at,
        })
    };
    text.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            let [name, fetched_at, source, s, s_reset, w, w_reset] = f.as_slice() else {
                return None;
            };
            Some(QuotaGroup {
                name: (*name).into(),
                fetched_at: fetched_at.parse().ok()?,
                source: if *source == "agy" {
                    "agy"
                } else {
                    "antigravity"
                },
                snapshot: Snapshot {
                    five_hour: win(s, s_reset),
                    seven_day: win(w, w_reset),
                    ..Default::default()
                },
            })
        })
        .collect()
}

/// Canlı sonuç varsa saklar; boş ya da hatalıysa son saklananı döndürür.
// shortcut: saklı değer varken sorgu hatası çağırana iletilmez, yalnız yaş büyür; hata ayıklamak
// gerekirse sonucu ve hatayı birlikte döndür.
fn or_last(
    live: Result<Vec<QuotaGroup>, String>,
    path: &Path,
    now: i64,
) -> Result<Vec<QuotaGroup>, String> {
    let stored = fs::read_to_string(path).unwrap_or_default();
    match live {
        Ok(groups) if !groups.is_empty() => {
            let text = encode_last(&groups);
            if text != stored {
                // Yazılamazsa yalnız "son değer" eksik kalır; canlı sonuç yine döner
                if let Some(dir) = path.parent() {
                    let _ = fs::create_dir_all(dir);
                }
                let _ = lowmon_core::fs::write_atomic(path, text.as_bytes());
            }
            Ok(groups)
        }
        live => {
            let last = decode_last(&stored, now);
            if last.is_empty() { live } else { Ok(last) }
        }
    }
}

/// Son saklanan kotalar; sorgu yapmaz, süreç başlatmaz (ADR-0093).
pub fn last_groups() -> Vec<QuotaGroup> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    or_last(Ok(Vec::new()), &crate::data_dir().join(LAST_FILE), now).unwrap_or_default()
}

/// Kota gruplarını okur: önce Antigravity yerel RPC, olmazsa `agy` (ADR-0065); ikisi de yoksa
/// son saklanan değer (ADR-0077). `refresh_sec`: `agy usage` en çok bu aralıkta bir çalışır.
#[cfg(windows)]
pub fn fetch_groups(refresh_sec: u64) -> Result<Vec<QuotaGroup>, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let rpc = fetch_rpc(now);
    let live = if rpc.as_ref().is_ok_and(|g| !g.is_empty()) {
        TURN_ENDED.store(false, Ordering::Relaxed);
        rpc
    } else {
        agy::fetch(now, refresh_sec).unwrap_or(rpc)
    };
    or_last(live, &crate::data_dir().join(LAST_FILE), now)
}

#[cfg(windows)]
fn fetch_rpc(now: i64) -> Result<Vec<QuotaGroup>, String> {
    let hubs = read_hubs(&daemon_dir(), crate::win::is_language_server_pid);
    if hubs.is_empty() {
        return Ok(Vec::new());
    }
    let http = crate::win::Http::new("LowMonitor/1.0");
    let mut last_err = String::new();
    for hub in &hubs {
        let mut hdr = crate::win::wide_header(&format!(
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

/// `agy usage` alt süreci (ADR-0065).
#[cfg(windows)]
mod agy {
    use super::{QuotaGroup, parse_agy_usage};
    use std::io::Read;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const TIMEOUT: Duration = Duration::from_secs(20);
    /// (son çalıştırma, son sonuç); hata da saklanır: aralık içinde eski kota "başarılı" görünmesin
    type Last = (i64, Result<Vec<QuotaGroup>, String>);
    static LAST: Mutex<Last> = Mutex::new((0, Ok(Vec::new())));

    fn exe() -> PathBuf {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
            .join("agy")
            .join("bin")
            .join("agy.exe")
    }

    /// agy kurulu değilse ya da çalışmıyor ve biten tur sorgusu beklemiyorsa None (ADR-0032/0077).
    pub fn fetch(now: i64, refresh_sec: u64) -> Option<Result<Vec<QuotaGroup>, String>> {
        let exe = exe();
        if !exe.is_file() {
            return None;
        }
        let running = crate::win::process_running("agy.exe");
        // Kilit çalıştırma boyunca tutulur: tray ve UI aynı anda iki agy başlatmasın
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        // Hata da aralığı bekler: başarısız agy her turda yeniden başlatılmasın. abs: saat geri alınabilir
        let due = last.0 == 0 || (now - last.0).abs() >= refresh_sec as i64;
        // Biten tur: aralık dolana dek bayrak bekler, sonra agy kapalıyken de bir kez sorulur
        if !running && !(due && super::TURN_ENDED.load(Ordering::Relaxed)) {
            return None;
        }
        if due {
            super::TURN_ENDED.store(false, Ordering::Relaxed);
            let usage = run(Command::new(&exe).arg("usage"), TIMEOUT);
            *last = (now, usage.map(|out| parse_agy_usage(&out, now)));
        }
        Some(last.1.clone())
    }

    /// Sürecin ağacı: zaman aşımında agy'nin başlattığı `language_server` da kapanır. Kapatmak
    /// (başarılı çalışma) süreçlere dokunmaz.
    struct Job(HANDLE);

    impl Job {
        fn of(child: &Child) -> Option<Job> {
            // SAFETY: isimsiz iş nesnesi; child tutamacı çağrı boyunca açık, iş tutamacını Drop kapatır.
            unsafe {
                let job = Job(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
                let ok = !job.0.is_null()
                    && AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) != 0;
                ok.then_some(job)
            }
        }

        fn kill(&self) {
            // SAFETY: self.0 açık iş tutamacı.
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: CreateJobObjectW'den gelen tutamaç bir kez kapatılır.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn run(command: &mut Command, timeout: Duration) -> Result<String, String> {
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("agy: {e}"))?;
        let job = Job::of(&child);
        let start = Instant::now();
        // stdout ayrı thread'de okunur: agy'nin başlattığı süreç boruyu açık tutarsa okumanın sonu gelmez
        let mut pipe = child.stdout.take().ok_or("agy: stdout yok")?;
        let text = Arc::new(Mutex::new(Vec::new()));
        let (done_tx, done_rx) = mpsc::channel();
        let sink = Arc::clone(&text);
        std::thread::spawn(move || {
            let mut chunk = [0u8; 1024];
            while let Ok(n @ 1..) = pipe.read(&mut chunk) {
                let mut all = sink.lock().unwrap_or_else(|e| e.into_inner());
                all.extend_from_slice(&chunk[..n]);
            }
            let _ = done_tx.send(());
        });
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if start.elapsed() < timeout => {
                    std::thread::sleep(Duration::from_millis(100))
                }
                _ => {
                    if let Some(job) = &job {
                        job.kill();
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("agy usage: zaman aşımı".into());
                }
            }
        };
        if !status.success() {
            return Err(format!("agy usage: {status}"));
        }
        // agy çıktı: kalan çıktı en çok 1 s beklenir
        let _ = done_rx.recv_timeout(Duration::from_secs(1));
        let out = std::mem::take(&mut *text.lock().unwrap_or_else(|e| e.into_inner()));
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Zaman aşımı torunu da kapatır: torun 3 s sonra işaret dosyası yazardı.
        #[test]
        fn timeout_kills_the_whole_tree() {
            let dir = std::env::temp_dir().join(format!("lowmon-agy-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let marker = dir.join("marker.txt");
            let _ = std::fs::remove_file(&marker);
            std::fs::write(
                dir.join("child.cmd"),
                "@ping -n 4 127.0.0.1 >nul\r\n@echo x > marker.txt\r\n",
            )
            .unwrap();
            std::fs::write(
                dir.join("parent.cmd"),
                "@start /b cmd /c .\\child.cmd >nul\r\n@ping -n 20 127.0.0.1 >nul\r\n",
            )
            .unwrap();
            let got = run(
                Command::new("cmd")
                    .args(["/c", r".\parent.cmd"])
                    .current_dir(&dir),
                Duration::from_secs(1),
            );
            assert_eq!(got, Err("agy usage: zaman aşımı".into()));
            std::thread::sleep(Duration::from_secs(5));
            let survived = marker.exists();
            let _ = std::fs::remove_dir_all(&dir);
            assert!(!survived, "torun süreç yaşadı");
        }

        /// agy çıkar ama başlattığı süreç stdout'u açık tutar: okuma onu beklememeli.
        #[test]
        fn open_pipe_of_a_grandchild_does_not_block() {
            let dir = std::env::temp_dir().join(format!("lowmon-agy-pipe-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("child.cmd"), "@ping -n 10 127.0.0.1 >nul\r\n").unwrap();
            std::fs::write(
                dir.join("parent.cmd"),
                "@echo quota\r\n@start /b cmd /c .\\child.cmd\r\n",
            )
            .unwrap();
            let start = Instant::now();
            let got = run(
                Command::new("cmd")
                    .args(["/c", r".\parent.cmd"])
                    .current_dir(&dir),
                Duration::from_secs(5),
            );
            let took = start.elapsed();
            assert!(got.as_ref().is_ok_and(|o| o.contains("quota")), "{got:?}");
            assert!(took < Duration::from_secs(5), "{took:?}");
        }
    }
}

#[cfg(not(windows))]
pub fn fetch_groups(_refresh_sec: u64) -> Result<Vec<QuotaGroup>, String> {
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
    fn parses_agy_usage_tsv() {
        // agy 2026-12-14 çıktısı (Claude/GPT sıfırlanma sütunu boş)
        let out = "Gemini Models\tWeekly Limit Remaining\t98%\t2026-12-21T08:23:39Z\n\
                   Gemini Models\tFive Hour Limit Remaining\t94%\t2026-12-14T13:23:39Z\n\
                   Claude and GPT models\tWeekly Limit Remaining\t100%\t\n\
                   Claude and GPT models\tFive Hour Limit Remaining\t100%\t\n\
                   garbage line\n";
        let now = parse_iso8601("2026-12-14T12:00:00Z").unwrap();
        let g = parse_agy_usage(out, now);
        assert_eq!(g.len(), 2);
        assert_eq!((g[0].name.as_str(), g[0].source), ("Gemini", "agy"));
        assert!((g[0].snapshot.seven_day.unwrap().utilization - 2.0).abs() < 1e-9);
        let s = g[0].snapshot.five_hour.unwrap();
        assert!((s.utilization - 6.0).abs() < 1e-9);
        assert_eq!(s.resets_at, parse_iso8601("2026-12-14T13:23:39Z"));
        assert_eq!(g[1].name, "Claude and GPT");
        assert_eq!(g[1].snapshot.five_hour.unwrap().utilization, 0.0);
        assert_eq!(g[1].snapshot.seven_day.unwrap().resets_at, None);
        // süresi geçmiş satır düşer
        let late = parse_iso8601("2026-12-15T00:00:00Z").unwrap();
        assert!(parse_agy_usage(out, late)[0].snapshot.five_hour.is_none());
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

    #[test]
    fn keeps_last_value() {
        let dir = std::env::temp_dir().join(format!("lowmon-aglast-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join(LAST_FILE);
        // Saklı değer yokken canlı sonuç olduğu gibi döner
        assert_eq!(or_last(Ok(Vec::new()), &path, 100), Ok(Vec::new()));
        assert_eq!(or_last(Err("x".into()), &path, 100), Err("x".into()));

        let win = |utilization, resets_at| {
            Some(Window {
                utilization,
                resets_at,
            })
        };
        let live = vec![QuotaGroup {
            name: "Claude and GPT".into(),
            snapshot: Snapshot {
                five_hour: win(6.5, Some(200)),
                seven_day: win(2.0, None),
                ..Default::default()
            },
            fetched_at: 90,
            source: "agy",
        }];
        assert_eq!(or_last(Ok(live.clone()), &path, 100), Ok(live.clone()));
        assert_eq!(or_last(Ok(Vec::new()), &path, 100), Ok(live.clone()));
        assert_eq!(or_last(Err("x".into()), &path, 100), Ok(live.clone()));
        // Sıfırlanan pencere düşer, grup kalır
        let late = or_last(Ok(Vec::new()), &path, 200).unwrap();
        assert_eq!(late[0].snapshot.five_hour, None);
        assert_eq!(late[0].snapshot.seven_day, live[0].snapshot.seven_day);
        assert!(decode_last("bozuk\tsatır\n", 0).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "canlı Antigravity RPC / agy okur"]
    fn live() {
        let groups = fetch_groups(60).expect("antigravity fetch_groups");
        assert!(!groups.is_empty(), "hiç kota grubu dönmedi");
        for g in &groups {
            eprintln!(
                "{} [{}]: S={:?} W={:?}",
                g.name,
                g.source,
                g.snapshot.five_hour.map(|w| w.utilization.round()),
                g.snapshot.seven_day.map(|w| w.utilization.round()),
            );
        }
    }
}
