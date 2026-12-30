//! `lowmon-ai`: Claude abonelik kullanımı (5 sa oturum + hafta), tray içinde (ADR-0032).
//! ai-usage-bar (C++) portu. Sorgu yalnız Claude Desktop, Claude Code CLI ya da VS Code
//! çalışırken yapılır; hepsi kapalıyken ağ isteği yok, son değer "eski" işaretli kalır.
//! Rapor / token dökümü (`breakdown`, `report`) `lowmon-ui` AI sekmesinde gösterilir (Faz 5).
pub mod activity;
pub mod antigravity;
pub mod api;
pub mod breakdown;
pub mod codex;
pub mod creds;
#[cfg(windows)]
pub mod fetch;
pub mod hooks;
pub mod json;
pub mod ledger;
pub mod report;
pub mod text;
pub mod usage;
#[cfg(windows)]
pub mod win;

use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Auth {
    /// OAuth, olmazsa sessionKey
    #[default]
    Auto,
    OAuth,
    Session,
}

/// `%APPDATA%\LowMonitor\ai.toml`. Yoksa varsayılanlar (dosyayı Faz 2'de tray oluşturur / taşır).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub language: text::Lang,
    /// Sorgu aralığı, ≥ 30 s
    pub refresh_sec: u64,
    pub auth: Auth,
    /// Süresi dolan Claude Code token'ını yenile (yalnız CLI kapalıyken)
    pub oauth_refresh: bool,
    /// Standart dışı Claude Desktop kurulum klasörünün bir parçası
    pub desktop_path_hint: String,
    /// Her başarılı sorguyu `usage-YYYY-MM.csv`'ye yaz
    pub csv_log: bool,
    /// Rapor için çözümlenen en yeni oturum dökümü sayısı (1..200)
    pub report_sessions: usize,
    /// Bulut oturum özetleri (`*_usage.json`); boş = Belgeler\Claude-Logs
    pub summary_dir: String,
    /// ≥ 2 Claude Code girişinin hepsini göster (ADR-0059); kapalıyken yalnız aktif hesap sorgulanır
    pub all_accounts: bool,
    /// Giriş adı → görünen ad (`[account_names] work = "İş"`); yoksa giriş adı
    pub account_names: std::collections::HashMap<String, String>,
    pub colors: usage::Colors,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: text::Lang::Tr,
            refresh_sec: 180,
            auth: Auth::Auto,
            oauth_refresh: true,
            desktop_path_hint: String::new(),
            csv_log: true,
            report_sessions: 30,
            summary_dir: String::new(),
            all_accounts: false,
            account_names: Default::default(),
            colors: usage::Colors::default(),
        }
    }
}

impl Config {
    pub fn parse(s: &str) -> Result<Self, String> {
        let mut c: Self = toml::from_str(s).map_err(|e| e.to_string())?;
        c.refresh_sec = c.refresh_sec.max(30);
        c.report_sessions = c.report_sessions.clamp(1, 200);
        Ok(c)
    }

    /// Dosya yoksa varsayılan; bozuksa hata (sessizce varsayılana dönmez).
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(s) => Self::parse(&s).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }
}

fn env_dir(var: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join("LowMonitor")
}

/// `%APPDATA%\LowMonitor\ai.toml`
pub fn config_path() -> PathBuf {
    env_dir("APPDATA").join("ai.toml")
}

/// `%LOCALAPPDATA%\LowMonitor\ai` (CSV, `session.bin`)
pub fn data_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").join("ai")
}

/// Claude Code kimlik dosyaları (ADR-0052): önce varsayılan (`claude_dir`), sonra ek girişler
/// `%USERPROFILE%\.claude-<ad>\.credentials.json` (ör. `CLAUDE_CONFIG_DIR=...\.claude-work claude` ile).
pub fn credential_files() -> Vec<PathBuf> {
    in_claude_dirs(&home(), claude_dir().join(".credentials.json"))
}

