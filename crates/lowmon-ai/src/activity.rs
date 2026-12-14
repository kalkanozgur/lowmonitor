//! Claude Code etkinlik durumu (ADR-0034, ADR-0051): hook olayları → "çalışıyor / bekliyor / hata / bitti".
//! Saf kod: hook JSON'undan yalnız `hook_event_name`, `session_id`, `tool_name`, `project`, `detail` okunur
//! (`lowmon-hook` güvenli özeti, ADR-0034 eki); komut, tam yol, ileti metni hook'tan hiç gelmez. Zamanlayıcı / G/Ç yok; çağıran (`lowmon-tray`) olay
//! geldikçe `apply`, mevcut 30 s'lik turunda `prune` çağırır. Claude kapalıyken olay gelmez → iş yok.
use crate::json;
use crate::text::{Lang, pick};

/// Bu kadar olay gelmeyen "çalışıyor" oturum bayattır (çökme / kill).
const WORKING_STALE_SEC: i64 = 10 * 60;
/// "Bekliyor" daha uzun yaşar (kullanıcı uzaklaşmış olabilir) ama sonsuza dek değil.
const WAITING_STALE_SEC: i64 = 60 * 60;
const MAX_SESSIONS: usize = 16;
const LABEL_MAX: usize = 24;
/// Balonun ayrıntı satırı en fazla bu kadar karakter.
const DETAIL_MAX: usize = 32;

/// Öncelik sırası: küçük olan önce gösterilir (ADR-0051: bekliyor > hata > çalışıyor > bitti).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Waiting,
    Error,
    Working,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Label {
    Thinking,
    /// Kısaltılmış araç adı ("Bash", "Edit", MCP'de son parça)
    Tool(String),
    Question,
    Input,
    Done,
    /// API hatası (`StopFailure`); ayrıntı satırı hata türü
    ApiError,
    /// Araç hatası (`PostToolUseFailure`): kısaltılmış araç adı
    ToolFailed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hook {
    UserPromptSubmit,
    PreToolUse,
    PostToolUse,
    /// Araç hatası; kullanıcının kestiği çağrı (`is_interrupt`) `Stop` sayılır
    PostToolUseFailure,
    Notification,
    Stop,
    /// Tur API hatasıyla bitti (`Stop` yerine gelir)
    StopFailure,
    SessionEnd,
}

/// Etkinlik kaynağı (ADR-0034 Claude Code, ADR-0066 Antigravity).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Claude,
    Antigravity,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub source: Source,
    pub session: String,
    pub hook: Hook,
    /// `PreToolUse` / `PostToolUse` için araç adı; diğerlerinde boş
    pub tool: String,
    /// Proje klasörünün adı (`cwd` son parçası); yoksa boş
    pub project: String,
    /// Güvenli özet (Bash açıklaması, dosya adı, desen); yoksa boş
    pub detail: String,
    /// Oturumun üst düzey penceresi (HWND; `lowmon-hook` tur başı / sonu ve bekleme olaylarında yollar); yoksa 0
    pub window: usize,
    /// Claude masaüstü oturum kimliği (`local_…`, ADR-0051 eki); yoksa boş
    pub host: String,
    /// Oturumun Claude org UUID'si (ADR-0052; `CLAUDE_CODE_ORGANIZATION_UUID`); yoksa boş
    pub org: String,
}

