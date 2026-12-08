//! `lowmon-hook`: Claude Code hook komutu (ADR-0034). stdin'deki hook JSON'undan yalnız
//! `hook_event_name`, `session_id`, `tool_name`, proje (`cwd` son parçası) ve güvenli özeti (`detail`,
//! ADR-0034 eki) çıkarır, tray penceresine `WM_COPYDATA` ile küçük bir JSON olarak iletir ve çıkar.
//! Komut metni, tam yol, ileti ve araç çıktısı bu süreçten dışarı çıkmaz.
//! Her zaman sessiz ve çıkış kodu 0: tray kapalıysa da Claude Code bloklanmaz, hata görmez.
//! Pencere alt sistemi: konsol (conhost) açılmaz; stdin borusu yine okunur.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::Read;

/// Alanlar belgenin başındadır; gerisi (araç girdisi / çıktısı, MB'larca olabilir) okunup atılır.
const HEAD: usize = 8 * 1024;
/// Tray'in kabul ettiği `COPYDATASTRUCT.dwData` ("LMH1"); `lowmon-tray` ile aynı olmalı.
const MAGIC: usize = 0x4C4D_4831;
const TRAY_CLASS: &str = "LowMonitorTray";

/// `"key"` + `:` + dizgi değerinin ham (kaçışlı) içeriği; ilk geçtiği yer.
// shortcut: tam JSON ayrıştırma yok (belge 8 KB'ta kesik olabilir). Dizgi içinde tırnak kaçışlı olduğundan
// `"key":` yalnız nesne anahtarı olabilir; üst düzey alanlar iç içe nesnelerden önce gelir. Claude Code
// alan sırasını değiştirirse tam ayrıştırıcıya geç.
fn field<'a>(doc: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let pat = format!("\"{key}\"");
    let mut at = find(doc, pat.as_bytes())? + pat.len();
    let skip_ws = |i: &mut usize| {
        while doc.get(*i).is_some_and(|c| c.is_ascii_whitespace()) {
            *i += 1;
        }
    };
    skip_ws(&mut at);
    if doc.get(at) != Some(&b':') {
        return None;
    }
    at += 1;
    skip_ws(&mut at);
    if doc.get(at) != Some(&b'"') {
        return None;
    }
    let start = at + 1;
    let mut i = start;
    while let Some(&c) = doc.get(i) {
        match c {
            b'\\' => i += 1,
            b'"' => return Some(&doc[start..i]),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Ham (kaçışlı) yolun son parçası: `E:\\p\\lowmonitor` → `lowmonitor`.
fn last_part(raw: &[u8]) -> &[u8] {
    raw.split(|&c| c == b'\\' || c == b'/')
        .rfind(|p| !p.is_empty())
        .unwrap_or_default()
}

/// Güvenli özet (ADR-0034 eki): Bash/Agent açıklaması, dosya araçlarında dosya adı, arama deseni.
/// Komut metni ve tam yol hiç okunmaz. Uzun değer gönderilmez (tray kısaltır; kaçış yarıda kesilmesin).
fn detail<'a>(doc: &'a [u8], tool: &[u8]) -> Option<&'a [u8]> {
    const MAX_RAW: usize = 300;
    let v = match tool {
        b"Bash" | b"Agent" | b"Task" => field(doc, "description")?,
        b"Read" | b"Edit" | b"Write" | b"MultiEdit" | b"NotebookEdit" => {
            last_part(field(doc, "file_path").or_else(|| field(doc, "notebook_path"))?)
        }
        b"Grep" | b"Glob" => field(doc, "pattern")?,
        _ => return None,
    };
    (!v.is_empty() && v.len() <= MAX_RAW).then_some(v)
}

/// `"key": true` var mı (boolean alan; `field` yalnız dizgi okur).
fn flag(doc: &[u8], key: &str) -> bool {
    let pat = format!("\"{key}\"");
    let Some(at) = find(doc, pat.as_bytes()) else {
        return false;
    };
    let rest: Vec<u8> = doc[at + pat.len()..]
        .iter()
        .copied()
        .filter(|c| !c.is_ascii_whitespace())
        .take(5)
        .collect();
    rest == b":true"
}

