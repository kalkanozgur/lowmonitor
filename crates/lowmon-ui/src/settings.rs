//! Ayarlar sekmesi: kullanıcı ayar dosyaları (`ai.toml`, `taskbar.toml`, `deck.toml`).
//! Yalnız değişen anahtar yazılır (`toml_edit`: yorum + sıra korunur); sonuç dosyanın kendi
//! ayrıştırıcısıyla doğrulanmadan diske gitmez. Servis `config.toml` (ProgramData) kullanıcıya kapalı.
/// Yazma çekirdeği deck'te (LowDeck ADR-0010: telefon da `ai.toml` yazar).
pub use lowmon_deck::tomlw::{Val, apply, write};

// ---------------- Form ↔ dosyalar ----------------

use crate::SettingsForm;
use lowmon_ai::{Auth, text::Lang};
use lowmon_taskbar::{BubbleAgents, Monitor};
use std::io::Write;

const AGENTS: [BubbleAgents; 3] = [BubbleAgents::List, BubbleAgents::Steps, BubbleAgents::Count];

const MONS: [Monitor; 4] = [
    Monitor::Primary,
    Monitor::Left,
    Monitor::Right,
    Monitor::Other,
];

fn mon_name(m: Monitor) -> &'static str {
    match m {
        Monitor::Primary => "primary",
        Monitor::Left => "left",
        Monitor::Right => "right",
        Monitor::Other => "other",
    }
}

/// Blok monitörü: 0 = ortak (`None`), 1..4 = `MONS`.
fn block_idx(m: Option<Monitor>) -> i32 {
    m.and_then(|m| MONS.iter().position(|x| *x == m))
        .map_or(0, |i| i as i32 + 1)
}

/// Üç dosyayı okur; bozuk / eksik dosyada o bölüm varsayılanla dolar, hata metni döner.
pub fn load() -> (SettingsForm, Vec<String>) {
    let mut errs = Vec::new();
    let ai = lowmon_ai::Config::load(&lowmon_ai::config_path()).unwrap_or_else(|e| {
        errs.push(e);
        Default::default()
    });
    let tb = lowmon_taskbar::Config::load(&lowmon_taskbar::config_path()).unwrap_or_else(|e| {
        errs.push(format!("taskbar.toml: {e}"));
        Default::default()
    });
    let (bind, port) = match lowmon_deck::load(&lowmon_deck::config_path()) {
        Ok(d) => (d.bind, d.port.to_string()),
        Err(e) => {
            errs.push(e.to_string());
            (String::new(), String::new())
        }
    };
    let s = |v: &dyn ToString| -> slint::SharedString { v.to_string().into() };
    let f = SettingsForm {
        lang: (ai.language == Lang::En) as i32,
        refresh: s(&ai.refresh_sec),
        auth: match ai.auth {
            Auth::Auto => 0,
            Auth::OAuth => 1,
            Auth::Session => 2,
        },
        csv: ai.csv_log,
        all_accounts: ai.all_accounts,
        report: s(&ai.report_sessions),
        // Ortak monitörde `other` anlamsız: listede yok, sağ sayılır
        monitor: MONS[..3].iter().position(|m| *m == tb.monitor).unwrap_or(2) as i32,
        font_pt: s(&tb.font_pt),
        ai_on: tb.ai.enabled,
        ai_mon: block_idx(tb.ai.monitor),
        bubble: tb.ai.bubble,
        bubble_verbose: tb.ai.bubble_verbose,
        bubble_agents: AGENTS
            .iter()
            .position(|a| *a == tb.ai.bubble_agents)
            .unwrap_or(0) as i32,
        bubble_transparency: s(&tb.ai.bubble_transparency),
        ag_gemini: tb.ai.antigravity_gemini,
        ag_claude_gpt: tb.ai.antigravity_claude_gpt,
        rotate_sec: s(&tb.ai.rotate_sec),
        sys_on: tb.sys.enabled,
        // `[sys] monitor` yoksa `other`: "ortak" seçeneği yok, 0..3 = MONS
        sys_mon: MONS
            .iter()
            .position(|m| Some(*m) == tb.sys.monitor)
            .unwrap_or(3) as i32,
        cpu_temp: tb.sys.cpu_temp,
        sys_cores: tb.sys.cores,
        warn: s(&tb.sys.warn_pct),
        crit: s(&tb.sys.crit_pct),
        twarn: s(&tb.sys.temp_warn_c),
        tcrit: s(&tb.sys.temp_crit_c),
        dwarn: s(&tb.sys.disk_warn_c),
        dcrit: s(&tb.sys.disk_crit_c),
        bind: bind.into(),
        port: port.into(),
    };
    (f, errs)
}