/// Org UUID biçimi (`lowmon-hook` ile aynı): dosya adına ve URL yoluna girer.
pub fn valid_org(v: &str) -> bool {
    v.len() == 36
        && v.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// Masaüstü oturum kimliği biçimi: `local_` + en çok 64 `[A-Za-z0-9-]` (`lowmon-hook` ile aynı).
fn valid_host(v: &str) -> bool {
    v.strip_prefix("local_").is_some_and(|r| {
        (1..=64).contains(&r.len()) && r.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    })
}

/// Hook'un stdin JSON'u. Bilinmeyen olay ya da `session_id` yoksa `None` (yok sayılır).
pub fn parse_hook(doc: &[u8]) -> Option<Event> {
    let root = json::root(doc).filter(|&r| json::is_object(doc, r))?;
    let field = |k| json::member(doc, root, k).and_then(|v| json::as_string(doc, v));
    let hook = match field("hook_event_name")?.as_str() {
        "UserPromptSubmit" => Hook::UserPromptSubmit,
        "PreToolUse" => Hook::PreToolUse,
        "PostToolUse" => Hook::PostToolUse,
        "PostToolUseFailure" if field("interrupt").is_some() => Hook::Stop,
        "PostToolUseFailure" => Hook::PostToolUseFailure,
        "Notification" => Hook::Notification,
        "Stop" => Hook::Stop,
        "StopFailure" => Hook::StopFailure,
        "SessionEnd" => Hook::SessionEnd,
        _ => return None,
    };
    let source = match field("source").as_deref() {
        Some("antigravity") => Source::Antigravity,
        _ => Source::Claude,
    };
    Some(Event {
        source,
        session: field("session_id").filter(|s| !s.is_empty())?,
        hook,
        tool: field("tool_name").unwrap_or_default(),
        project: field("project").unwrap_or_default(),
        detail: field("detail")
            .map(|d| cut(&d, DETAIL_MAX))
            .unwrap_or_default(),
        window: field("hwnd").and_then(|w| w.parse().ok()).unwrap_or(0),
        // WM_COPYDATA'yı her süreç yollayabilir: URL'ye girmeden önce biçim yeniden denetlenir
        host: field("host").filter(|h| valid_host(h)).unwrap_or_default(),
        org: field("org").filter(|o| valid_org(o)).unwrap_or_default(),
    })
}

/// `max` karakterden uzunsa `…` ile keser; satır sonu boşluğa döner (balon satırı bölünmesin).
fn cut(s: &str, max: usize) -> String {
    let s = s.replace(['\n', '\r'], " ");
    if s.chars().count() > max {
        s.chars().take(max - 1).chain(['…']).collect()
    } else {
        s
    }
}

/// Proje adının ilk 2 kelimesi: `lowmonitor-event-notification-3dcb4a` → `lowmonitor-event`.
fn short_project(p: &str) -> &str {
    match p.match_indices(['-', '_', ' ', '.']).nth(1) {
        Some((i, _)) => &p[..i],
        None => p,
    }
}

/// "mcp__sunucu__arac" → "arac"; uzun adlar `LABEL_MAX` karakterde kesilir.
pub fn tool_label(name: &str) -> String {
    cut(name.rsplit("__").next().unwrap_or(name), LABEL_MAX)
}

/// Balon metni.
pub fn text(label: &Label, lang: Lang) -> String {
    match label {
        Label::Thinking => pick(lang, "Düşünüyor…", "Thinking…").into(),
        Label::Tool(t) => format!("{t}…"),
        Label::Question => pick(lang, "Soru bekliyor", "Waiting for answer").into(),
        Label::Input => pick(lang, "Girdi bekliyor", "Waiting for input").into(),
        Label::Done => pick(lang, "Bitti", "Done").into(),
        Label::ApiError => pick(lang, "API hatası", "API error").into(),
        Label::ToolFailed(t) => format!("{t}: {}", pick(lang, "hata", "failed")),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Session {
    source: Source,
    id: String,
    project: String,
    /// Yalnız araç çalışırken dolu
    detail: String,
    kind: Kind,
    label: Label,
    /// Son bilinen penceresi; 0 = bilinmiyor
    window: usize,
    /// Claude masaüstü oturum kimliği; boş = bilinmiyor
    host: String,
    /// Oturumun org'u (ADR-0052); boş = varsayılan giriş
    org: String,
    /// Son olayın zamanı (Unix s)
    at: i64,
}

/// Açık Claude Code oturumlarının durumu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    sessions: Vec<Session>,
}

impl Activity {
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Olayı işler; gösterilecek durum değişmiş olabilir (`current`).
    pub fn apply(&mut self, ev: &Event, now: i64) {
        let pos = self.sessions.iter().position(|s| s.id == ev.session);
        let (kind, label) = match ev.hook {
            Hook::SessionEnd => {
                if let Some(i) = pos {
                    self.sessions.remove(i);
                }
                return;
            }
            Hook::UserPromptSubmit | Hook::PostToolUse => (Kind::Working, Label::Thinking),
            Hook::PreToolUse if matches!(ev.tool.as_str(), "AskUserQuestion" | "ask_question") => {
                (Kind::Waiting, Label::Question)
            }
            Hook::PreToolUse => (Kind::Working, Label::Tool(tool_label(&ev.tool))),
            // İzin istemi çalışan oturumda gelir. Tur bittikten sonraki "boşta" bildirimi (oturum
            // listede yok ya da "bitti") bekleme sayılmaz: balon kullanıcı yokken turuncu kalmasın.
            Hook::Notification => {
                if pos.is_none_or(|i| self.sessions[i].kind != Kind::Working) {
                    return;
                }
                (Kind::Waiting, Label::Input)
            }
            Hook::Stop => (Kind::Done, Label::Done),
            Hook::StopFailure => (Kind::Error, Label::ApiError),
            Hook::PostToolUseFailure => (Kind::Error, Label::ToolFailed(tool_label(&ev.tool))),
        };
        let detail = if matches!(
            label,
            Label::Tool(_) | Label::ToolFailed(_) | Label::ApiError
        ) {
            ev.detail.clone()
        } else {
            String::new()
        };
        match pos {
            Some(i) => {
                let s = &mut self.sessions[i];
                s.source = ev.source;
                (s.kind, s.label, s.at, s.detail) = (kind, label, now, detail);
                if !ev.project.is_empty() {
                    s.project = ev.project.clone();
                }
                if ev.window != 0 {
                    s.window = ev.window;
                }
                if !ev.host.is_empty() {
                    s.host = ev.host.clone();
                }
                if !ev.org.is_empty() {
                    s.org = ev.org.clone();
                }
            }
            None => {
                if self.sessions.len() >= MAX_SESSIONS {
                    // en eski olaylı oturum düşer
                    if let Some(i) = (0..self.sessions.len()).min_by_key(|&i| self.sessions[i].at) {
                        self.sessions.remove(i);
                    }
                }
                self.sessions.push(Session {
                    source: ev.source,
                    id: ev.session.clone(),
                    project: ev.project.clone(),
                    detail,
                    kind,
                    label,
                    window: ev.window,
                    host: ev.host.clone(),
                    org: ev.org.clone(),
                    at: now,
                });
            }
        }
    }

    /// Bayatları düşürür ("çalışıyor" 10 dk, "bekliyor" 60 dk). "Bitti" / "hata" süreyle düşmez
    /// (ADR-0051): sonraki olay, `SessionEnd` ya da balona tık (`dismiss_shown`). Bir şey düştüyse `true`.
    pub fn prune(&mut self, now: i64) -> bool {
        let before = self.sessions.len();
        self.sessions.retain(|s| match s.kind {
            Kind::Done | Kind::Error => true,
            Kind::Working => now - s.at < WORKING_STALE_SEC,
            Kind::Waiting => now - s.at < WAITING_STALE_SEC,
        });
        self.sessions.len() != before
    }

    fn top(&self) -> Option<&Session> {
        self.sessions
            .iter()
            .min_by_key(|s| (s.kind, std::cmp::Reverse(s.at)))
    }

    /// Gösterilecek durum: `bekliyor > hata > çalışıyor > bitti`, eşitlikte en yeni olay.
    pub fn current(&self) -> Option<(Kind, &Label)> {
        self.top().map(|s| (s.kind, &s.label))
    }

    /// Balon metni (kullanıcı, 2026-11-20): `proje (ilk 2 kelime)[ · +N]` / durum / kısa ayrıntı;
    /// boş satırlar atlanır, bitenler sayılmaz.
    pub fn lines(&self, lang: Lang) -> Option<(Kind, String)> {
        let s = self.top()?;
        let others = self
            .sessions
            .iter()
            .filter(|o| o.id != s.id && o.kind != Kind::Done)
            .count();
        let mut head = short_project(&s.project).to_string();
        if others > 0 {
            if !head.is_empty() {
                head.push_str(" · ");
            }
            head.push_str(&format!("+{others} {}", pick(lang, "oturum", "session(s)")));
        }
        let t = [head, text(&s.label, lang), s.detail.clone()]
            .into_iter()
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        Some((s.kind, t))
    }

    /// Balonda gösterilen oturumun penceresi, biliniyorsa (balona tık, issue #101, ADR-0051).
    pub fn shown_window(&self) -> Option<usize> {
        self.top().filter(|s| s.window != 0).map(|s| s.window)
    }

    /// Balonda gösterilen oturumun org'u (ADR-0059: balon o hesabın bloğundan çıkar); boş = varsayılan.
    pub fn shown_org(&self) -> Option<&str> {
        self.top().map(|s| s.org.as_str())
    }

    /// Balonda gösterilen oturumun Claude masaüstü kimliği, biliniyorsa (`claude://code/continue`).
    pub fn shown_host(&self) -> Option<&str> {
        self.top()
            .map(|s| s.host.as_str())
            .filter(|h| !h.is_empty())
    }

    /// Balona tık: gösterilen oturum "bitti" / "hata" ise kaydı silinir, sıradaki görünür. Silindiyse `true`.
    pub fn dismiss_shown(&mut self) -> bool {
        let id = match self.top() {
            Some(s) if matches!(s.kind, Kind::Done | Kind::Error) => s.id.clone(),
            _ => return false,
        };
        self.sessions.retain(|s| s.id != id);
        true
    }

    /// Balonda gösterilen oturumun kaynağı (ADR-0066: balon ilgili sağlayıcının bloğundan çıkar).
    pub fn shown_source(&self) -> Option<Source> {
        self.top().map(|s| s.source)
    }

    /// Belirli bir kaynağın oturum durumları ve org'ları.
    pub fn kinds_for(&self, src: Source) -> impl Iterator<Item = (Kind, &str)> {
        self.sessions
            .iter()
            .filter(move |s| s.source == src)
            .map(|s| (s.kind, s.org.as_str()))
    }

    /// Belirli kaynakta çalışan (`Kind::Working`) oturum var mı?
    pub fn has_working(&self, src: Source) -> bool {
        self.sessions
            .iter()
            .any(|s| s.source == src && s.kind == Kind::Working)
    }

    /// Claude oturumlarının durumu ve org'u (hesap bloğu başına simge rengi, ADR-0059).
    pub fn kinds(&self) -> impl Iterator<Item = (Kind, &str)> {
        self.kinds_for(Source::Claude)
    }

    /// En az bir oturum kullanıcıdan girdi bekliyor mu (telefon / LM alarmı).
    pub fn any_waiting(&self) -> bool {
        self.sessions.iter().any(|s| s.kind == Kind::Waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(session: &str, hook: Hook, tool: &str) -> Event {
        Event {
            source: Source::Claude,
            session: session.into(),
            hook,
            tool: tool.into(),
            project: String::new(),
            detail: String::new(),
            window: 0,
            host: String::new(),
            org: String::new(),
        }
    }

    #[test]
    fn org_is_validated() {
        let ok = br#"{"hook_event_name":"UserPromptSubmit","session_id":"c","org":"5f5115f2-e842-4666-ae95-95eff7fdc135"}"#;
        assert_eq!(
            parse_hook(ok).unwrap().org,
            "5f5115f2-e842-4666-ae95-95eff7fdc135"
        );
        let bad = br#"{"hook_event_name":"UserPromptSubmit","session_id":"c","org":"../../x-e842-4666-ae95-95eff7fdc135"}"#;
        assert_eq!(parse_hook(bad).unwrap().org, "");
    }

    #[test]
    fn lines_show_project_detail_and_others() {
        let mut a = Activity::default();
        let mut e = ev("a", Hook::PreToolUse, "Bash");
        e.project = "lowmonitor-event-notification-3dcb4a".into();
        e.detail = "Release build al".into();
        a.apply(&e, 10);
        assert_eq!(
            a.lines(Lang::Tr),
            Some((
                Kind::Working,
                "lowmonitor-event\nBash…\nRelease build al".into()
            ))
        );
        a.apply(&ev("b", Hook::UserPromptSubmit, ""), 11);
        assert!(!a.any_waiting());
        a.apply(&ev("b", Hook::PreToolUse, "AskUserQuestion"), 12);
        assert!(a.any_waiting());
        // bekleyen öne geçer, diğer oturum sayılır; PostToolUse ayrıntıyı siler
        assert_eq!(
            a.lines(Lang::En),
            Some((Kind::Waiting, "+1 session(s)\nWaiting for answer".into()))
        );
        a.apply(&ev("a", Hook::PostToolUse, "Bash"), 13);
        a.apply(&ev("b", Hook::Stop, ""), 14);
        assert_eq!(
            a.lines(Lang::Tr),
            Some((Kind::Working, "lowmonitor-event\nDüşünüyor…".into()))
        );
    }

    #[test]
    fn parses_hook_json() {
        let doc = br#"{"session_id":"abc","transcript_path":"C:\\x.jsonl","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"echo sk-ant-secret"}}"#;
        assert_eq!(parse_hook(doc), Some(ev("abc", Hook::PreToolUse, "Bash")));
        let doc = br#"{"hook_event_name":"PreToolUse","session_id":"s","project":"lm","tool_name":"Edit","detail":"main.rs"}"#;
        let e = parse_hook(doc).unwrap();
        assert_eq!((e.project.as_str(), e.detail.as_str()), ("lm", "main.rs"));
        let doc = br#"{"hook_event_name":"Stop","session_id":"s"}"#;
        assert_eq!(parse_hook(doc), Some(ev("s", Hook::Stop, "")));
        // bilinmeyen olay, eksik / boş oturum, bozuk JSON → yok sayılır
        assert_eq!(
            parse_hook(br#"{"hook_event_name":"SubagentStop","session_id":"s"}"#),
            None
        );
        assert_eq!(parse_hook(br#"{"hook_event_name":"Stop"}"#), None);
        assert_eq!(
            parse_hook(br#"{"hook_event_name":"Stop","session_id":""}"#),
            None
        );
        assert_eq!(parse_hook(b"{\"hook_event_name\":"), None);
        assert_eq!(parse_hook(b""), None);
    }

    #[test]
    fn shown_window_follows_shown_session() {
        let doc = br#"{"hook_event_name":"PreToolUse","session_id":"b","tool_name":"AskUserQuestion","hwnd":"1234"}"#;
        let asked = parse_hook(doc).unwrap();
        assert_eq!(asked.window, 1234);
        let mut a = Activity::default();
        a.apply(&ev("b", Hook::UserPromptSubmit, ""), 1);
        assert_eq!(a.shown_window(), None); // pencere henüz bilinmiyor
        a.apply(&asked, 2);
        assert_eq!(a.shown_window(), Some(1234));
        // penceresiz sonraki olay bilinen pencereyi silmez; her durumda tıklanabilir (ADR-0051)
        a.apply(&ev("b", Hook::PostToolUse, "AskUserQuestion"), 3);
        assert_eq!(a.shown_window(), Some(1234));
        // pencere bilinmeyen bekleyen oturum öne geçer → tık yok
        a.apply(&ev("c", Hook::PreToolUse, "AskUserQuestion"), 5);
        assert_eq!(a.shown_window(), None);
        assert_eq!(a.shown_host(), None);
        // masaüstü oturum kimliği: geçerliyse saklanır, sonraki kimliksiz olay silmez
        let doc = br#"{"hook_event_name":"PreToolUse","session_id":"c","tool_name":"AskUserQuestion","host":"local_ab-12"}"#;
        a.apply(&parse_hook(doc).unwrap(), 6);
        a.apply(&ev("c", Hook::PostToolUse, "AskUserQuestion"), 7);
        assert_eq!(a.shown_host(), Some("local_ab-12"));
        let bad = br#"{"hook_event_name":"Stop","session_id":"c","host":"local_a&x=1"}"#;
        assert_eq!(parse_hook(bad).unwrap().host, "");
    }

    #[test]
    fn errors_and_dismiss() {
        let api = parse_hook(
            br#"{"hook_event_name":"StopFailure","session_id":"a","detail":"rate_limit"}"#,
        )
        .unwrap();
        assert_eq!(api.hook, Hook::StopFailure);
        let cut =
            br#"{"hook_event_name":"PostToolUseFailure","session_id":"a","tool_name":"Bash","interrupt":"1"}"#;
        assert_eq!(parse_hook(cut).unwrap().hook, Hook::Stop); // kullanıcı kesti → bitti
        let mut a = Activity::default();
        a.apply(&ev("a", Hook::PreToolUse, "Bash"), 1);
        a.apply(&ev("a", Hook::PostToolUseFailure, "Bash"), 2);
        assert_eq!(a.lines(Lang::Tr), Some((Kind::Error, "Bash: hata".into())));
        // sonraki olay hatayı kaldırır
        a.apply(&ev("a", Hook::PostToolUse, "Bash"), 3);
        assert_eq!(a.current(), Some((Kind::Working, &Label::Thinking)));
        a.apply(&api, 4);
        assert_eq!(
            a.lines(Lang::En),
            Some((Kind::Error, "API error\nrate_limit".into()))
        );
        // hata süreyle düşmez; çalışan oturumun önünde, bekleyenin arkasında
        assert!(!a.prune(4 + WAITING_STALE_SEC * 10));
        a.apply(&ev("b", Hook::UserPromptSubmit, ""), 5);
        assert_eq!(a.current().map(|c| c.0), Some(Kind::Error));
        a.apply(&ev("c", Hook::UserPromptSubmit, ""), 6);
        a.apply(&ev("c", Hook::Notification, ""), 7);
        assert_eq!(a.current().map(|c| c.0), Some(Kind::Waiting));
        // tık: bekleyen silinmez; hata silinir, sıradaki görünür
        assert!(!a.dismiss_shown());
        a.apply(&ev("c", Hook::SessionEnd, ""), 8);
        assert!(a.dismiss_shown());
        assert_eq!(a.current().map(|c| c.0), Some(Kind::Working));
    }

    #[test]
    fn tool_labels_and_text() {
        assert_eq!(tool_label("Bash"), "Bash");
        assert_eq!(tool_label("mcp__claude-in-chrome__navigate"), "navigate");
        let long = tool_label("mcp__x__a_very_long_tool_name_that_never_ends");
        assert_eq!(long.chars().count(), LABEL_MAX);
        assert!(long.ends_with('…'));
        assert_eq!(text(&Label::Tool("Bash".into()), Lang::En), "Bash…");
        assert_eq!(text(&Label::Thinking, Lang::Tr), "Düşünüyor…");
        assert_eq!(text(&Label::Input, Lang::En), "Waiting for input");
        assert_eq!(text(&Label::Done, Lang::Tr), "Bitti");
        assert_eq!(text(&Label::ApiError, Lang::Tr), "API hatası");
        assert_eq!(
            text(&Label::ToolFailed("Edit".into()), Lang::En),
            "Edit: failed"
        );
    }

    #[test]
    fn one_turn() {
        let mut a = Activity::default();
        assert_eq!(a.current(), None);
        a.apply(&ev("s", Hook::UserPromptSubmit, ""), 100);
        assert_eq!(a.current(), Some((Kind::Working, &Label::Thinking)));
        a.apply(&ev("s", Hook::PreToolUse, "Bash"), 101);
        assert_eq!(
            a.current(),
            Some((Kind::Working, &Label::Tool("Bash".into())))
        );
        // izin istemi → bekliyor; onaydan sonra araç biter → yine çalışıyor
        a.apply(&ev("s", Hook::Notification, ""), 102);
        assert_eq!(a.current(), Some((Kind::Waiting, &Label::Input)));
        a.apply(&ev("s", Hook::PostToolUse, "Bash"), 110);
        assert_eq!(a.current(), Some((Kind::Working, &Label::Thinking)));
        a.apply(&ev("s", Hook::PreToolUse, "AskUserQuestion"), 111);
        assert_eq!(a.current(), Some((Kind::Waiting, &Label::Question)));
        a.apply(&ev("s", Hook::PostToolUse, "AskUserQuestion"), 120);
        a.apply(&ev("s", Hook::Stop, ""), 121);
        assert_eq!(a.current(), Some((Kind::Done, &Label::Done)));
        // "bitti" süreyle düşmez (ADR-0051); tık ya da sonraki olay kaldırır
        assert!(!a.prune(121 + WAITING_STALE_SEC * 10));
        assert!(a.dismiss_shown());
        assert!(a.is_empty());
    }

    #[test]
    fn idle_notification_is_not_waiting() {
        let mut a = Activity::default();
        // oturum hiç görülmedi (tray sonradan açıldı) ya da tur bitti → boşta bildirimi yok sayılır
        a.apply(&ev("s", Hook::Notification, ""), 10);
        assert!(a.is_empty());
        a.apply(&ev("s", Hook::UserPromptSubmit, ""), 11);
        a.apply(&ev("s", Hook::Stop, ""), 12);
        a.apply(&ev("s", Hook::Notification, ""), 13);
        assert_eq!(a.current(), Some((Kind::Done, &Label::Done)));
    }

    #[test]
    fn priority_across_sessions() {
        let mut a = Activity::default();
        a.apply(&ev("a", Hook::UserPromptSubmit, ""), 100);
        a.apply(&ev("b", Hook::PreToolUse, "Edit"), 105);
        // iki çalışan: en yeni olay
        assert_eq!(
            a.current(),
            Some((Kind::Working, &Label::Tool("Edit".into())))
        );
        // bekleyen her zaman öne geçer, daha eski olsa da
        a.apply(&ev("a", Hook::Notification, ""), 106);
        a.apply(&ev("b", Hook::PostToolUse, "Edit"), 107);
        assert_eq!(a.current(), Some((Kind::Waiting, &Label::Input)));
        // biten, çalışanın arkasında kalır
        a.apply(&ev("a", Hook::Stop, ""), 108);
        assert_eq!(a.current(), Some((Kind::Working, &Label::Thinking)));
        a.apply(&ev("b", Hook::SessionEnd, ""), 109);
        assert_eq!(a.current(), Some((Kind::Done, &Label::Done)));
        a.apply(&ev("a", Hook::SessionEnd, ""), 110);
        assert!(a.is_empty());
    }

    #[test]
    fn stale_and_capacity() {
        let mut a = Activity::default();
        a.apply(&ev("w", Hook::UserPromptSubmit, ""), 0);
        a.apply(&ev("q", Hook::UserPromptSubmit, ""), 0);
        a.apply(&ev("q", Hook::Notification, ""), 0);
        // çöken oturum: 10 dk sonra "çalışıyor" düşer, "bekliyor" 60 dk yaşar
        assert!(!a.prune(WORKING_STALE_SEC - 1));
        assert!(a.prune(WORKING_STALE_SEC));
        assert_eq!(a.current(), Some((Kind::Waiting, &Label::Input)));
        assert!(a.prune(WAITING_STALE_SEC));
        assert!(a.is_empty());
        // kapasite: en eski olaylı oturum düşer
        for i in 0..MAX_SESSIONS as i64 + 3 {
            a.apply(&ev(&format!("s{i}"), Hook::UserPromptSubmit, ""), i);
        }
        assert_eq!(a.sessions.len(), MAX_SESSIONS);
        assert!(a.sessions.iter().all(|s| s.id != "s0" && s.id != "s2"));
    }

    #[test]
    fn antigravity_source_and_ask_question() {
        let mut a = Activity::default();
        let pre = br#"{"source":"antigravity","hook_event_name":"PreToolUse","session_id":"ag-1","project":"lowmonitor","tool_name":"edit_file","detail":"bar.rs"}"#;
        let ev_pre = parse_hook(pre).unwrap();
        assert_eq!(ev_pre.source, Source::Antigravity);
        a.apply(&ev_pre, 10);
        assert_eq!(a.shown_source(), Some(Source::Antigravity));
        assert!(a.has_working(Source::Antigravity));
        assert!(!a.has_working(Source::Claude));
        // Claude hesap yanıp sönmesini etkilemez
        assert_eq!(a.kinds().count(), 0);
        assert_eq!(
            a.kinds_for(Source::Antigravity).collect::<Vec<_>>(),
            vec![(Kind::Working, "")]
        );
        let ask = br#"{"source":"antigravity","hook_event_name":"PreToolUse","session_id":"ag-1","tool_name":"ask_question"}"#;
        a.apply(&parse_hook(ask).unwrap(), 11);
        assert_eq!(a.current(), Some((Kind::Waiting, &Label::Question)));
        assert!(a.any_waiting());
    }
}
