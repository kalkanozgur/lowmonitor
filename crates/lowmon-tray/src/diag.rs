//! "Tanılama ▸ Rapor" (ADR-0043): sorun gideren için tek metin dosyası. Yalnız okur; token içeren
//! satırlar çıkarılır, kullanıcı adı, IP adresleri ve Claude hesap kimliği maskelenir. Kullanıcı önce Notepad'de görür; gönderme onayla (ADR-0076).
use lowmon_ai::win::wide;
use std::{fmt::Write as _, os::windows::process::CommandExt, path::PathBuf, process::Command};
use windows_sys::Win32::{
    System::{
        Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
            RegGetValueW,
        },
        SystemInformation::GetLocalTime,
    },
    UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const LOG_LINES: usize = 120;
/// Raporu geliştiriciye ileten sunucu (`infra/diag-worker`, ADR-0076)
const SEND_HOST: &str = "lowmonitor-diag.kalkanozgur.workers.dev";
/// Sunucunun gövde sınırı
const SEND_MAX: usize = 60_000;

/// `%APPDATA%\LowMonitor`
pub fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("LowMonitor")
}

fn reg_str(hive: HKEY, key: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut n = std::mem::size_of_val(&buf) as u32;
    // SAFETY: buf/n geçerli; dizgeler NUL sonlu.
    let r = unsafe {
        RegGetValueW(
            hive,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut n,
        )
    };
    (r == 0).then(|| String::from_utf16_lossy(&buf[..(n as usize / 2).saturating_sub(1)]))
}

fn reg_dword(hive: HKEY, key: &str, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    // SAFETY: v/n geçerli; dizgeler NUL sonlu.
    let r = unsafe {
        RegGetValueW(
            hive,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut v).cast(),
            &mut n,
        )
    };
    (r == 0).then_some(v)
}

fn run(exe: &str, args: &[&str]) -> String {
    Command::new(exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|e| format!("çalışmadı: {e}"))
}

/// Son `n` satır.
fn tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// Sır *değeri* taşıyabilen satırları çıkarır (`token = …`, `Authorization: …`, `sk-ant-…`);
/// "OAuth token yenilendi" gibi yalnız sözcük geçen satırlar kalır. `user`, IP ve hesap kimliğini maskeler.
fn redact(text: &str, user: &str) -> String {
    let mut out: Vec<String> = text
        .lines()
        .map(|l| {
            if secret_line(l) {
                "<gizli satır çıkarıldı>".to_string()
            } else {
                l.to_string()
            }
        })
        .collect();
    out.push(String::new());
    let joined = out.join("\n");
    mask_accounts(&mask_ips(&mask_ci(&joined, user, "<kullanıcı>")))
}

/// Günlükteki Claude hesap kimliğini (`aktif hesap 1a2b3c4d`, `→ org 1a2b3c4d`) `<hesap>` yapar.
fn mask_accounts(text: &str) -> String {
    let mut out = text.to_string();
    for key in ["aktif hesap ", " org "] {
        let mut parts = out.split(key);
        let mut s = parts.next().unwrap_or_default().to_string();
        for p in parts {
            let id = |c: char| c.is_ascii_hexdigit() || c == '-';
            let n = p.find(|c| !id(c)).unwrap_or(p.len());
            s.push_str(key);
            s.push_str(if n >= 8 { "<hesap>" } else { &p[..n] });
            s.push_str(&p[n..]);
        }
        out = s;
    }
    out
}

/// IPv4 ve IPv6 adreslerini `<ip>` yapar; port, saat ve sürüm numarası kalır.
fn mask_ips(text: &str) -> String {
    let v4 = |r: &str| {
        let p: Vec<&str> = r.split('.').collect();
        p.len() == 4 && p.iter().all(|x| (1..=3).contains(&x.len()))
    };
    let text = mask_runs(
        text,
        |c| c.is_ascii_digit() || c == '.',
        &['.'],
        |r, _| v4(r),
    );
    // Sözcüğe bitişik olan adres değildir: `std::net` içindeki `d::`
    let v6 = |r: &str, alone: bool| alone && r != "::" && r.parse::<std::net::Ipv6Addr>().is_ok();
    mask_runs(&text, |c| c.is_ascii_hexdigit() || c == ':', &[], v6)
}