fn int(name: &str, s: &str, lo: i64, hi: i64) -> Result<i64, String> {
    match s.trim().parse::<i64>() {
        Ok(v) if (lo..=hi).contains(&v) => Ok(v),
        _ => Err(format!("{name}: {lo}–{hi}")),
    }
}

fn pair(name: &str, w: &str, c: &str, hi: i64) -> Result<(i64, i64), String> {
    let (w, c) = (int(name, w, 1, hi)?, int(name, c, 1, hi)?);
    if w >= c {
        return Err(format!(
            "{name}: {}",
            crate::tr("uyarı < kritik olmalı", "warn must be < critical")
        ));
    }
    Ok((w, c))
}

type Changes = Vec<(&'static [&'static str], Val)>;

/// Eski ve yeni form farkı → dosya başına değişiklik listesi (ai, taskbar, deck). Geçersiz değer → hata.
pub fn diff(old: &SettingsForm, new: &SettingsForm) -> Result<[Changes; 3], String> {
    let mut ai: Changes = Vec::new();
    let mut tb: Changes = Vec::new();
    let mut deck: Changes = Vec::new();
    macro_rules! ch {
        ($list:ident, $field:ident, $path:expr, $val:expr) => {
            if old.$field != new.$field {
                $list.push(($path, $val));
            }
        };
    }
    ch!(
        ai,
        lang,
        &["language"],
        Val::Str(["tr", "en"][new.lang.clamp(0, 1) as usize].into())
    );
    let refresh = int("refresh_sec", &new.refresh, 30, 86_400)?;
    ch!(ai, refresh, &["refresh_sec"], Val::Int(refresh));
    ch!(
        ai,
        auth,
        &["auth"],
        Val::Str(["auto", "oauth", "session"][new.auth.clamp(0, 2) as usize].into())
    );
    ch!(ai, csv, &["csv_log"], Val::Bool(new.csv));
    ch!(
        ai,
        all_accounts,
        &["all_accounts"],
        Val::Bool(new.all_accounts)
    );
    let report = int("report_sessions", &new.report, 1, 200)?;
    ch!(ai, report, &["report_sessions"], Val::Int(report));

    ch!(
        tb,
        monitor,
        &["monitor"],
        Val::Str(mon_name(MONS[new.monitor.clamp(0, 2) as usize]).into())
    );
    let pt = match new.font_pt.trim().parse::<f64>() {
        Ok(v) if (6.0..=24.0).contains(&v) => v,
        _ => return Err("font_pt: 6–24".into()),
    };
    ch!(tb, font_pt, &["font_pt"], Val::Float(pt));
    let block = |i: i32| match i {
        1..=4 => Val::Str(mon_name(MONS[i as usize - 1]).into()),
        _ => Val::Remove,
    };
    ch!(tb, ai_on, &["ai", "enabled"], Val::Bool(new.ai_on));
    ch!(tb, ai_mon, &["ai", "monitor"], block(new.ai_mon));
    ch!(tb, bubble, &["ai", "bubble"], Val::Bool(new.bubble));
    ch!(
        tb,
        bubble_verbose,
        &["ai", "bubble_verbose"],
        Val::Bool(new.bubble_verbose)
    );
    ch!(
        tb,
        bubble_agents,
        &["ai", "bubble_agents"],
        Val::Str(
            AGENTS[new.bubble_agents.clamp(0, 2) as usize]
                .as_str()
                .into()
        )
    );
    let tr = int("bubble_transparency", &new.bubble_transparency, 0, 90)?;
    ch!(
        tb,
        bubble_transparency,
        &["ai", "bubble_transparency"],
        Val::Int(tr)
    );
    let rot = int("rotate_sec", &new.rotate_sec, 2, 300)?;
    ch!(tb, rotate_sec, &["ai", "rotate_sec"], Val::Int(rot));
    ch!(
        tb,
        ag_gemini,
        &["ai", "antigravity_gemini"],
        Val::Bool(new.ag_gemini)
    );
    ch!(
        tb,
        ag_claude_gpt,
        &["ai", "antigravity_claude_gpt"],
        Val::Bool(new.ag_claude_gpt)
    );
    ch!(tb, sys_on, &["sys", "enabled"], Val::Bool(new.sys_on));
    ch!(
        tb,
        sys_mon,
        &["sys", "monitor"],
        Val::Str(mon_name(MONS[new.sys_mon.clamp(0, 3) as usize]).into())
    );
    ch!(tb, cpu_temp, &["sys", "cpu_temp"], Val::Bool(new.cpu_temp));
    ch!(tb, sys_cores, &["sys", "cores"], Val::Bool(new.sys_cores));
    let (w, c) = pair("%", &new.warn, &new.crit, 100)?;
    ch!(tb, warn, &["sys", "warn_pct"], Val::Int(w));
    ch!(tb, crit, &["sys", "crit_pct"], Val::Int(c));
    let (w, c) = pair("CPU-GPU °C", &new.twarn, &new.tcrit, 150)?;
    ch!(tb, twarn, &["sys", "temp_warn_c"], Val::Int(w));
    ch!(tb, tcrit, &["sys", "temp_crit_c"], Val::Int(c));
    let (w, c) = pair("Disk °C", &new.dwarn, &new.dcrit, 150)?;
    ch!(tb, dwarn, &["sys", "disk_warn_c"], Val::Int(w));
    ch!(tb, dcrit, &["sys", "disk_crit_c"], Val::Int(c));

    if old.bind != new.bind {
        let b = new.bind.trim();
        if b.parse::<std::net::IpAddr>().is_err() {
            return Err(format!(
                "bind: {}",
                crate::tr("geçerli bir IP adresi değil", "not a valid IP address")
            ));
        }
        deck.push((&["bind"], Val::Str(b.into())));
    }
    if old.port != new.port {
        let port = int("port", &new.port, 1024, 65_535)?;
        deck.push((&["port"], Val::Int(port)));
    }
    Ok([ai, tb, deck])
}

