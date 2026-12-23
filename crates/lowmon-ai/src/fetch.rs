//! Kullanım sorgusu: önce Claude Code OAuth (gerekirse yenileme), yedek claude.ai sessionKey.
use crate::api::{self, Snapshot};
use crate::creds;
use crate::text::{Msg, t};
use crate::win::{self, Http};
use crate::{Auth, Config, claude_dir};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Claude Code'un genel OAuth istemcisi; yenilediğimiz token ona verildi.
const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const TOKEN_HOSTS: [&str; 2] = ["platform.claude.com", "console.anthropic.com"];
const REFRESH_SKEW_MS: i64 = 5 * 60 * 1000;
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    OAuth,
    Web,
    /// OAuth dışı hesabın kendi sessionKey'i (`session-<org>.bin`, ADR-0052)
    Org,
}

pub fn now_ms() -> i64 {
    lowmon_core::time::now_ms() as i64
}

/// Diske yazılamamış yenilemeler: kimlik dosyası → (dosyada kalan refresh token, yeni kimlik). Eski token
/// sunucuda iptal oldu; yenisi kaybolursa kullanıcı oturumdan düşer.
/// Kilit yenileme boyunca tutulur: ayar değişince eski işçi ≤ 60 s yenisiyle birlikte çalışır (`Running::drop`),
/// ikisi aynı refresh token'ı göndermesin.
type Unsaved = BTreeMap<PathBuf, (String, creds::OAuth)>;
static UNSAVED: Mutex<Unsaved> = Mutex::new(Unsaved::new());

fn unsaved() -> MutexGuard<'static, Unsaved> {
    UNSAVED.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Fetcher {
    cfg: Config,
    session_file: PathBuf,
    http: Http,
    web: Option<Http>,
    org_id: String,
    /// Kimlik dosyası başına token'ın org'u, token'ın bitiş zamanıyla (token değişince yeniden sorulur)
    oauth_org: std::collections::HashMap<PathBuf, (i64, String)>,
    /// Kimlik dosyası → sunucunun reddettiği (`invalid_grant`) refresh token ve hatası: dosyadaki değişene dek denenmez
    dead: std::collections::HashMap<PathBuf, (String, String)>,
    log: fn(&str),
}