/// Ajanların ayar klasörleri (var olmayanlar da): tray bunlara erişebiliyor mu diye bakar.
pub fn agent_dirs() -> Vec<PathBuf> {
    let up = |p: PathBuf| p.parent().map(PathBuf::from).unwrap_or_default();
    let mut v = vec![
        claude_dir(),
        codex::home_dir(),
        up(hooks::ag_config_path()),
        up(hooks::oc_plugin_path()),
    ];
    let extra = std::fs::read_dir(home()).into_iter().flatten().flatten();
    v.extend(
        extra
            .filter(|e| e.file_name().to_string_lossy().starts_with(".claude-"))
            .map(|e| e.path()),
    );
    v
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").unwrap_or_default().into()
}

/// Claude Code ayar dosyaları. `installing`: yalnız giriş yapılmış klasörler (başka araçların `.claude-*`
/// klasörüne hook yazılmaz); değilse hepsi (çıkış yapılmış hesapta da eski girdi silinsin).
pub fn settings_files(installing: bool) -> Vec<PathBuf> {
    if installing {
        let logins = credential_files().into_iter();
        logins.map(|p| p.with_file_name("settings.json")).collect()
    } else {
        in_claude_dirs(&home(), claude_dir().join("settings.json"))
    }
}

/// `first` (olmasa da) ve `home\.claude-*` klasörlerinde var olan aynı adlı dosyalar.
fn in_claude_dirs(home: &std::path::Path, first: PathBuf) -> Vec<PathBuf> {
    let mut extra: Vec<PathBuf> = std::fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(".claude-"))
        .map(|e| e.path().join(first.file_name().unwrap_or_default()))
        .filter(|p| p.is_file() && *p != first)
        .collect();
    extra.sort();
    extra.insert(0, first);
    extra
}

/// Gösterilen hesaplar (ADR-0059): `credential_files`, aynı hesaba giden girişlerden yalnız biri
/// (kullanıcı, 2026-12-13). Sorgu kaynağı değişmesin diye `fetch_account` ham listeyi kullanır.
// shortcut: org'lar işçinin önbelleğinden (`accounts.txt`); yeni eklenen kopya ilk sorgudan sonra düşer,
// varsayılan giriş sonradan başka hesaba geçerse `accounts.txt` silinene dek gizli kalır.
pub fn account_files() -> Vec<PathBuf> {
    dedupe_accounts(credential_files(), &label_orgs())
}

/// Aynı org'lu girişlerden adlandırılmış olan (ilk görülen) kalır; org'u bilinmeyen kalır.
fn dedupe_accounts(
    files: Vec<PathBuf>,
    orgs: &std::collections::BTreeMap<String, String>,
) -> Vec<PathBuf> {
    let Some((first, mut extra)) = files.split_first().map(|(f, e)| (f.clone(), e.to_vec())) else {
        return files;
    };
    let org = |p: &PathBuf| orgs.get(&fetch::account_label(p)).cloned();
    let mut seen = Vec::new();
    extra.retain(|p| match org(p) {
        Some(o) if seen.contains(&o) => false,
        Some(o) => {
            seen.push(o);
            true
        }
        None => true,
    });
    if !org(&first).is_some_and(|o| seen.contains(&o)) {
        extra.insert(0, first);
    }
    extra
}

fn accounts_file() -> PathBuf {
    data_dir().join("accounts.txt")
}

/// Giriş adı → org (`accounts.txt`: `org\tad` satırları).
pub(crate) fn label_orgs() -> std::collections::BTreeMap<String, String> {
    std::fs::read_to_string(accounts_file())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(o, l)| (l.to_string(), o.to_string()))
        .collect()
}

/// Org → giriş adı; aynı org'un birden çok girişi varsa varsayılan dışındaki (gösterilen blok o).
fn org_labels_from(text: &str, default: &str) -> std::collections::HashMap<String, String> {
    let mut m = std::collections::HashMap::new();
    for (o, l) in text.lines().filter_map(|l| l.split_once('\t')) {
        if m.get(o).is_none_or(|old: &String| old == default) {
            m.insert(o.to_string(), l.to_string());
        }
    }
    m
}

fn default_label() -> String {
    fetch::account_label(&claude_dir().join(".credentials.json"))
}