/// Portu başka bir program dinliyor mu: tray açamayıp eskisinde kalır, arayüz ise token'ını o programa yollardı.
/// Yalnız 127.0.0.1'e bakılır (LAN adresini dinlemek güvenlik duvarı penceresi açtırır); `connect` 0.0.0.0'daki
/// dinleyiciyi de yakalar.
pub fn port_busy(port: u16) -> bool {
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    let addr = (Ipv4Addr::LOCALHOST, port).into();
    TcpListener::bind(addr).is_err()
        || TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(200)).is_ok()
}

/// Değişen dosyaları yazar; hangi dosyaların yazıldığını döner (tray'e yeniden yükleme için).
pub fn save(old: &SettingsForm, new: &SettingsForm) -> Result<[bool; 3], String> {
    let [ai, tb, deck] = diff(old, new)?;
    write(&lowmon_ai::config_path(), &ai, |s| {
        lowmon_ai::Config::parse(s).map(|_| ())
    })?;
    write(&lowmon_taskbar::config_path(), &tb, |s| {
        lowmon_taskbar::Config::parse(s).map(|_| ())
    })?;
    write(&lowmon_deck::config_path(), &deck, |s| {
        toml::from_str::<lowmon_deck::Config>(s)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })?;
    Ok([!ai.is_empty(), !tb.is_empty(), !deck.is_empty()])
}

// ---------------- Servis: ProgramData\LowMonitor\config.toml (yükseltilmiş kopya, ADR-0030 eki) ----------------

use crate::SvcForm;

/// `%ProgramData%\LowMonitor\config.toml` (`lowmon-svc` ile aynı yol).
pub fn svc_config_path() -> std::path::PathBuf {
    let base = std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into());
    std::path::PathBuf::from(base)
        .join("LowMonitor")
        .join("config.toml")
}

fn svc_empty() -> String {
    lowmon_ai::text::tr(
        "config.toml boş: eski kayıtlar silinmiyor. Saklama süresini dosyaya yazın ya da dosyayı silin",
        "config.toml is empty: old records are kept. Write the retention days or delete the file",
    )
    .into()
}