/// `StopFailure` hata türü (`rate_limit`, `server_error` …): yalnız `[a-z_]`, ≤ 32 karakter (ADR-0051).
/// Serbest metin (`error_details`, araç hatasının çıktısı) hiç okunmaz.
fn error_kind(doc: &[u8]) -> Option<&[u8]> {
    field(doc, "error").filter(|e| {
        (1..=32).contains(&e.len()) && e.iter().all(|&c| c.is_ascii_lowercase() || c == b'_')
    })
}

/// Claude masaüstünün oturum kimliği (`CLAUDE_CODE_HOST_SESSION_ID`, `local_…`): balona tık
/// `claude://code/continue?session=…` ile o oturumu açar (ADR-0051 eki). Biçime uymayan değer gönderilmez.
fn valid_host(v: &str) -> bool {
    v.strip_prefix("local_").is_some_and(|r| {
        (1..=64).contains(&r.len()) && r.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    })
}

fn host_session() -> Option<String> {
    std::env::var("CLAUDE_CODE_HOST_SESSION_ID")
        .ok()
        .filter(|v| valid_host(v))
}

/// Oturumun Claude org'u (`CLAUDE_CODE_ORGANIZATION_UUID`): tray aktif hesabı buna göre seçer
/// (ADR-0052). Yalnız UUID biçimi: tray'de dosya adına ve URL yoluna girer.
fn valid_org(v: &str) -> bool {
    v.len() == 36
        && v.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

fn org() -> Option<String> {
    std::env::var("CLAUDE_CODE_ORGANIZATION_UUID")
        .ok()
        .filter(|v| valid_org(v))
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Pencere aranan olaylar: bekleme (izin istemi / soru) ve tur başı / sonu (ADR-0051). Araç olaylarında
/// aranmaz: süreç ağacı taraması araç başına tekrarlanmasın; tray oturumun son penceresini saklar.
fn wants_window(event: &[u8], tool: Option<&[u8]>) -> bool {
    matches!(
        event,
        b"Notification" | b"UserPromptSubmit" | b"Stop" | b"StopFailure"
    ) || (event == b"PreToolUse" && tool == Some(b"AskUserQuestion"))
}

/// Tray'e gidecek küçük JSON; olay türü ya da oturum yoksa `None` (hiçbir şey gönderilmez).
/// `window`: `wants_window` olaylarında oturumun penceresi (balona tık onu öne getirir, issue #101).
/// `host`: Claude masaüstü oturum kimliği (`host_session`), `org`: oturumun org'u; aynı olaylarda.
fn message(
    doc: &[u8],
    window: impl FnOnce() -> Option<usize>,
    host: Option<&str>,
    org: Option<&str>,
) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(256);
    let event = field(doc, "hook_event_name")?;
    out.extend_from_slice(b"{\"hook_event_name\":\"");
    out.extend_from_slice(event);
    out.extend_from_slice(b"\",\"session_id\":\"");
    out.extend_from_slice(field(doc, "session_id")?);
    if let Some(p) = field(doc, "cwd").map(last_part).filter(|p| !p.is_empty()) {
        out.extend_from_slice(b"\",\"project\":\"");
        out.extend_from_slice(p);
    }
    let tool = field(doc, "tool_name");
    if let Some(tool) = tool {
        out.extend_from_slice(b"\",\"tool_name\":\"");
        out.extend_from_slice(tool);
        if let Some(d) = detail(doc, tool) {
            out.extend_from_slice(b"\",\"detail\":\"");
            out.extend_from_slice(d);
        }
    }
    if event == b"StopFailure"
        && let Some(e) = error_kind(doc)
    {
        out.extend_from_slice(b"\",\"detail\":\"");
        out.extend_from_slice(e);
    }
    if event == b"PostToolUseFailure" && flag(doc, "is_interrupt") {
        out.extend_from_slice(b"\",\"interrupt\":\"1");
    }
    if wants_window(event, tool) {
        if let Some(w) = window() {
            out.extend_from_slice(format!("\",\"hwnd\":\"{w}").as_bytes());
        }
        if let Some(h) = host.filter(|h| valid_host(h)) {
            out.extend_from_slice(b"\",\"host\":\"");
            out.extend_from_slice(h.as_bytes());
        }
        if let Some(o) = org.filter(|o| valid_org(o)) {
            out.extend_from_slice(b"\",\"org\":\"");
            out.extend_from_slice(o.as_bytes());
        }
    }
    out.extend_from_slice(b"\"}");
    Some(out)
}

/// Bu sürecin atalarından ilk görünür, sahipsiz üst düzey penceresi olanınki (Windows Terminal,
/// VS Code, Claude masaüstü, conhost'taki kabuk). `explorer.exe`'ye varınca durur: masaüstü / taskbar
/// oturumun penceresi değildir.
// shortcut: ata PID'i yeniden kullanılmış olabilir (ata kapanmış); oluşturma zamanı denetlenmiyor,
// yanlış pencere öne gelirse ProcessEntry + GetProcessTimes karşılaştırmasına geç.
#[cfg(windows)]
fn window() -> Option<usize> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    // (pid, ata pid, explorer mi)
    let mut procs: Vec<(u32, u32, bool)> = Vec::with_capacity(512);
    // SAFETY: anlık görüntü yalnız bu blokta; giriş yapısı boyutuyla başlatılır.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            let exe = String::from_utf16_lossy(&e.szExeFile[..n]);
            procs.push((
                e.th32ProcessID,
                e.th32ParentProcessID,
                exe.eq_ignore_ascii_case("explorer.exe"),
            ));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    // SAFETY: argümansız.
    let mut pid = unsafe { GetCurrentProcessId() };
    for _ in 0..12 {
        let parent = procs.iter().find(|p| p.0 == pid)?.1;
        let explorer = procs.iter().find(|p| p.0 == parent)?.2;
        if parent == 0 || explorer {
            return None;
        }
        if let Some(w) = top_window(parent) {
            return Some(w);
        }
        pid = parent;
    }
    None
}

