//! `deck.toml`: okuma, ilk kurulum, LAN anahtarı.
use super::*;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct Config {
    /// Bu PC'nin LAN IP'si (telefonunki değil).
    pub bind: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub token: String,
    /// Telefondan uyku/kapat/yeniden başlat (ADR-0044). Yoksa açık.
    #[serde(default = "yes")]
    pub power: bool,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

fn yes() -> bool {
    true
}

fn appdata() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| ".".into())
}

/// `%APPDATA%\LowMonitor\deck.toml` (ADR-0031 §4), `net.toml` yanında.
pub fn config_path() -> PathBuf {
    appdata().join("LowMonitor").join("deck.toml")
}

/// LowDeck agent ayarı: yalnız ilk açılışta göç için okunur, silinmez (geri dönüş).
pub fn legacy_path() -> PathBuf {
    appdata().join("LowDeck").join("agent.cfg")
}

/// `agent.cfg` biçimi `key=value`; bind ve token yoksa `None`.
fn parse_legacy(text: &str) -> Option<Config> {
    let mut c = Config {
        bind: String::new(),
        port: DEFAULT_PORT,
        token: String::new(),
        power: true,
    };
    for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
        let v = v.trim().to_string();
        match k.trim() {
            "bind" => c.bind = v,
            "port" => c.port = v.parse().unwrap_or(DEFAULT_PORT),
            "token" => c.token = v,
            _ => {}
        }
    }
    (!c.bind.is_empty() && !c.token.is_empty()).then_some(c)
}

/// `deck.toml`'u okur (oluşturmaz): arayüz için, ayarı tray yazar.
pub fn load(path: &std::path::Path) -> std::io::Result<Config> {
    let bad = |e: String| std::io::Error::other(format!("{}: {e}", path.display()));
    let c: Config =
        toml::from_str(&std::fs::read_to_string(path)?).map_err(|e| bad(e.to_string()))?;
    if c.bind.is_empty() || c.token.is_empty() {
        return Err(bad("bind ve token zorunlu".into()));
    }
    Ok(c)
}

/// `deck.toml` varsa okur. Yoksa `legacy`'den (agent.cfg) taşır → telefon ayarı değişmez;
/// o da yoksa LAN IP'si + rastgele token ile oluşturur.
pub fn load_or_create(path: &std::path::Path, legacy: &std::path::Path) -> std::io::Result<Config> {
    if path.exists() {
        return load(path);
    }
    let old = std::fs::read_to_string(legacy)
        .ok()
        .and_then(|t| parse_legacy(&t));
    let migrated = old.is_some();
    let c = old.unwrap_or_else(|| Config {
        bind: lan_ip(),
        port: DEFAULT_PORT,
        token: random_token(),
        power: true,
    });
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    // {:?}: tırnak/ters bölü kaçışı TOML temel dizgesiyle uyumlu (IP ve hex token için yeterli).
    lowmon_core::fs::write_atomic(
        path,
        format!(
            "# bind: BU PC'nin LAN IP'si (telefonunki değil). Telefon ⚙ bu adres + port + token.\n\
             # Değişiklikten sonra tray → Telefon → Ayarı yeniden yükle.\n\
             # power: telefondan uyku / kapat / yeniden başlat (false = kapalı).\n\
             bind = {:?}\nport = {}\ntoken = {:?}\npower = {}\n",
            c.bind, c.port, c.token, c.power
        )
        .as_bytes(),
    )?;
    if migrated {
        log!("ayar taşındı: {} → {}", legacy.display(), path.display());
    } else {
        log!("ayar oluşturuldu: {}", path.display());
    }
    Ok(c)
}

/// Kurulumdaki telefon yanıtı (ADR-0058): kapalı → `bind = "127.0.0.1"` (yalnız loopback, keşif yok; PC
/// arayüzü çalışır), açık → LAN IP'si. Dosya zaten o durumdaysa dokunmaz (elle yazılmış `bind` kalır).
pub fn setup_lan(
    path: &std::path::Path,
    legacy: &std::path::Path,
    on: bool,
) -> std::io::Result<()> {
    if path.exists() && lan_enabled(path) == on {
        return Ok(());
    }
    set_lan(path, legacy, on)
}

/// `deck.toml`'da `bind`'i yazar (yorumlar korunur; dosya yoksa önce oluşturulur). `on` → bu PC'nin
/// LAN IP'si, değilse loopback. Etkisi için dinleyici yeniden yüklenmeli (`Running::reload`).
pub fn set_lan(path: &std::path::Path, legacy: &std::path::Path, on: bool) -> std::io::Result<()> {
    load_or_create(path, legacy)?;
    let bind = if on { lan_ip() } else { "127.0.0.1".into() };
    let text = std::fs::read_to_string(path)?;
    let mut out: Vec<String> = text
        .lines()
        .map(|l| {
            if l.trim_start().starts_with("bind") && l.contains('=') {
                format!("bind = {bind:?}")
            } else {
                l.to_string()
            }
        })
        .collect();
    out.push(String::new());
    lowmon_core::fs::write_atomic(path, out.join("\n").as_bytes())
}

/// Telefon sunucusu LAN'da dinliyor mu: `bind` loopback değilse. Dosya yok / okunamaz → açık (eski varsayılan).
pub fn lan_enabled(path: &std::path::Path) -> bool {
    load(path).map_or(true, |c| !c.bind.starts_with("127."))
}

/// shortcut: std RandomState (işletim sistemi rastgelesiyle tohumlanır) → 64 bit; eşleştirme gelince 256-bit CSPRNG.
fn random_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    format!("{:016x}", h.finish())
}