/// `part` karakterlerinden oluşan her diziyi (uçlarındaki `trim` hariç) `hit` derse `<ip>` yapar.
/// `hit`in ikinci değeri: dizi harfe, rakama ya da `_`'ye bitişik değil.
fn mask_runs(
    text: &str,
    part: fn(char) -> bool,
    trim: &[char],
    hit: impl Fn(&str, bool) -> bool,
) -> String {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(part) {
        let end = rest[i..].find(|c| !part(c)).map_or(rest.len(), |n| i + n);
        let (run, tail) = (&rest[i..end], &rest[end..]);
        out.push_str(&rest[..i]);
        let alone = !word(out.chars().next_back()) && !word(tail.chars().next());
        let core = run.trim_matches(trim);
        if hit(core, alone) {
            out.push_str(&run.replacen(core, "<ip>", 1));
        } else {
            out.push_str(run);
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// `needle`ı büyük/küçük harf duyarsız (ASCII) değiştirir; `to_ascii_lowercase` bayt konumlarını korur.
fn mask_ci(text: &str, needle: &str, with: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let (low, n) = (text.to_ascii_lowercase(), needle.to_ascii_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(i) = low[at..].find(&n) {
        out.push_str(&text[at..at + i]);
        out.push_str(with);
        at += i + n.len();
    }
    out.push_str(&text[at..]);
    out
}

fn secret_line(l: &str) -> bool {
    let low = l.to_ascii_lowercase();
    let key = [
        "token",
        "secret",
        "password",
        "sessionkey",
        "authorization",
        "bearer",
        "api_key",
        "apikey",
    ];
    // anahtar sözcük + hemen ardından `=` / `:` (değer ataması) ya da bilinen sır biçimleri
    let assigned = key.iter().any(|k| {
        low.match_indices(k).any(|(i, _)| {
            let rest = low[i + k.len()..].trim_start_matches(['"', '\'', ' ']);
            rest.starts_with('=') || rest.starts_with(':')
        })
    });
    assigned || low.contains("sk-ant-") || low.contains("eyj") || low.contains("bearer ")
}

fn file(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| format!("(okunamadı: {e})"))
}

fn local_time() -> String {
    // SAFETY: parametresiz, yalnız dönüş değeri.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute
    )
}

fn report() -> String {
    const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    let d = dir();
    let local =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("LowMonitor");
    let dw =
        |n| reg_dword(HKEY_CURRENT_USER, ADV, n).map_or("(yok)".to_string(), |v| v.to_string());
    let mut s = String::new();
    let _ = writeln!(s, "LowMonitor tanılama · {}", local_time());
    let _ = writeln!(s, "\n=== Sürüm ===\ntray {}", crate::update::VERSION);
    let _ = writeln!(
        s,
        "güncelleme: {}",
        crate::update::describe(&crate::update::status(), lowmon_ai::text::tr)
    );
    let _ = writeln!(
        s,
        "\n=== Windows ===\n{} {} build {}",
        reg_str(HKEY_LOCAL_MACHINE, NT, "ProductName").unwrap_or_default(),
        reg_str(HKEY_LOCAL_MACHINE, NT, "DisplayVersion").unwrap_or_default(),
        reg_str(HKEY_LOCAL_MACHINE, NT, "CurrentBuild").unwrap_or_default(),
    );
    // SAFETY: parametre sabit, yan etkisiz.
    let monitors = unsafe { GetSystemMetrics(SM_CMONITORS) };
    let _ = writeln!(
        s,
        "monitör: {monitors} · TaskbarAl={} (0=sol) TaskbarDa={} (yok=widget açık)",
        dw("TaskbarAl"),
        dw("TaskbarDa")
    );
    let _ = writeln!(
        s,
        "\n=== Servis ===\n{}",
        run("sc.exe", &["query", "LowMonitor"])
    );
    let _ = writeln!(
        s,
        "\n=== Süreçler ===\n{}",
        run("tasklist.exe", &["/FI", "IMAGENAME eq lowmon*", "/NH"])
    );
    for name in ["tray.toml", "taskbar.toml", "lowvolume.toml", "deck.toml"] {
        let _ = writeln!(s, "\n=== {name} ===\n{}", file(&d.join(name)));
    }
    let _ = writeln!(
        s,
        "\n=== deck.log (son {LOG_LINES}) ===\n{}",
        tail(&file(&d.join("deck.log")), LOG_LINES)
    );
    let _ = writeln!(
        s,
        "\n=== lowvolume.log (son 40) ===\n{}",
        tail(&file(&local.join("lowvolume.log")), 40)
    );
    redact(&s, &std::env::var("USERNAME").unwrap_or_default())
}

/// Raporu `%APPDATA%\LowMonitor\diag.txt`'e yazar (üzerine); yolu döner.
pub fn write_report() -> std::io::Result<PathBuf> {
    let path = dir().join("diag.txt");
    std::fs::create_dir_all(dir())?;
    std::fs::write(&path, report())?;
    Ok(path)
}

/// En çok `max` bayt; karakter ortadan bölünmez. Baş (sürüm, Windows, ayarlar) kalır, günlüğün sonu düşer.
fn clip(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Raporu geliştiriciye yollar (hesap gerekmez). Dosya yeniden okunur: kullanıcı Notepad'de satır silmiş ya da
/// sorunu yazmış olabilir. Bloklar: UI thread'inden çağrılmaz.
pub fn send(path: &std::path::Path) -> Result<(), String> {
    let raw = std::fs::read(path).map_err(|e| e.to_string())?;
    let user = std::env::var("USERNAME").unwrap_or_default();
    let text = redact(&String::from_utf8_lossy(&raw), &user);
    let headers: Vec<u16> = "Content-Type: text/plain; charset=utf-8\r\n"
        .encode_utf16()
        .collect();
    let body = clip(&text, SEND_MAX).as_bytes();
    let r = crate::update::http().request("POST", SEND_HOST, "/report", &headers, body)?;
    match r.status {
        201 => Ok(()),
        s => Err(format!("HTTP {s}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_harmless_token_words() {
        let t = "ai: OAuth token yenilendi
ai: sorgu başarısız: OAuth: token süresi dolmuş
Authorization: Bearer abc
x sk-ant-oat01-zzz
api_key=\"q\"";
        let r = redact(t, "");
        assert!(r.contains("OAuth token yenilendi") && r.contains("token süresi dolmuş"));
        assert!(!r.contains("abc") && !r.contains("zzz") && !r.contains("\"q\""));
    }

    #[test]
    fn clip_keeps_whole_characters() {
        assert_eq!(clip("abç", 3), "ab");
        assert_eq!(clip("abç", 4), "abç");
        assert_eq!(clip("ab", 9), "ab");
    }

    #[test]
    fn masks_user_case_insensitively() {
        let r = redact("C:\\Users\\Ahmet\\a\nahmet AHMET", "ahmet");
        assert!(!r.to_ascii_lowercase().contains("ahmet"));
        assert_eq!(r.matches("<kullanıcı>").count(), 3);
    }

    #[test]
    fn masks_addresses_only() {
        for (t, want) in [
            (
                "[192.168.1.5:47810, 127.0.0.1:47810]",
                "[<ip>:47810, <ip>:47810]",
            ),
            ("Some(10.0.0.7:51194). 10.0.0.7.", "Some(<ip>:51194). <ip>."),
            ("ip:010.0.0.7 x10.0.0.7", "ip:<ip> x<ip>"),
            ("[fe80::1c2:3%12]:80 ::1", "[<ip>%12]:80 <ip>"),
            ("2001:db8:0:0:0:0:0:1 ::ffff:1.2.3.4", "<ip> ::ffff:<ip>"),
        ] {
            assert_eq!(mask_ips(t), want);
        }
        // Saat, sürüm, derleme, Rust yolu ve maskelenmiş metin aynen kalır
        let keep =
            "2026-12-23 09:25:40.208 v1.6.1 10.0.26300.1 std::net dead::beef_x a :: b <ip> ç";
        assert_eq!(mask_ips(keep), keep);
    }

    #[test]
    fn masks_account_ids_only() {
        let t = "ai: aktif hesap 1a2b3c4d\nai: .claude-work → org 12345678\nOAuth hesabı org 1a2b3c4d-0000-4000-8000-000000000001";
        let want =
            "ai: aktif hesap <hesap>\nai: .claude-work → org <hesap>\nOAuth hesabı org <hesap>";
        assert_eq!(mask_accounts(t), want);
        assert_eq!(mask_accounts(want), want);
        let keep = "aktif hesap OAuth\nbuild 1a2b3c4d org yok";
        assert_eq!(mask_accounts(keep), keep);
    }

    #[test]
    fn redacts_secrets_and_user() {
        let t = "bind = \"1.2.3.4\"\ntoken = \"abc123\"\nC:\\Users\\ahmet\\x\nSessionKey: z";
        let r = redact(t, "ahmet");
        assert!(r.contains("bind = \"<ip>\""));
        assert!(!r.contains("abc123") && !r.contains("z\n"));
        assert!(!r.contains("ahmet"));
        assert!(r.contains(r"C:\Users\<kullanıcı>\x"));
    }

    #[test]
    fn tail_keeps_last_lines() {
        assert_eq!(tail("a\nb\nc\nd", 2), "c\nd");
        assert_eq!(tail("a", 5), "a");
        assert_eq!(tail("", 3), "");
    }

    #[test]
    fn report_has_sections_and_no_token() {
        let r = report();
        for s in [
            "=== Sürüm ===",
            "=== Windows ===",
            "=== Servis ===",
            "=== deck.toml ===",
        ] {
            assert!(r.contains(s), "{s}");
        }
        assert!(!r.to_ascii_lowercase().contains("token ="));
    }
}