#[cfg(not(windows))]
fn window() -> Option<usize> {
    None
}

/// `pid`'in görünür, sahipsiz ilk üst düzey penceresi.
#[cfg(windows)]
fn top_window(pid: u32) -> Option<usize> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible,
    };
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> i32 {
        // SAFETY: lp, `top_window`'daki `(pid, bulunan)` çiftini gösterir; EnumWindows dönene dek yaşar.
        let found = unsafe { &mut *(lp as *mut (u32, usize)) };
        let mut owner = 0;
        // SAFETY: h, EnumWindows'un verdiği geçerli tutamaç.
        unsafe {
            GetWindowThreadProcessId(h, &mut owner);
            if owner == found.0 && IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() {
                found.1 = h as usize;
                return 0; // dur
            }
        }
        1
    }
    let mut found = (pid, 0usize);
    // SAFETY: geri çağrı yalnız `found`'a yazar; EnumWindows eşzamanlı.
    unsafe { EnumWindows(Some(each), (&raw mut found) as LPARAM) };
    (found.1 != 0).then_some(found.1)
}

#[cfg(windows)]
fn send(msg: &[u8]) {
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COPYDATA,
    };
    let class: Vec<u16> = TRAY_CLASS.encode_utf16().chain([0]).collect();
    let cds = COPYDATASTRUCT {
        dwData: MAGIC,
        cbData: msg.len() as u32,
        lpData: msg.as_ptr() as *mut _,
    };
    // SAFETY: sınıf adı NUL sonlu; `cds` ve `msg` çağrı boyunca yaşar (SendMessage eşzamanlı, alıcı kopyalar).
    // Tray yoksa FindWindowW null döner; takılıysa 50 ms'de vazgeçilir.
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());
        if !hwnd.is_null() {
            SendMessageTimeoutW(
                hwnd,
                WM_COPYDATA,
                0,
                (&raw const cds) as isize,
                SMTO_ABORTIFHUNG,
                50,
                std::ptr::null_mut(),
            );
        }
    }
}

#[cfg(not(windows))]
fn send(_: &[u8]) {}

