//! lowvolume (ADR-0039): taskbar üstünde tekerlek → sistem sesi; aynı süreçte, ayarı arayüzde (Ayarlar > Genel).

use lowmon_ai::text::tr;
use std::cell::RefCell;
use std::path::Path;

pub const ID_ENABLED: usize = lowmon_core::tray::cmd::VOL_ENABLED;

thread_local! {
    /// Yalnız UI thread'inde. Err = çalışmıyor (neden Ayarlar'da).
    static VOL: RefCell<Result<lowvolume::Handle, String>> = const { RefCell::new(Err(String::new())) };
}

fn load() -> lowvolume::Config {
    let (cfg, err) = lowvolume::Config::load(&lowvolume::Config::path());
    if let Some(e) = err {
        lowmon_deck::log::write(&format!("lowvolume.toml: {e}"));
    }
    cfg
}

/// Tray açılışında ve çalışmıyorken "Yeniden yükle"de. Standalone `lowvolume.exe` çalışıyorsa hook'u o tutar.
pub fn start() {
    let r = lowvolume::start(&load()).map_err(|e| match e {
        lowvolume::Error::AlreadyRunning => tr(
            "Standalone lowvolume çalışıyor",
            "Standalone lowvolume running",
        )
        .to_string(),
        e => {
            lowmon_deck::log::write(&format!("lowvolume: {e}"));
            e.to_string()
        }
    });
    VOL.set(r);
}

/// Çalışıyorsa config'i uygular; değilse (standalone kapandıysa) yeniden başlatmayı dener.
pub fn reload() {
    let running = VOL.with_borrow(|v| v.as_ref().map(|h| h.reload(&load())).is_ok());
    if !running {
        start();
    }
}

/// WM_DESTROY'da: hook'u süreç çıkışından önce kaldırır. Aksi hâlde TLS yıkıcısı, ExitProcess'in
/// sonlandırdığı thread'leri join etmeye çalışır → "threads should not terminate unexpectedly".
pub fn stop() {
    VOL.set(Err(String::new()));
}

/// Anahtar kalıcı (ADR-0106): `lowvolume.toml` `[general] enabled`. Yazılamazsa bu oturumda yine geçerli.
pub fn toggle() {
    VOL.with_borrow(|v| {
        if let Ok(h) = v {
            let on = !h.enabled();
            h.set_enabled(on);
            if let Err(e) = persist(&lowvolume::Config::path(), on) {
                lowmon_deck::log::write(&format!("lowvolume.toml yazılamadı: {e}"));
            }
        }
    });
}

fn persist(path: &Path, on: bool) -> Result<(), String> {
    use lowmon_deck::tomlw::{Val, write};
    ensure_config(path);
    write(path, &[(&["general", "enabled"], Val::Bool(on))], |s| {
        lowvolume::Config::parse(s).1.map_or(Ok(()), Err)
    })
}

/// Arayüz için durum (ADR-0055): metin + etkin ("1" / "0" / "" = çalışmıyor).
pub fn ui_status(out: &mut Vec<(&'static str, String)>) {
    let (status, enabled) = VOL.with_borrow(|v| match v {
        Ok(h) if h.enabled() => (tr("Çalışıyor", "Running").to_string(), "1"),
        Ok(_) => (tr("Devre dışı", "Disabled").to_string(), "0"),
        Err(e) => (format!("{}: {e}", tr("Kapalı", "Off")), ""),
    });
    out.push(("vol_status", status));
    out.push(("vol_enabled", enabled.into()));
}

/// Dosya yoksa yorumlu şablonu yazar.
/// Şablon varsayılanlarla birebir (test); standalone `lowvolume.exe` ile aynı metin.
const TEMPLATE: &str = r#"# lowvolume — taskbar üstünde tekerlek → sistem sesi. Elle değişince Ayarlar > Sistem > "Yeniden yükle".

[general]
enabled = true

[volume]
invert = false           # tekerlek yönünü ters çevir
ignore_injected = true   # yazılımın ürettiği tekerlek olaylarını yok say (Logitech/RDP sorununda false)

[taskbar]
primary = true           # ana monitör taskbar'ı
secondary = true         # diğer monitörlerin taskbar'ı

[advanced]
rehook_interval_s = 60   # hook'u periyodik yeniden kur (0 = kapalı)
"#;

pub fn ensure_config(path: &Path) {
    if !path.exists() {
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        // create_new: aynı anda oluşmuşsa üzerine yazmaz; hata sessiz, varsayılanlar geçerli kalır
        let _ = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, TEMPLATE.as_bytes()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_equals_defaults() {
        let (c, err) = lowvolume::Config::parse(TEMPLATE);
        assert!(err.is_none());
        assert_eq!(c, lowvolume::Config::default());
    }

    #[test]
    fn switch_is_kept_in_the_file() {
        let dir = std::env::temp_dir().join(format!("lowmon-vol-{}", std::process::id()));
        let path = dir.join("lowvolume.toml");
        persist(&path, false).unwrap(); // dosya yok: şablondan
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# tekerlek yönünü ters çevir"));
        assert!(!lowvolume::Config::load(&path).0.general.enabled);
        persist(&path, true).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), TEMPLATE);
        // Bozuk dosyaya dokunulmaz
        std::fs::write(&path, "[general").unwrap();
        assert!(persist(&path, false).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[general");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