/// CSV adının org eki (ADR-0052). Varsayılan girişin hesabı başka bir girişten okunsa da eksiz dosyaya
/// yazılır: rapor yalnız onu okur.
fn csv_org<'a>(account: &'a str, extra_login: bool, default_org: Option<&String>) -> &'a str {
    if extra_login && default_org.is_none_or(|o| o != account) {
        account
    } else {
        ""
    }
}

/// Oturum → org eşlemesi (ADR-0059): tray hook olaylarından yazar, arayüz okur.
pub fn session_org_file() -> PathBuf {
    data_dir().join("session-org.txt")
}

/// Oturum kimliği → hesap adı (ADR-0059). Org'suz oturum (terminal CLI) varsayılan girişin; adı
/// bilinmeyen org'un oturumu listede yok.
pub fn session_accounts() -> std::collections::HashMap<String, String> {
    let read = |p: PathBuf| std::fs::read_to_string(p).unwrap_or_default();
    // Org'suz oturum ilk girişin (varsayılan aynı hesabın kopyasıysa adlandırılmış olan)
    let first = account_files()
        .first()
        .map(|p| fetch::account_label(p))
        .unwrap_or_default();
    session_accounts_from(
        &read(session_org_file()),
        &org_labels_from(&read(accounts_file()), &default_label()),
        &first,
    )
}

/// Org → giriş adı (`accounts.txt`, işçi öğrendikçe yazar).
pub fn org_labels() -> std::collections::HashMap<String, String> {
    org_labels_from(
        &std::fs::read_to_string(accounts_file()).unwrap_or_default(),
        &default_label(),
    )
}

impl Config {
    /// Görünen hesap adı: `account_names`'te varsa o, yoksa giriş adı.
    pub fn account_name<'a>(&'a self, label: &'a str) -> &'a str {
        self.account_names
            .get(label)
            .map(String::as_str)
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(label)
    }
}

/// Oturum → org (`session-org.txt`). Hook org'u yalnız pencere olaylarında yollar: org'suz satır
/// bilinen org'u silmez.
pub fn session_orgs() -> std::collections::HashMap<String, String> {
    session_orgs_from(&std::fs::read_to_string(session_org_file()).unwrap_or_default())
}

fn session_orgs_from(text: &str) -> std::collections::HashMap<String, String> {
    let mut m = std::collections::HashMap::new();
    for (s, org) in text.lines().filter_map(|l| l.split_once('\t')) {
        if !org.is_empty() || !m.contains_key(s) {
            m.insert(s.to_string(), org.to_string());
        }
    }
    m
}

fn session_accounts_from(
    sessions: &str,
    labels: &std::collections::HashMap<String, String>,
    default: &str,
) -> std::collections::HashMap<String, String> {
    session_orgs_from(sessions)
        .iter()
        .filter_map(|(s, org)| {
            let label = if org.is_empty() {
                default
            } else {
                labels.get(org)?.as_str()
            };
            Some((s.to_string(), label.to_string()))
        })
        .collect()
}

/// Son aktif hesap (`account.txt`, ADR-0052): tray yeniden açılınca ilk olaya dek yanlış hesap görünmesin.
fn account_file() -> PathBuf {
    data_dir().join("account.txt")
}

/// Rapor girdilerinin yerleri (`ai.toml` `summary_dir` boşsa Belgeler\Claude-Logs).
pub fn report_paths(cfg: &Config) -> report::Paths {
    #[cfg(windows)]
    let docs = win::documents_dir();
    #[cfg(not(windows))]
    let docs: Option<PathBuf> = None;
    report::Paths {
        data_dir: data_dir(),
        claude_dir: claude_dir(),
        summary_dir: if cfg.summary_dir.is_empty() {
            docs.unwrap_or_default().join("Claude-Logs")
        } else {
            PathBuf::from(&cfg.summary_dir)
        },
    }
}

/// `CLAUDE_CONFIG_DIR` ya da `%USERPROFILE%\.claude`.
pub fn claude_dir() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".claude")
        })
}