fn wide_header(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

impl Fetcher {
    pub fn new(cfg: Config, session_file: PathBuf, log: fn(&str)) -> Self {
        let ua = format!("LowMonitor/{}", env!("CARGO_PKG_VERSION"));
        Self {
            cfg,
            session_file,
            http: Http::new(&ua),
            web: None,
            org_id: String::new(),
            oauth_org: Default::default(),
            dead: Default::default(),
            log,
        }
    }

    fn l(&self, m: Msg) -> &'static str {
        t(self.cfg.language, m)
    }

    /// `account`: aktif org (ADR-0052); boş = varsayılan Claude Code girişi (eski davranış).
    pub fn fetch(&mut self, account: &str) -> Result<(Snapshot, Source), String> {
        if !account.is_empty() {
            return self.fetch_account(account);
        }
        let (mut oauth_err, mut web_err) = (String::new(), String::new());
        if self.cfg.auth != Auth::Session {
            match self.fetch_oauth(&claude_dir().join(".credentials.json"), true, "", "") {
                Ok(s) => return Ok((s, Source::OAuth)),
                Err(e) => oauth_err = e,
            }
        }
        if self.cfg.auth != Auth::OAuth {
            match self.fetch_session() {
                Ok(s) => return Ok((s, Source::Web)),
                Err(e) => web_err = e,
            }
        }
        let err = match (oauth_err.is_empty(), web_err.is_empty()) {
            (true, true) => self.l(Msg::NoCredentials).to_string(),
            (false, true) => oauth_err,
            (true, false) => web_err,
            (false, false) => format!("{oauth_err} | {web_err}"),
        };
        Err(err)
    }

    /// Aktif org'un Claude Code girişi: varsayılan + `%USERPROFILE%\.claude-*` (ADR-0052). Token'ın
    /// org'u `account` değilse kullanılmaz: yanlış hesabın verisi yerine hata.
    fn fetch_account(&mut self, account: &str) -> Result<(Snapshot, Source), String> {
        let mut errs = Vec::new();
        for (i, path) in crate::credential_files().iter().enumerate() {
            match self.fetch_oauth(path, i == 0, account, "") {
                Ok(s) => return Ok((s, if i == 0 { Source::OAuth } else { Source::Org })),
                Err(e) if !e.is_empty() => errs.push(e),
                Err(_) => {} // başka hesabın girişi
            }
        }
        errs.insert(0, self.l(Msg::OAuthNoLoginAccount).to_string());
        Err(errs.join(" | "))
    }

    /// Gösterilen hesap dışındaki girişler (ADR-0059), dosya sırasıyla: (etiket, sonuç). `skip`: gösterilen
    /// hesabın org'u; boşsa varsayılan giriş gösterilendir. `None` = gösterilen hesap (sorgulanmaz).
    pub fn fetch_others(&mut self, skip: &str) -> Vec<(String, Option<Result<Snapshot, String>>)> {
        let mut out = Vec::new();
        let default = claude_dir().join(".credentials.json");
        let orgs = crate::label_orgs();
        for (i, path) in crate::account_files().iter().enumerate() {
            let label = account_label(path);
            // İlk blok gösterilen: varsayılan giriş ya da (kopya düştüyse) aynı hesabın adlandırılmışı
            if i == 0 && skip.is_empty() {
                out.push((label, None));
                continue;
            }
            match self.fetch_oauth(path, *path == default, "", skip) {
                Err(e) if e.is_empty() => out.push((label, None)),
                // Gösterilen hesabın kopya girişi ölmüş (yenileme 400): veri çalışan girişten gelir
                Err(_) if orgs.get(&label).is_some_and(|o| o == skip) => out.push((label, None)),
                r => out.push((label, Some(r))),
            }
        }
        out
    }

    /// `primary`: varsayılan `~/.claude` girişi; CLI açıkken yenilenmez (CLI kendisi yeniler). Ek girişleri
    /// çalışan CLI kullanmaz, yenilenebilir. `account` dolu ve token'ın org'u farklıysa, ya da org `skip`
    /// ise boş hata.
    fn fetch_oauth(
        &mut self,
        path: &Path,
        primary: bool,
        account: &str,
        skip: &str,
    ) -> Result<Snapshot, String> {
        let mut c = self.load(path, &mut unsaved())?;
        let mut refreshed = false;
        // Çalışan CLI'nin altında refresh token döndürmek onu oturumdan düşürür; CLI zaten kendisi yeniler.
        // shortcut: ek girişi aynı anda bir CLI de kullanıyorsa yenileme onu oturumdan düşürebilir; nadir.
        let may_refresh = |c: &creds::OAuth, refreshed: bool, hint: &str, on: bool| {
            on && !c.refresh_token.is_empty() && !refreshed && !(primary && win::running(hint).cli)
        };
        let (hint, on) = (self.cfg.desktop_path_hint.clone(), self.cfg.oauth_refresh);
        if creds::needs_refresh(&c, now_ms(), REFRESH_SKEW_MS) {
            if !may_refresh(&c, refreshed, &hint, on) {
                return Err(self.l(Msg::OAuthExpired).into());
            }
            c = self.refresh(path, &c)?;
            refreshed = true;
        }
        if !account.is_empty() || !skip.is_empty() {
            let org = self.oauth_org(path, &c)?;
            if (!account.is_empty() && org != account) || org == skip {
                return Err(String::new());
            }
        }
        for _ in 0..2 {
            let mut h = wide_header(&format!(
                "Authorization: Bearer {}\r\nanthropic-beta: oauth-2025-04-20\r\nAccept: application/json",
                c.access_token
            ));
            let resp = self
                .http
                .request("GET", "api.anthropic.com", "/api/oauth/usage", &h, &[]);
            win::wipe(&mut h);
            let resp = resp.map_err(|e| format!("OAuth: {e}"))?;
            match resp.status {
                200 => {
                    return api::parse_usage(&resp.body)
                        .ok_or_else(|| format!("OAuth: {}", self.l(Msg::Unexpected)));
                }
                401 if may_refresh(&c, refreshed, &hint, on) => {
                    c = self.refresh(path, &c)?;
                    refreshed = true;
                }
                s => return Err(format!("OAuth: HTTP {s}")),
            }
        }
        Err(self.l(Msg::OAuthDenied).into())
    }

    /// Varsayılan girişin son öğrenilen org'u; bilinmiyorsa boş.
    pub fn known_oauth_org(&self) -> &str {
        self.oauth_org
            .get(&claude_dir().join(".credentials.json"))
            .map_or("", |(_, o)| o.as_str())
    }

    /// Token'ın org'u (`/api/oauth/profile`); aynı token için önbellekten.
    // shortcut: belgelenmemiş uç; kalkarsa org'lu (masaüstü) oturumlarda veri yok, tek hesaplı yol etkilenmez.
    fn oauth_org(&mut self, path: &Path, c: &creds::OAuth) -> Result<String, String> {
        if let Some((exp, org)) = self.oauth_org.get(path)
            && *exp == c.expires_at_ms
        {
            return Ok(org.clone());
        }
        let mut h = wide_header(&format!(
            "Authorization: Bearer {}\r\nanthropic-beta: oauth-2025-04-20\r\nAccept: application/json",
            c.access_token
        ));
        let resp = self
            .http
            .request("GET", "api.anthropic.com", "/api/oauth/profile", &h, &[]);
        win::wipe(&mut h);
        let resp = resp.map_err(|e| format!("OAuth: {e}"))?;
        if resp.status != 200 {
            return Err(format!("OAuth profile: HTTP {}", resp.status));
        }
        let org = api::profile_org(&resp.body)
            .ok_or_else(|| format!("OAuth profile: {}", self.l(Msg::Unexpected)))?;
        (self.log)(&format!(
            "ai: {} → org {}",
            path.parent()
                .and_then(|p| p.file_name())
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            &org[..org.len().min(8)]
        ));
        self.oauth_org
            .insert(path.to_path_buf(), (c.expires_at_ms, org.clone()));
        // ADR-0059: arayüz oturumları hesaba ayırırken org → giriş adı. Birleştirilir: kopya diye
        // sorgulanmayan girişin org'u silinmesin (`account_files`).
        let mut m = crate::label_orgs();
        for (p, (_, o)) in &self.oauth_org {
            m.insert(account_label(p), o.clone());
        }
        let labels: String = m.iter().map(|(l, o)| format!("{o}\t{l}\n")).collect();
        let _ = win::write_atomic(&crate::data_dir().join("accounts.txt"), labels.as_bytes());
        Ok(org)
    }

    /// Dosyadaki kimlik; yenilenip yazılamamışsa bellekteki yenisi (yazma yeniden denenir).
    fn load(&self, path: &Path, unsaved: &mut Unsaved) -> Result<creds::OAuth, String> {
        let Ok(mut text) = std::fs::read(path) else {
            return Err(self.l(Msg::OAuthNoLogin).into());
        };
        let parsed = creds::parse(&text);
        win::wipe(&mut text);
        let c = parsed.ok_or_else(|| self.l(Msg::OAuthCredRead).to_string())?;
        // Eşleşmiyorsa CLI yeniden giriş yapmış ya da kendisi yenilemiş: dosya geçerli
        match unsaved.remove(path) {
            Some((used, fresh)) if used == c.refresh_token => {
                if self.persist(path, &used, &fresh).is_err() {
                    unsaved.insert(path.into(), (used, fresh.clone()));
                }
                Ok(fresh)
            }
            _ => Ok(c),
        }
    }

    fn refresh(&mut self, path: &Path, current: &creds::OAuth) -> Result<creds::OAuth, String> {
        let mut unsaved = unsaved();
        let latest = self.load(path, &mut unsaved)?;
        if latest.access_token != current.access_token {
            return Ok(latest); // kilidi beklerken öbür işçi (ya da CLI) yeniledi
        }
        let prefix = self.l(Msg::RefreshPrefix);
        if let Some((token, e)) = self.dead.get(path)
            && *token == current.refresh_token
        {
            return Err(e.clone());
        }
        // Token tek kullanımlık: yanıt kaybolursa giriş de kaybolur, uzun beklenir
        let ua = format!("LowMonitor/{}", env!("CARGO_PKG_VERSION"));
        let http = Http::with_receive_timeout(&ua, 60_000);
        let mut body = creds::refresh_request(&current.refresh_token, CLIENT_ID).into_bytes();
        let headers = wide_header("Content-Type: application/json\r\nAccept: application/json");
        let mut last = self.l(Msg::Unreachable).to_string();
        for host in TOKEN_HOSTS {
            let resp = match http.request("POST", host, "/v1/oauth/token", &headers, &body) {
                Ok(r) => r,
                Err(e) => {
                    last = e;
                    if last.starts_with("WinHttpSendRequest") {
                        continue; // sunucuya ulaşılamadı
                    }
                    break; // gönderildi, yanıt gelmedi: token harcanmış olabilir
                }
            };
            if resp.status == 404 {
                last = "HTTP 404".into();
                continue; // eski host'u dene
            }
            win::wipe(&mut body);
            if resp.status != 200 {
                let e = format!("{prefix}HTTP {}", resp.status);
                // 400 invalid_grant: refresh token iptal → kullanıcı `claude` ile yeniden giriş yapmalı
                if resp.status == 400 && resp.body.windows(13).any(|w| w == b"invalid_grant") {
                    let dead = (current.refresh_token.clone(), e.clone());
                    self.dead.insert(path.into(), dead);
                }
                return Err(e);
            }
            let r = creds::parse_refresh(&resp.body)
                .ok_or_else(|| format!("{prefix}{}", self.l(Msg::Unexpected)))?;
            let fresh = creds::apply_refresh(current, &r, now_ms());
            // Önceki yenileme de yazılamadıysa dosyada hâlâ ondan öncekinin token'ı duruyor
            let used = unsaved
                .remove(path)
                .map_or_else(|| current.refresh_token.clone(), |(used, _)| used);
            if let Err(e) = self.persist(path, &used, &fresh) {
                (self.log)(&format!(
                    "ai: yenilenen kimlik yazılamadı, yeniden denenecek: {e}"
                ));
                unsaved.insert(path.into(), (used, fresh.clone()));
            }
            return Ok(fresh);
        }
        win::wipe(&mut body);
        Err(format!("{prefix}{last}"))
    }

    /// Claude Code yeni refresh token'la çalışmaya devam etsin diye dosyaya yazılır (üç alan, gerisi aynen).
    /// `used`: dosyada beklenen refresh token; başkası varsa dosyaya dokunulmaz (`Ok`).
    fn persist(&self, path: &Path, used: &str, fresh: &creds::OAuth) -> std::io::Result<()> {
        let mut latest = std::fs::read(path)?;
        if creds::parse(&latest).is_some_and(|d| d.refresh_token != used) {
            (self.log)("ai: kimlik dosyası yenileme sırasında değişti; dokunulmadı");
            win::wipe(&mut latest);
            return Ok(());
        }
        let mut backup = path.as_os_str().to_owned();
        backup.push(".lowmon-backup");
        let backup = PathBuf::from(backup);
        if !backup.exists() {
            let _ = std::fs::copy(path, &backup);
        }
        let r = match creds::patch(&latest, fresh) {
            Some(mut p) => {
                let r = win::write_atomic(path, &p);
                win::wipe(&mut p);
                r
            }
            None => Err(std::io::Error::other("alan yok")),
        };
        win::wipe(&mut latest);
        if r.is_ok() {
            (self.log)("ai: OAuth token yenilendi");
        }
        r
    }

    fn fetch_session(&mut self) -> Result<Snapshot, String> {
        let key = std::fs::read(&self.session_file)
            .ok()
            .and_then(|b| win::dpapi(&b, false));
        let Some(mut key) = key.filter(|k| !k.is_empty()) else {
            return Err(self.l(Msg::WebNoKey).into());
        };
        let mut h = wide_header(&format!(
            "Cookie: sessionKey={}\r\nAccept: application/json\r\nReferer: https://claude.ai/settings/usage",
            String::from_utf8_lossy(&key)
        ));
        win::wipe(&mut key);
        let r = self.fetch_session_with(&h);
        win::wipe(&mut h);
        r
    }

    fn fetch_session_with(&mut self, h: &[u16]) -> Result<Snapshot, String> {
        let lang = self.cfg.language;
        let web = self.web.get_or_insert_with(|| Http::new(BROWSER_UA));
        let fail = |s: u32| {
            let cf = if s == 403 {
                t(lang, Msg::CookieOrCloudflare)
            } else {
                ""
            };
            format!("Web: HTTP {s}{cf}")
        };
        if self.org_id.is_empty() {
            let r = web
                .request("GET", "claude.ai", "/api/organizations", h, &[])
                .map_err(|e| format!("Web: {e}"))?;
            if r.status != 200 {
                return Err(fail(r.status));
            }
            self.org_id =
                api::pick_chat_org(&r.body).ok_or_else(|| t(lang, Msg::WebNoOrg).to_string())?;
        }
        let path = format!("/api/organizations/{}/usage", self.org_id);
        let r = web
            .request("GET", "claude.ai", &path, h, &[])
            .map_err(|e| format!("Web: {e}"))?;
        if r.status != 200 {
            if r.status == 404 {
                self.org_id.clear(); // eski org: bir sonrakinde yeniden bul
            }
            return Err(fail(r.status));
        }
        api::parse_usage(&r.body).ok_or_else(|| format!("Web: {}", t(lang, Msg::Unexpected)))
    }
}

