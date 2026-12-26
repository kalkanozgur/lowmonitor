//! `%APPDATA%\LowMonitor\tray.toml` (ADR-0041): tray'in kalıcı tercihleri. Dosya ya da alan yoksa
//! eski davranış (hepsi açık); yeni kurulumda setup seçimine göre yazılır (`--setup`), menüden değişir.
use serde::Deserialize;
use std::{
    io,
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
};

/// Tray simgesine sol tık ne yapar (ADR-0087). Sıra = Ayarlar listesi ve `cmd::CLICK + i`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LeftClick {
    Open,
    /// Varsayılan (ADR-0100)
    #[default]
    Processes,
    Ai,
    Menu,
    None,
}

impl LeftClick {
    pub const ALL: [LeftClick; 5] = [
        Self::Open,
        Self::Processes,
        Self::Ai,
        Self::Menu,
        Self::None,
    ];

    fn key(self) -> &'static str {
        ["open", "processes", "ai", "menu", "none"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Prefs {
    /// Alarm balonları (tray bildirimi)
    pub balloons: bool,
    /// Açılışta ve 24 saatte bir yeni sürüm kontrolü
    pub update_check: bool,
    pub left_click: LeftClick,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            balloons: true,
            update_check: true,
            left_click: LeftClick::default(),
        }
    }
}

pub fn path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join("LowMonitor")
        .join("tray.toml")
}

/// Dosya yok / bozuk → varsayılan (açık).
pub fn load() -> Prefs {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|t| toml::from_str(&t).ok())
        .unwrap_or_default()
}

static BALLOONS: AtomicBool = AtomicBool::new(true);
static UPDATE_CHECK: AtomicBool = AtomicBool::new(true);
static LEFT_CLICK: AtomicU8 = AtomicU8::new(0);

/// Açılışta bir kez: dosyayı okur, thread'ler arası okunan değerleri kurar.
pub fn init() {
    let p = load();
    BALLOONS.store(p.balloons, Ordering::Relaxed);
    UPDATE_CHECK.store(p.update_check, Ordering::Relaxed);
    LEFT_CLICK.store(p.left_click as u8, Ordering::Relaxed);
}

pub fn left_click() -> LeftClick {
    LeftClick::ALL[LEFT_CLICK.load(Ordering::Relaxed) as usize]
}

pub fn balloons() -> bool {
    BALLOONS.load(Ordering::Relaxed)
}

pub fn update_check() -> bool {
    UPDATE_CHECK.load(Ordering::Relaxed)
}

/// Menüden değişiklik: önce bellekteki değer, sonra dosya (yazma hatası dönerse değer yine de bu oturumda geçerli).
pub fn set(f: impl FnOnce(&mut Prefs)) -> io::Result<()> {
    let mut p = Prefs {
        balloons: balloons(),
        update_check: update_check(),
        left_click: left_click(),
    };
    f(&mut p);
    BALLOONS.store(p.balloons, Ordering::Relaxed);
    UPDATE_CHECK.store(p.update_check, Ordering::Relaxed);
    LEFT_CLICK.store(p.left_click as u8, Ordering::Relaxed);
    let path = path();
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    lowmon_ai::win::write_atomic(&path, text(&p).as_bytes())
}

fn text(p: &Prefs) -> String {
    // Varsayılan sol tık yazılmaz: eski sürüm bilmediği anahtarda tüm dosyayı varsayılana döndürür
    let click = if p.left_click == LeftClick::default() {
        String::new()
    } else {
        format!("left_click = \"{}\"\n", p.left_click.key())
    };
    format!(
        "# LowMonitor tray tercihleri (tray menüsünden de değişir).\n\
         # balloons: alarm balonları; update_check: açılışta ve 24 saatte bir yeni sürüm kontrolü\n\
         # left_click: simgeye sol tık: open, processes, ai, menu, none\n\
         balloons = {}\nupdate_check = {}\n{click}",
        p.balloons, p.update_check
    )
}

/// Dosya yoksa yazar; varsa dokunmaz (güncelleme kullanıcının seçimini ezmesin).
pub fn create(p: &Prefs) -> io::Result<()> {
    let path = path();
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut f) => io::Write::write_all(&mut f, text(p).as_bytes()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_roundtrip() {
        assert_eq!(toml::from_str::<Prefs>("").unwrap(), Prefs::default());
        let off = Prefs {
            balloons: false,
            update_check: false,
            left_click: LeftClick::None,
        };
        assert_eq!(toml::from_str::<Prefs>(&text(&off)).unwrap(), off);
        for c in LeftClick::ALL {
            let p = Prefs {
                left_click: c,
                ..Prefs::default()
            };
            assert_eq!(toml::from_str::<Prefs>(&text(&p)).unwrap(), p);
        }
        // tek alan yazılmışsa diğeri varsayılan (açık) kalır
        assert!(
            toml::from_str::<Prefs>("balloons = false")
                .unwrap()
                .update_check
        );
    }
}