/// Son durum; tray / taskbar / deck okur.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub snapshot: Option<api::Snapshot>,
    /// Son başarılı sorgu (Unix s); 0 = hiç
    pub fetched_at: i64,
    /// "OAuth" | "Web" | "Codex" | Antigravity kaynağı
    pub source: &'static str,
    /// Son sorgu hatası; boş = başarılı. Sır içermez.
    pub error: String,
    /// Claude/VS Code çalışıyor → sorgu açık
    pub active: bool,
    /// ≥ 2 Claude Code girişi varsa hepsi, dosya sırasıyla (ADR-0059); gösterilen hesap da içinde.
    /// Tek girişte boş.
    pub accounts: Vec<Account>,
}

/// Bir Claude Code girişinin son durumu (ADR-0059).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    /// `.claude` → "claude", `.claude-work` → "work"
    pub label: String,
    pub snapshot: Option<api::Snapshot>,
    pub fetched_at: i64,
    /// Son sorgu hatası; boş = başarılı
    pub error: String,
}

impl State {
    /// Sayısal tüketiciler için: Codex'te ↻ yeni bir %0 ölçümü değildir.
    pub fn measured(&self, now: i64) -> Option<api::Snapshot> {
        let mut s = self.snapshot?;
        if self.source == "Codex" {
            for w in [&mut s.five_hour, &mut s.seven_day] {
                if w.is_some_and(|w| w.resets_at.is_some_and(|r| r <= now)) {
                    *w = None;
                }
            }
        }
        Some(s)
    }

    /// Veri eski: son sorgu hatalı, sorgu kapalı ya da 2 aralıktan eski (abs: saat geri alınabilir).
    pub fn stale(&self, now: i64, refresh_sec: u64) -> bool {
        if self.source == "Codex" {
            let Some(s) = self.measured(now) else {
                return true;
            };
            return now - self.fetched_at > 3600 && s.five_hour.is_none();
        }
        !self.error.is_empty()
            || !self.active
            || (now - self.fetched_at).abs() > 2 * refresh_sec as i64
    }
}

#[cfg(windows)]
pub use worker::{Running, start};

#[cfg(windows)]
mod worker {
    use super::*;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    #[derive(Default)]
    struct Shared {
        state: State,
        /// Aktif org (ADR-0052); boş = OAuth hesabı
        account: String,
        wake: bool,
        stop: bool,
    }

    pub struct Running {
        inner: Arc<(Mutex<Shared>, Condvar)>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Running {
        pub fn state(&self) -> State {
            self.inner
                .0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .state
                .clone()
        }

        /// Beklemeyi keser, hemen sorgular (Claude kapalı olsa da).
        pub fn refresh_now(&self) {
            let (m, cv) = &*self.inner;
            m.lock().unwrap_or_else(|e| e.into_inner()).wake = true;
            cv.notify_one();
        }

        /// Aktif hesabı değiştirir (boş = OAuth hesabı); değiştiyse hemen sorgular.
        /// Biçimi bozuk org yok sayılır (dosya adına ve URL'ye girer).
        pub fn set_account(&self, org: &str) {
            if !org.is_empty() && !activity::valid_org(org) {
                return;
            }
            let (m, cv) = &*self.inner;
            let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
            if g.account != org {
                g.account = org.to_string();
                let _ = std::fs::create_dir_all(data_dir());
                let _ = std::fs::write(account_file(), org);
                g.wake = true;
                cv.notify_one();
            }
        }

        /// Aktif org; boş = OAuth hesabı.
        pub fn account(&self) -> String {
            self.inner
                .0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .account
                .clone()
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            let (m, cv) = &*self.inner;
            m.lock().unwrap_or_else(|e| e.into_inner()).stop = true;
            cv.notify_one();
            // WinHTTP zaman aşımı ≤ 15 s; çıkışta beklemeyelim.
            drop(self.thread.take());
        }
    }

    /// İşçi thread'i başlatır. `on_change` durum değişince (işçi thread'inden) çağrılır.
    pub fn start(cfg: Config, on_change: Box<dyn Fn(&State) + Send>, log: fn(&str)) -> Running {
        let account = std::fs::read_to_string(account_file())
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let shared = Shared {
            account: if activity::valid_org(&account) {
                account
            } else {
                String::new()
            },
            ..Default::default()
        };
        let inner = Arc::new((Mutex::new(shared), Condvar::new()));
        let i2 = inner.clone();
        let thread = std::thread::Builder::new()
            .name("lowmon-ai".into())
            .stack_size(256 * 1024)
            .spawn(move || run(cfg, &i2, &*on_change, log))
            .ok();
        Running { inner, thread }
    }