/// Dosya yoksa varsayılanlar; okunamaz / bozuk / boşsa hata (yazmaya izin verilmez). Boş dosyada varsayılanları
/// göstermek yanlış: servis ayarı hatalı sayıp silmeyi durdurur, "Kaydet" ise uzun saklamayı 30 güne indirirdi.
pub fn svc_load(path: &std::path::Path) -> Result<SvcForm, String> {
    let c = match std::fs::read_to_string(path) {
        Ok(t) if t.trim().is_empty() => return Err(svc_empty()),
        Ok(t) => lowmon_core::config::Config::parse(&t)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
        Err(e) => return Err(e.to_string()),
    };
    let s = |v: &dyn ToString| v.to_string().into();
    Ok(SvcForm {
        interval: s(&c.sampling.interval_ms),
        topn_every: s(&c.sampling.topn_every),
        topn_count: s(&c.sampling.topn_count),
        raw_days: s(&c.retention.raw_days),
        total_days: s(&c.retention.total_days),
        uac: c.events.uac,
    })
}

/// Değişen alanlar; sınırlar `Config::parse` ile aynı (çapraz kural raw ≤ total yazmadan önce parse'ta).
pub fn svc_diff(old: &SvcForm, new: &SvcForm) -> Result<Changes, String> {
    let mut c: Changes = Vec::new();
    macro_rules! ch {
        ($field:ident, $path:expr, $lo:expr, $hi:expr) => {
            let v = int($path[1], &new.$field, $lo, $hi)?;
            if old.$field != new.$field {
                c.push(($path, Val::Int(v)));
            }
        };
    }
    ch!(interval, &["sampling", "interval_ms"], 100, 60_000);
    ch!(topn_every, &["sampling", "topn_every"], 1, 3600);
    ch!(topn_count, &["sampling", "topn_count"], 0, 50);
    ch!(raw_days, &["retention", "raw_days"], 1, 3650);
    ch!(total_days, &["retention", "total_days"], 1, 3650);
    if old.uac != new.uac {
        c.push((&["events", "uac"], Val::Bool(new.uac)));
    }
    Ok(c)
}

