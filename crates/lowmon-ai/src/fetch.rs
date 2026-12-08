//! Kullanım sorgusu: önce Claude Code OAuth (gerekirse yenileme), yedek claude.ai sessionKey.
use crate::api::{self, Snapshot};
use crate::creds;
use crate::text::{Msg, t};
use crate::win::{self, Http};
use crate::{Auth, Config, claude_dir};
use std::path::PathBuf;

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

pub struct Fetcher {
    cfg: Config,
    session_file: PathBuf,
    http: Http,
    web: Option<Http>,
    org_id: String,
    /// OAuth token'ının org'u, token'ın bitiş zamanıyla (token değişince yeniden sorulur)
    oauth_org: (i64, String),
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
            oauth_org: (0, String::new()),
            log,
        }
    }

    fn l(&self, m: Msg) -> &'static str {
        t(self.cfg.language, m)
    }

    /// `account`: aktif org (ADR-0052); boş = OAuth hesabı. OAuth yalnız token'ın org'u `account`
    /// ise kullanılır; değilse o org'un kendi sessionKey'i, o da yoksa hata (başka hesabın verisi değil).
    pub fn fetch(&mut self, account: &str) -> Result<(Snapshot, Source), String> {
        let (mut oauth_err, mut web_err) = (String::new(), String::new());
        if self.cfg.auth != Auth::Session {
            match self.fetch_oauth(account) {
                Ok(s) => return Ok((s, Source::OAuth)),
                Err(e) => oauth_err = e,
            }
        }
        if !account.is_empty() {
            // Hesabın kendi anahtarı yoksa eski `session.bin` (tek hesaplı kurulum bozulmasın). İkisinde de
            // org'a doğrudan sorulur: anahtar başka hesabınsa claude.ai reddeder, yanlış veri gelmez.
            let own = self
                .session_file
                .with_file_name(crate::session_file_name(account))
                .exists();
            match self.fetch_session(if own { account } else { "" }, account) {
                Ok(s) => return Ok((s, if own { Source::Org } else { Source::Web })),
                Err(e) => web_err = e,
            }
        } else if self.cfg.auth != Auth::OAuth {
            match self.fetch_session("", "") {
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

    fn fetch_oauth(&mut self, account: &str) -> Result<Snapshot, String> {
        let path = claude_dir().join(".credentials.json");
        let Ok(mut text) = std::fs::read(&path) else {
            return Err(self.l(Msg::OAuthNoLogin).into());
        };
        let parsed = creds::parse(&text);
        win::wipe(&mut text);
        let mut c = parsed.ok_or_else(|| self.l(Msg::OAuthCredRead).to_string())?;
        let mut refreshed = false;
        // Çalışan CLI'nin altında refresh token döndürmek onu oturumdan düşürür; CLI zaten kendisi yeniler.
        let may_refresh = |c: &creds::OAuth, refreshed: bool, hint: &str, on: bool| {
            on && !c.refresh_token.is_empty() && !refreshed && !win::running(hint).cli
        };
        let (hint, on) = (self.cfg.desktop_path_hint.clone(), self.cfg.oauth_refresh);
        if creds::needs_refresh(&c, now_ms(), REFRESH_SKEW_MS) {
            if !may_refresh(&c, refreshed, &hint, on) {
                return Err(self.l(Msg::OAuthExpired).into());
            }
            c = self.refresh(&c)?;
            refreshed = true;
        }
        // başka hesabın token'ı: hata metni boş (aktif hesabın sessionKey hatası görünsün)
        if !account.is_empty() && self.oauth_org(&c)? != account {
            return Err(String::new());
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
                    c = self.refresh(&c)?;
                    refreshed = true;
                }
                s => return Err(format!("OAuth: HTTP {s}")),
            }
        }
        Err(self.l(Msg::OAuthDenied).into())
    }

    /// Son öğrenilen OAuth hesabı org'u; bilinmiyorsa boş.
    pub fn known_oauth_org(&self) -> &str {
        &self.oauth_org.1
    }

    /// Token'ın org'u (`/api/oauth/profile`); aynı token için önbellekten.
    // shortcut: belgelenmemiş uç; kalkarsa OAuth hesabı bilinmez, org'lu oturumlar sessionKey'e düşer.
    fn oauth_org(&mut self, c: &creds::OAuth) -> Result<String, String> {
        if self.oauth_org.0 == c.expires_at_ms && !self.oauth_org.1.is_empty() {
            return Ok(self.oauth_org.1.clone());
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
            "ai: OAuth hesabı org {}",
            &org[..org.len().min(8)]
        ));
        self.oauth_org = (c.expires_at_ms, org.clone());
        Ok(org)
    }

    fn refresh(&self, current: &creds::OAuth) -> Result<creds::OAuth, String> {
        let mut body = creds::refresh_request(&current.refresh_token, CLIENT_ID).into_bytes();
        let headers = wide_header("Content-Type: application/json\r\nAccept: application/json");
        let mut last = self.l(Msg::Unreachable).to_string();
        let prefix = self.l(Msg::RefreshPrefix);
        for host in TOKEN_HOSTS {
            let resp = match self
                .http
                .request("POST", host, "/v1/oauth/token", &headers, &body)
            {
                Ok(r) => r,
                Err(e) => {
                    last = e;
                    continue;
                }
            };
            if resp.status == 404 || resp.status >= 500 {
                last = format!("HTTP {}", resp.status);
                continue; // eski host'u dene
            }
            win::wipe(&mut body);
            if resp.status != 200 {
                // 400 invalid_grant: refresh token iptal → kullanıcı `claude` ile yeniden giriş yapmalı
                return Err(format!("{prefix}HTTP {}", resp.status));
            }
            let r = creds::parse_refresh(&resp.body)
                .ok_or_else(|| format!("{prefix}{}", self.l(Msg::Unexpected)))?;
            let fresh = creds::apply_refresh(current, &r, now_ms());
            self.persist(current, &fresh);
            return Ok(fresh);
        }
        win::wipe(&mut body);
        Err(format!("{prefix}{last}"))
    }

    /// Claude Code yeni refresh token'la çalışmaya devam etsin diye dosyaya yazılır (üç alan, gerisi aynen).
    fn persist(&self, used: &creds::OAuth, fresh: &creds::OAuth) {
        let path = claude_dir().join(".credentials.json");
        let Ok(mut latest) = std::fs::read(&path) else {
            return;
        };
        if creds::parse(&latest).is_some_and(|d| d.refresh_token != used.refresh_token) {
            (self.log)("ai: kimlik dosyası yenileme sırasında değişti; dokunulmadı");
            win::wipe(&mut latest);
            return;
        }
        let mut backup = path.as_os_str().to_owned();
        backup.push(".lowmon-backup");
        let backup = PathBuf::from(backup);
        if !backup.exists() {
            let _ = std::fs::copy(&path, &backup);
        }
        match creds::patch(&latest, fresh) {
            Some(mut p) => {
                let r = win::write_atomic(&path, &p);
                win::wipe(&mut p);
                (self.log)(if r.is_ok() {
                    "ai: OAuth token yenilendi"
                } else {
                    "ai: yenilenen kimlik yazılamadı"
                });
            }
            None => (self.log)("ai: yenilenen kimlik yazılamadı (alan yok)"),
        }
        win::wipe(&mut latest);
    }

    /// Anahtar `session_file_name(file_org)`'dan. `org` boş: seçilen sohbet org'u; dolu: doğrudan o org.
    fn fetch_session(&mut self, file_org: &str, org: &str) -> Result<Snapshot, String> {
        let file = self
            .session_file
            .with_file_name(crate::session_file_name(file_org));
        let key = std::fs::read(&file)
            .ok()
            .and_then(|b| win::dpapi(&b, false));
        let Some(mut key) = key.filter(|k| !k.is_empty()) else {
            return Err(self
                .l(if org.is_empty() {
                    Msg::WebNoKey
                } else {
                    Msg::WebNoKeyAccount
                })
                .into());
        };
        let mut h = wide_header(&format!(
            "Cookie: sessionKey={}\r\nAccept: application/json\r\nReferer: https://claude.ai/settings/usage",
            String::from_utf8_lossy(&key)
        ));
        win::wipe(&mut key);
        let r = self.fetch_session_with(&h, org);
        win::wipe(&mut h);
        r
    }

    fn fetch_session_with(&mut self, h: &[u16], org: &str) -> Result<Snapshot, String> {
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
        if !org.is_empty() {
            let path = format!("/api/organizations/{org}/usage");
            let r = web
                .request("GET", "claude.ai", &path, h, &[])
                .map_err(|e| format!("Web: {e}"))?;
            if r.status != 200 {
                // Teşhis: anahtar geçerli ama bu org'un üyesi değilse "başka hesabın anahtarı"
                let list = web.request("GET", "claude.ai", "/api/organizations", h, &[]);
                if let Ok(l) = list
                    && l.status == 200
                {
                    let orgs = api::org_uuids(&l.body);
                    let short: Vec<&str> = orgs.iter().map(|o| &o[..o.len().min(8)]).collect();
                    (self.log)(&format!(
                        "ai: {org:.8} HTTP {}; anahtarın org'ları: {}",
                        r.status,
                        short.join(",")
                    ));
                    if !orgs.iter().any(|o| o == org) {
                        return Err(t(lang, Msg::WebKeyOtherAccount).into());
                    }
                }
                return Err(fail(r.status));
            }
            return api::parse_usage(&r.body)
                .ok_or_else(|| format!("Web: {}", t(lang, Msg::Unexpected)));
        }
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
pub fn save_session_key(file: &std::path::Path, key: &str) -> std::io::Result<()> {
    let enc = win::dpapi(key.trim().as_bytes(), true).ok_or_else(std::io::Error::last_os_error)?;
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    win::write_atomic(file, &enc)
}