    fn run(
        cfg: Config,
        inner: &(Mutex<Shared>, Condvar),
        on_change: &dyn Fn(&State),
        log: fn(&str),
    ) {
        let dir = data_dir();
        let mut f = fetch::Fetcher::new(cfg.clone(), dir.join("session.bin"), log);
        let mut forced = false;
        // ADR-0052: hesap başına son durum; geçişte o hesabın son değeri görünür (gri boşluk yok)
        let mut account = String::new();
        let mut cache: std::collections::HashMap<String, State> = Default::default();
        loop {
            let r = win::running(&cfg.desktop_path_hint);
            let active = r.desktop || r.cli || r.vscode;
            let (mut next, acc) = {
                let g = inner.0.lock().unwrap_or_else(|e| e.into_inner());
                (g.state.clone(), g.account.clone())
            };
            if acc != account {
                // ilk turda kalıcı hesaba geçiş de buradan
                let prev = std::mem::replace(&mut account, acc);
                // OAuth hesabının kendisine geçiş (tek hesaplı kurulum): son değer korunur
                let same = (prev.is_empty() && account == f.known_oauth_org())
                    || (account.is_empty() && prev == f.known_oauth_org());
                if same {
                    cache.insert(prev, next.clone());
                } else {
                    cache.insert(prev, next);
                    next = cache.remove(&account).unwrap_or_default();
                }
                log(&format!(
                    "ai: aktif hesap {}",
                    if account.is_empty() {
                        "OAuth"
                    } else {
                        &account[..8]
                    }
                ));
            }
            next.active = active;
            if active || forced {
                let now = fetch::now_ms() / 1000;
                match f.fetch(&account) {
                    Ok((snap, src)) => {
                        next.snapshot = Some(snap);
                        next.fetched_at = now;
                        next.source = if src == fetch::Source::Web {
                            "Web"
                        } else {
                            "OAuth"
                        };
                        next.error.clear();
                        let org = crate::csv_org(
                            &account,
                            src == fetch::Source::Org,
                            crate::label_orgs().get(&crate::default_label()),
                        );
                        if cfg.csv_log
                            && let Err(e) = usage::append_csv(&dir, now, &snap, org)
                        {
                            log(&format!("ai: CSV yazılamadı: {e}"));
                        }
                    }
                    Err(e) => {
                        if next.error != e {
                            log(&format!("ai: sorgu başarısız: {e}"));
                        }
                        next.error = e;
                    }
                }
            }
            // ADR-0059: diğer girişler de (gösterilen hesap yeniden sorgulanmaz)
            if (active || forced) && cfg.all_accounts && account_files().len() >= 2 {
                let now = fetch::now_ms() / 1000;
                let prev = std::mem::take(&mut next.accounts);
                for (label, r) in f.fetch_others(&account) {
                    let mut a = prev
                        .iter()
                        .find(|a| a.label == label)
                        .cloned()
                        .unwrap_or_else(|| Account {
                            label: label.clone(),
                            ..Default::default()
                        });
                    match r {
                        None => {
                            a.snapshot = next.snapshot;
                            a.fetched_at = next.fetched_at;
                            a.error = next.error.clone();
                        }
                        Some(Ok(snap)) => {
                            a.snapshot = Some(snap);
                            a.fetched_at = now;
                            a.error.clear();
                        }
                        Some(Err(e)) => {
                            if a.error != e {
                                log(&format!("ai: {label} sorgusu başarısız: {e}"));
                            }
                            a.error = e;
                        }
                    }
                    next.accounts.push(a);
                }
            }
            let mut g = inner.0.lock().unwrap_or_else(|e| e.into_inner());
            if g.state != next {
                g.state = next;
                let s = g.state.clone();
                drop(g);
                on_change(&s);
                g = inner.0.lock().unwrap_or_else(|e| e.into_inner());
            }
            let (g2, _) = inner
                .1
                .wait_timeout_while(g, Duration::from_secs(cfg.refresh_sec), |s| {
                    !s.wake && !s.stop
                })
                .unwrap_or_else(|e| e.into_inner());
            g = g2;
            if g.stop {
                return;
            }
            forced = std::mem::take(&mut g.wake);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_org_keeps_default_account_in_main_file() {
        let def = "a".to_string();
        assert_eq!(csv_org("a", true, Some(&def)), "");
        assert_eq!(csv_org("b", true, Some(&def)), "b");
        assert_eq!(csv_org("b", true, None), "b");
        assert_eq!(csv_org("b", false, Some(&def)), "");
    }

    /// Yalnız `.claude-*` klasörlerinde gerçekten var olan dosya; giriş dosyası olmayan klasör (başka araç,
    /// ör. `.claude-mem`) kimlik listesine, dolayısıyla hook kurulumuna girmez.
    #[test]
    fn claude_dirs_need_the_file() {
        let home = std::env::temp_dir().join(format!("lowmon-test-{}-home", std::process::id()));
        for f in [
            ".claude-work/.credentials.json",
            ".claude-work/settings.json",
            ".claude-mem/settings.json",
            "other/settings.json",
        ] {
            let p = home.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "{}").unwrap();
        }
        let first = |name: &str| home.join(".claude").join(name);
        let of = |name: &str| in_claude_dirs(&home, first(name));
        let (cred, set) = (".credentials.json", "settings.json");
        assert_eq!(
            of(cred),
            [first(cred), home.join(".claude-work").join(cred)]
        );
        let extra = [".claude-mem", ".claude-work"].map(|d| home.join(d).join(set));
        assert_eq!(of(set), [&[first(set)], &extra[..]].concat());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn config() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
        let c =
            Config::parse("language = \"en\"\nrefresh_sec = 5\n[colors]\nmode = \"threshold\"\n")
                .unwrap();
        assert_eq!(c.language, text::Lang::En);
        assert_eq!(c.refresh_sec, 30);
        assert_eq!(c.colors.mode, usage::ColorMode::Threshold);
        assert_eq!(c.colors.crit_pct, 90.0);
        assert!(Config::parse("bogus = 1").is_err());
    }

    #[test]
    fn session_accounts_map() {
        let labels = org_labels_from("org2\twork\n", "claude");
        let m = session_accounts_from(
            "a\t\nb\torg2\nc\torg9\nd\t\nd\torg2\nb\t\n",
            &labels,
            "claude",
        );
        assert_eq!(m["a"], "claude");
        assert_eq!(m["b"], "work"); // sonraki org'suz satır silmez
        assert_eq!(m["d"], "work"); // sonradan öğrenilen org geçerli
        assert!(!m.contains_key("c"));
    }

    #[test]
    fn duplicate_login_dropped_named_kept() {
        let p = |d: &str| PathBuf::from(format!("u/{d}/.credentials.json"));
        let files = vec![p(".claude"), p(".claude-personal"), p(".claude-work")];
        let orgs = |v: &[(&str, &str)]| {
            v.iter()
                .map(|(l, o)| (l.to_string(), o.to_string()))
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        let dup = orgs(&[("claude", "o1"), ("personal", "o1"), ("work", "o2")]);
        assert_eq!(
            dedupe_accounts(files.clone(), &dup),
            vec![p(".claude-personal"), p(".claude-work")]
        );
        let uniq = orgs(&[("claude", "o0"), ("personal", "o1"), ("work", "o2")]);
        assert_eq!(dedupe_accounts(files.clone(), &uniq), files);
        assert_eq!(dedupe_accounts(files.clone(), &orgs(&[])), files);
    }

    #[test]
    fn duplicate_org_prefers_named_entry() {
        for text in ["o1\tclaude\no1\tpersonal\n", "o1\tpersonal\no1\tclaude\n"] {
            assert_eq!(org_labels_from(text, "claude")["o1"], "personal");
        }
    }

    #[test]
    fn stale() {
        let mut s = State {
            fetched_at: 1000,
            active: true,
            ..Default::default()
        };
        assert!(!s.stale(1300, 180));
        assert!(s.stale(1400, 180));
        s.error = "x".into();
        assert!(s.stale(1001, 180));
    }
}