/// Yazıldıysa `true` (servise ReloadConfig gönderilmeli).
pub fn svc_save(path: &std::path::Path, old: &SvcForm, new: &SvcForm) -> Result<bool, String> {
    let c = svc_diff(old, new)?;
    if c.is_empty() {
        return Ok(false);
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("config.toml: {e}"))?;
    // Form eski dosyadan yüklenmiş olabilir: boş dosyaya yalnız değişen alanı yazmak gerisini varsayılana döndürürdü.
    if text.trim().is_empty() {
        return Err(svc_empty());
    }
    let out = apply(&text, &c, |s| {
        lowmon_core::config::Config::parse(s).map(|_| ())
    })?;
    // Yerinde yaz (tmp + rename değil): klasörde BA'nın dosya oluşturma hakkı yok ve
    // config.toml'un korumalı DACL'ı (svc install) korunmalı. Doğrulama yazmadan önce. Yer önce ayrılır: disk
    // doluysa eski içerik bozulmadan hata döner.
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .and_then(|mut f| {
            f.set_len(out.len() as u64)?;
            f.write_all(out.as_bytes())?;
            f.sync_all()
        })
        .map_err(|e| format!("config.toml: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_port_is_detected() {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(port_busy(port));
        drop(l);
        assert!(!port_busy(port));
    }

    /// Bozuk `deck.toml` (port boş) ilgisiz ayarın kaydını engellemez.
    #[test]
    fn unchanged_port_is_not_validated() {
        let old = SettingsForm {
            port: "".into(),
            ..base()
        };
        let new = SettingsForm {
            font_pt: "10".into(),
            ..old.clone()
        };
        let [_, tb, deck] = diff(&old, &new).unwrap();
        assert!(!tb.is_empty() && deck.is_empty());
    }

    fn base() -> SettingsForm {
        SettingsForm {
            refresh: "60".into(),
            report: "20".into(),
            font_pt: "9".into(),
            warn: "75".into(),
            crit: "90".into(),
            twarn: "80".into(),
            tcrit: "90".into(),
            dwarn: "55".into(),
            dcrit: "65".into(),
            bind: "127.0.0.1".into(),
            port: "47810".into(),
            ai_mon: 2,
            sys_mon: 3,
            ag_gemini: true,
            ag_claude_gpt: true,
            rotate_sec: "8".into(),
            bubble_transparency: "45".into(),
            ..Default::default()
        }
    }

    #[test]
    fn diff_only_changed() {
        let b = base();
        let [ai, tb, deck] = diff(&b, &b).unwrap();
        assert!(ai.is_empty() && tb.is_empty() && deck.is_empty());
        let n = SettingsForm {
            lang: 1,
            ai_mon: 0,
            sys_mon: 0,
            ag_claude_gpt: false,
            rotate_sec: "12".into(),
            bubble_transparency: "70".into(),
            ..base()
        };
        let [ai, tb, deck] = diff(&b, &n).unwrap();
        assert_eq!(ai, vec![(&["language"][..], Val::Str("en".into()))]);
        assert_eq!(
            tb,
            vec![
                (&["ai", "monitor"][..], Val::Remove),
                (&["ai", "bubble_transparency"][..], Val::Int(70)),
                (&["ai", "rotate_sec"][..], Val::Int(12)),
                (&["ai", "antigravity_claude_gpt"][..], Val::Bool(false)),
                (&["sys", "monitor"][..], Val::Str("primary".into()))
            ]
        );
        assert!(deck.is_empty());
    }

    #[test]
    fn diff_rejects_bad_values() {
        let b = base();
        let bad = |n: SettingsForm| diff(&b, &n).is_err();
        assert!(bad(SettingsForm {
            warn: "95".into(),
            ..base()
        }));
        assert!(bad(SettingsForm {
            port: "80".into(),
            ..base()
        }));
        assert!(bad(SettingsForm {
            refresh: "10".into(),
            ..base()
        }));
        assert!(bad(SettingsForm {
            rotate_sec: "1".into(),
            ..base()
        }));
        assert!(bad(SettingsForm {
            bubble_transparency: "91".into(),
            ..base()
        }));
        assert!(bad(SettingsForm {
            font_pt: "x".into(),
            ..base()
        }));
        assert!(bad(SettingsForm {
            bind: "abc".into(),
            ..base()
        }));
    }

    #[test]
    fn svc_roundtrip_keeps_comments_and_validates() {
        let dir = std::env::temp_dir().join(format!("lowmon-ui-svc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        // Dosya yok → varsayılanlar
        let old = svc_load(&path).unwrap();
        assert_eq!(
            (old.interval.as_str(), old.raw_days.as_str()),
            ("1000", "7")
        );
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            &path,
            "# elle
[sampling]
interval_ms = 1000 # yorum
",
        )
        .unwrap();
        let old = svc_load(&path).unwrap();
        let mut new = old.clone();
        new.interval = "2000".into();
        assert!(svc_save(&path, &old, &new).unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# elle") && text.contains("interval_ms = 2000 # yorum"));
        assert_eq!(svc_load(&path).unwrap().interval, "2000");
        // Değişiklik yok → yazılmaz
        assert!(!svc_save(&path, &new, &new).unwrap());
        // UAC aç/kapa: [events] tablosu yoksa oluşturulur
        let mut on = new.clone();
        on.uac = true;
        assert!(svc_save(&path, &new, &on).unwrap());
        assert!(svc_load(&path).unwrap().uac);
        on.uac = false;
        assert!(
            svc_save(
                &path,
                &{
                    let mut o = on.clone();
                    o.uac = true;
                    o
                },
                &on
            )
            .unwrap()
        );
        let text = std::fs::read_to_string(&path).unwrap();
        // Alan sınırı
        let mut bad = new.clone();
        bad.topn_count = "51".into();
        assert!(svc_save(&path, &new, &bad).is_err());
        // Çapraz kural (raw ≤ total) parse'ta; dosya değişmez
        let mut bad = new.clone();
        bad.raw_days = "40".into();
        assert!(svc_save(&path, &new, &bad).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        // Kısalan içerik: eski kuyruk kalmaz
        let mut short = new.clone();
        short.interval = "500".into();
        assert!(svc_save(&path, &new, &short).unwrap());
        let now = std::fs::read_to_string(&path).unwrap();
        assert_eq!(now, text.replace("2000", "500"));
        // Form yüklendikten sonra boşalan dosyaya yazılmaz
        std::fs::write(&path, "").unwrap();
        assert!(svc_save(&path, &short, &new).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        // Bozuk dosya → okuma hatası
        std::fs::write(
            &path,
            "[sampling]
interval_ms = 5
",
        )
        .unwrap();
        assert!(svc_load(&path).is_err());
        // Boş dosya varsayılan sayılmaz: "Kaydet" 365 günlük saklamayı 30'a indirirdi
        std::fs::write(&path, "\n").unwrap();
        assert!(svc_load(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