/// sessionKey'i DPAPI ile şifreleyip kaydeder (menü: "panodan kaydet", Faz 2).
/// Girişin kısa adı: `.claude` → "claude", `.claude-work` → "work".
pub fn account_label(path: &Path) -> String {
    let dir = path
        .parent()
        .and_then(|p| p.file_name())
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    dir.strip_prefix(".claude-")
        .or_else(|| dir.strip_prefix('.'))
        .unwrap_or(&dir)
        .to_string()
}

pub fn save_session_key(file: &std::path::Path, key: &str) -> std::io::Result<()> {
    let enc = win::dpapi(key.trim().as_bytes(), true).ok_or_else(std::io::Error::last_os_error)?;
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    win::write_atomic(file, &enc)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sunucunun reddettiği token yeniden gönderilmez.
    #[test]
    fn refresh_is_skipped_for_dead_token() {
        let dir = std::env::temp_dir().join(format!("lowmon-test-{}-dead", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".credentials.json");
        std::fs::write(
            &path,
            r#"{"claudeAiOauth":{"accessToken":"a","refreshToken":"r0","expiresAt":5}}"#,
        )
        .unwrap();
        let mut f = Fetcher::new(Config::default(), dir.join("session.bin"), |_| {});
        // Metin sunucununkinden farklı: istek gönderilseydi bu dönmezdi
        f.dead
            .insert(path.clone(), ("r0".into(), "saklanan".into()));
        let cur = f.load(&path, &mut Unsaved::new()).unwrap();
        assert_eq!(f.refresh(&path, &cur).unwrap_err(), "saklanan");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Yazılamayan yenileme kaybolmaz: bellekten kullanılır, yazılabilince dosyaya geçer; CLI yeniden giriş
    /// yaptıysa dosyadaki geçerlidir.
    #[test]
    fn unsaved_refresh_is_kept_and_written_later() {
        let dir = std::env::temp_dir().join(format!("lowmon-test-{}-unsaved", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".credentials.json");
        let doc = |access: &str, refresh: &str, exp: &str| {
            format!(
                r#"{{"claudeAiOauth":{{"accessToken":"{access}","refreshToken":"{refresh}"{exp}}}}}"#
            )
        };
        let f = Fetcher::new(Config::default(), dir.join("session.bin"), |_| {});
        let fresh = creds::OAuth {
            access_token: "a1".into(),
            refresh_token: "r1".into(),
            expires_at_ms: 9,
        };
        let held = || Unsaved::from([(path.clone(), ("r0".to_string(), fresh.clone()))]);

        // expiresAt alanı yok → yazılamaz
        std::fs::write(&path, doc("a0", "r0", "")).unwrap();
        let mut m = held();
        assert_eq!(f.load(&path, &mut m).unwrap(), fresh);
        assert_eq!(m, held());

        std::fs::write(&path, doc("a0", "r0", r#","expiresAt":5"#)).unwrap();
        assert_eq!(f.load(&path, &mut m).unwrap(), fresh);
        assert!(m.is_empty());
        assert_eq!(
            creds::parse(&std::fs::read(&path).unwrap()),
            Some(fresh.clone())
        );

        std::fs::write(&path, doc("a9", "r9", r#","expiresAt":5"#)).unwrap();
        let mut m = held();
        assert_eq!(f.load(&path, &mut m).unwrap().access_token, "a9");
        assert!(m.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn account_label() {
        let l = |p: &str| super::account_label(std::path::Path::new(p));
        assert_eq!(l(r"C:\Users\x\.claude\.credentials.json"), "claude");
        assert_eq!(l(r"C:\Users\x\.claude-work\.credentials.json"), "work");
    }
}