fn main() {
    let mut stdin = std::io::stdin().lock();
    let mut head = vec![0u8; HEAD];
    let mut n = 0;
    while n < HEAD {
        match stdin.read(&mut head[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    if let Some(msg) = message(
        &head[..n],
        window,
        host_session().as_deref(),
        org().as_deref(),
    ) {
        send(&msg);
    }
    // Kalanı boşalt: yazan taraf (Claude Code) kapalı boruya yazıp hata almasın.
    let mut sink = [0u8; 16 * 1024];
    while matches!(stdin.read(&mut sink), Ok(k) if k > 0) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(doc: &str) -> Option<String> {
        message(doc.as_bytes(), || None, None, None).map(|m| String::from_utf8(m).unwrap())
    }

    #[test]
    fn window_only_on_waiting_events() {
        let m = |doc: &str| {
            String::from_utf8(message(doc.as_bytes(), || Some(42), None, None).unwrap()).unwrap()
        };
        let ask =
            r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"AskUserQuestion"}"#;
        assert_eq!(
            m(ask),
            r#"{"hook_event_name":"PreToolUse","session_id":"s","tool_name":"AskUserQuestion","hwnd":"42"}"#
        );
        let note = r#"{"session_id":"s","hook_event_name":"Notification","message":"x"}"#;
        assert_eq!(
            m(note),
            r#"{"hook_event_name":"Notification","session_id":"s","hwnd":"42"}"#
        );
        // pencere bulunamadı → alan yok
        let none = message(note.as_bytes(), || None, None, None).unwrap();
        assert!(!String::from_utf8(none).unwrap().contains("hwnd"));
        // tur başı / sonu da pencereyi taşır; araç olayları taşımaz
        let stop = r#"{"session_id":"s","hook_event_name":"Stop"}"#;
        assert!(m(stop).ends_with(r#""hwnd":"42"}"#));
        let pre = r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash"}"#;
        assert!(!m(pre).contains("hwnd"));
    }

    #[test]
    fn host_session_on_window_events_only() {
        let stop = r#"{"session_id":"s","hook_event_name":"Stop"}"#;
        let m = |doc: &str, h| {
            String::from_utf8(message(doc.as_bytes(), || None, h, None).unwrap()).unwrap()
        };
        assert_eq!(
            m(stop, Some("local_b6b68151-0cfe-4ffd")),
            r#"{"hook_event_name":"Stop","session_id":"s","host":"local_b6b68151-0cfe-4ffd"}"#
        );
        let pre = r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash"}"#;
        assert!(!m(pre, Some("local_x")).contains("host"));
        // biçime uymayan değer gönderilmez (tırnak / kaçış JSON'u bozmasın)
        assert!(!m(stop, Some("local_a\"b")).contains("host"));
        assert!(!m(stop, Some("session_x")).contains("host"));
        assert!(!valid_host("local_") && valid_host("local_A-9"));
    }

    #[test]
    fn org_on_window_events_only() {
        let org = "5f5115f2-e842-4666-ae95-95eff7fdc135";
        let m = |doc: &str, o| {
            String::from_utf8(message(doc.as_bytes(), || None, None, o).unwrap()).unwrap()
        };
        let prompt = r#"{"session_id":"s","hook_event_name":"UserPromptSubmit"}"#;
        assert!(m(prompt, Some(org)).ends_with(&format!(",\"org\":\"{org}\"}}")));
        let pre = r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash"}"#;
        assert!(!m(pre, Some(org)).contains("org"));
        assert!(!m(prompt, Some("5f5115f2-e842-4666-ae95-95eff7fdc13\"")).contains("org"));
        assert!(!valid_org("5f5115f2e8424666ae9595eff7fdc1350000") && valid_org(org));
    }

    #[test]
    fn failures_carry_only_safe_fields() {
        let api = r#"{"session_id":"s","hook_event_name":"StopFailure","error":"rate_limit","error_details":"429 Too Many Requests","last_assistant_message":"API Error: sk-ant-x"}"#;
        let m = String::from_utf8(message(api.as_bytes(), || None, None, None).unwrap()).unwrap();
        assert_eq!(
            m,
            r#"{"hook_event_name":"StopFailure","session_id":"s","detail":"rate_limit"}"#
        );
        // tür beklenmedik biçimdeyse gönderilmez
        let odd =
            r#"{"session_id":"s","hook_event_name":"StopFailure","error":"Rate limit: sk-ant"}"#;
        assert!(
            !String::from_utf8(message(odd.as_bytes(), || None, None, None).unwrap())
                .unwrap()
                .contains("detail")
        );
        let tool = r#"{"session_id":"s","hook_event_name":"PostToolUseFailure","tool_name":"Bash","tool_input":{"command":"x","description":"Testler"},"error":"Exit code 1 sk-ant","is_interrupt": true}"#;
        let m = msg(tool).unwrap();
        assert_eq!(
            m,
            r#"{"hook_event_name":"PostToolUseFailure","session_id":"s","tool_name":"Bash","detail":"Testler","interrupt":"1"}"#
        );
        assert!(
            !msg(&tool.replace("true", "false"))
                .unwrap()
                .contains("interrupt")
        );
    }

    /// Gerçek ata zinciri: test süreci cargo / terminal altında; pencere bulunursa geçerli olmalı.
    #[cfg(windows)]
    #[test]
    fn real_window_is_valid_or_none() {
        if let Some(w) = window() {
            use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
            // SAFETY: yalnız doğrulama.
            assert_ne!(unsafe { IsWindow(w as _) }, 0);
        }
    }

    #[test]
    fn extracts_three_fields() {
        let doc = r#"{"session_id":"abc","transcript_path":"C:\\Users\\x\\t.jsonl","cwd":"E:\\p","hook_event_name" : "PreToolUse","tool_name":"Bash","tool_input":{"command":"echo \"tool_name\":\"Evil\" sk-ant-secret"}}"#;
        assert_eq!(
            msg(doc).as_deref(),
            Some(
                r#"{"hook_event_name":"PreToolUse","session_id":"abc","project":"p","tool_name":"Bash"}"#
            )
        );
        // araç yok
        assert_eq!(
            msg(r#"{"session_id":"s","hook_event_name":"Stop"}"#).as_deref(),
            Some(r#"{"hook_event_name":"Stop","session_id":"s"}"#)
        );
    }

    #[test]
    fn safe_detail_only() {
        let bash = r#"{"session_id":"s","cwd":"E:\\Projects\\lowmonitor","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"curl -H \"x-api-key: sk-ant-secret\" x","description":"Release build al"}}"#;
        let m = msg(bash).unwrap();
        assert!(
            m.contains(r#""project":"lowmonitor""#) && m.contains(r#""detail":"Release build al""#)
        );
        assert!(!m.contains("sk-ant") && !m.contains("curl"), "{m}");
        let edit = r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Edit","tool_input":{"file_path":"C:\\Users\\xan\\secret\\main.rs","old_string":"a"}}"#;
        let m = msg(edit).unwrap();
        assert!(
            m.contains(r#""detail":"main.rs""#) && !m.contains("xan"),
            "{m}"
        );
        // bilinmeyen araç / çok uzun açıklama → ayrıntı yok
        let mcp = r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"mcp__x__y","tool_input":{"description":"z"}}"#;
        assert!(!msg(mcp).unwrap().contains("detail"));
        let long = format!(
            r#"{{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{{"description":"{}"}}}}"#,
            "a".repeat(400)
        );
        assert!(!msg(&long).unwrap().contains("detail"));
    }

    #[test]
    fn truncated_or_incomplete() {
        // 8 KB'ta kesilmiş belge: baştaki alanlar yeter
        let doc = r#"{"session_id":"s","hook_event_name":"PostToolUse","tool_name":"Read","tool_response":"aaaa"#;
        assert_eq!(
            msg(doc).as_deref(),
            Some(r#"{"hook_event_name":"PostToolUse","session_id":"s","tool_name":"Read"}"#)
        );
        assert_eq!(msg(r#"{"hook_event_name":"Stop"}"#), None);
        assert_eq!(msg(r#"{"session_id":"s"}"#), None);
        assert_eq!(msg(r#"{"session_id":"s","hook_event_name":"St"#), None);
        assert_eq!(msg(r#"{"session_id":5,"hook_event_name":"Stop"}"#), None);
        assert_eq!(msg(""), None);
    }

    #[test]
    fn escaped_quote_in_value() {
        let doc = r#"{"session_id":"a\"b","hook_event_name":"Stop"}"#;
        assert_eq!(
            msg(doc).as_deref(),
            Some(r#"{"hook_event_name":"Stop","session_id":"a\"b"}"#)
        );
    }
}
