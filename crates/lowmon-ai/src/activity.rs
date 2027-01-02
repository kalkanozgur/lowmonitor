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
/// OpenCode "bitti"si bu kadar saniye görünür, sonra simgesiyle birlikte kalkar (ADR-0081).
pub const OC_DONE_SEC: i64 = 60;
const MAX_SESSIONS: usize = 16;
const LABEL_MAX: usize = 24;
/// Balonun ayrıntı satırı en fazla bu kadar karakter.
const DETAIL_MAX: usize = 32;
/// Oturum panelinde en çok bu kadar biten oturum ve oturum başına alt ajan satırı (ADR-0068 Faz 2)
const PANEL_DONE: usize = 3;
const PANEL_AGENTS: usize = 4;
/// Plan (ADR-0067): en çok bu kadar adım, adım metni en çok `STEP_MAX` karakter saklanır.
const STEPS_MAX: usize = 20;
const STEP_MAX: usize = 80;
/// Balonda adım metni penceresi (karakter); uzunu kayar.
const STEP_VIEW: usize = 32;
/// Daktilo kare sayısı, kaymadan önce bekleme karesi, döngüde metinle başı arasındaki boşluk.
const TYPE_FRAMES: usize = 4;
const HOLD_FRAMES: usize = 4;
const GAP: usize = 3;
/// Animasyon karesi: 4 kare/sn (logo animasyonuyla aynı bütçe, ADR-0066 / ADR-0067).
pub const FRAME_MS: i64 = 250;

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
    /// Alt ajan durdu (ADR-0068 Faz 0: şimdilik yalnız alan adı log'u için)
    SubagentStop,
    SessionEnd,
}

/// Etkinlik kaynağı (ADR-0034 Claude Code, ADR-0066 Antigravity).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Claude,
    Antigravity,
    Codex,
    OpenCode,
}

/// Plan adımı işlemi (ADR-0067; `lowmon-hook` `step` alanı).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// 1-tabanlı sıra; 0 = sürmekte olan adım yok
    At(usize),
    /// `advance`: sıradaki adım
    Next,
}

/// Açık alt ajan sayısı üst sınırı (oturum başına, ADR-0068 Faz 1).
const MAX_AGENTS: usize = 16;

/// Çalışan bir alt ajan kaydı (ADR-0068 Faz 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    /// `tool_use_id` (Claude Code `Agent` / `Task`)
    pub id: String,
    /// Güvenli açıklama (`description`, 80 karaktere kırpılı)
    pub label: String,
    /// Alt ajan aracı (`Agent` / `Task`)
    pub kind: String,
    /// Başlangıç zamanı (Unix s)
    pub since: i64,
}

/// `tool_use_id` biçim denetimi (`lowmon-hook` ile aynı).
pub fn valid_tool_id(v: &str) -> bool {
    (1..=64).contains(&v.len())
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub source: Source,
    pub session: String,
    pub hook: Hook,
    /// Kesilen PostToolUseFailure, Stop olarak işlenir ama geç gelen araç sonucu olabilir.
    pub interrupted: bool,
    /// `PreToolUse` / `PostToolUse` için araç adı; diğerlerinde boş
    pub tool: String,
    /// Proje klasörünün adı (`cwd` son parçası); yoksa boş
    pub project: String,
    /// Güvenli özet (Bash açıklaması, dosya adı, desen, Stop'ta bg_label); yoksa boş
    pub detail: String,
    pub bg: usize,
    /// Oturumun üst düzey penceresi (HWND; `lowmon-hook` tur başı / sonu ve bekleme olaylarında yollar); yoksa 0
    pub window: usize,
    /// Claude masaüstü oturum kimliği (`local_…`, ADR-0051 eki); yoksa boş
    pub host: String,
    /// Oturumun Claude org UUID'si (ADR-0052; `CLAUDE_CODE_ORGANIZATION_UUID`); yoksa boş
    pub org: String,
    /// Plan aracının adım metinleri (ADR-0067); `None` = olay liste taşımıyor
    pub plan: Option<Vec<String>>,
    pub step: Option<Step>,
    /// Antigravity'nin tanınmayan aracının argüman adları (veri toplama, ADR-0067); yoksa boş
    pub arg_keys: String,
    /// Claude `Agent` / `Task` eşleme kimliği (ADR-0068 Faz 1); yoksa boş
    pub tool_use_id: String,
    /// Araç olayını yollayan alt ajan (Claude `agent_id`, ADR-0075); ana ajanda boş
    pub agent: String,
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
    let event = field("hook_event_name")?;
    let interrupted = event == "PostToolUseFailure" && field("interrupt").is_some();
    let hook = match event.as_str() {
        "UserPromptSubmit" => Hook::UserPromptSubmit,
        "PreToolUse" => Hook::PreToolUse,
        "PostToolUse" => Hook::PostToolUse,
        "PostToolUseFailure" if interrupted => Hook::Stop,
        "PostToolUseFailure" => Hook::PostToolUseFailure,
        "Notification" => Hook::Notification,
        "Stop" | "Interrupt" => Hook::Stop,
        "StopFailure" => Hook::StopFailure,
        "SubagentStop" => Hook::SubagentStop,
        "SessionEnd" => Hook::SessionEnd,
        _ => return None,
    };
    let source = match field("source").as_deref() {
        Some("antigravity") => Source::Antigravity,
        Some("codex") => Source::Codex,
        Some("opencode") => Source::OpenCode,
        _ => Source::Claude,
    };
    let bg = if hook == Hook::Stop {
        json::member(doc, root, "bg")
            .and_then(|v| std::str::from_utf8(&doc[v.begin..v.end]).ok())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    } else {
        0
    };
    Some(Event {
        source,
        session: field("session_id").filter(|s| !s.is_empty())?,
        hook,
        interrupted,
        tool: field("tool_name").unwrap_or_default(),
        project: field("project").unwrap_or_default(),
        bg,
        detail: field(if bg > 0 { "bg_label" } else { "detail" })
            .map(|d| cut(&d, DETAIL_MAX))
            .unwrap_or_default(),
        window: field("hwnd").and_then(|w| w.parse().ok()).unwrap_or(0),
        // WM_COPYDATA'yı her süreç yollayabilir: URL'ye girmeden önce biçim yeniden denetlenir
        host: field("host").filter(|h| valid_host(h)).unwrap_or_default(),
        org: field("org").filter(|o| valid_org(o)).unwrap_or_default(),
        plan: json::member(doc, root, "plan")
            .filter(|&a| json::is_array(doc, a))
            .map(|a| {
                json::elements(doc, a)
                    .take(STEPS_MAX)
                    .map(|e| {
                        json::as_string(doc, e)
                            .map(|s| cut(&s, STEP_MAX))
                            .unwrap_or_default()
                    })
                    .collect()
            }),
        step: field("step").and_then(|s| match s.as_str() {
            "+" => Some(Step::Next),
            n => n.parse().ok().map(Step::At),
        }),
        arg_keys: field("arg_keys")
            .filter(|k| {
                k.len() <= 200
                    && k.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b',')
            })
            .unwrap_or_default(),
        tool_use_id: field("tool_use_id")
            .filter(|id| valid_tool_id(id))
            .unwrap_or_default(),
        agent: field("agent")
            .filter(|id| valid_tool_id(id))
            .unwrap_or_default(),
    })
}

/// Soru aracı: oturum kullanıcıyı bekler (Claude Code / Antigravity).
fn is_question(tool: &str) -> bool {
    matches!(tool, "AskUserQuestion" | "ask_question")
}

/// Kayan yazı bu kadar tam turdan sonra durur: uzun süren adımda balon saniyede 4 kez boşuna çizilmesin (ADR-0075).
const SCROLL_LOOPS: usize = 2;

/// Adım metninin karesi (ADR-0067): ilk `TYPE_FRAMES` karede daktilo gibi açılır; `STEP_VIEW`'dan
/// uzunsa `HOLD_FRAMES` durup karakter karakter kayar, `SCROLL_LOOPS` tur sonra durur. `None` → sabit, `…` ile kesik.
/// İkinci değer: sonraki karede metin değişebilir (animasyon sürüyor).
pub fn step_frame(text: &str, frame: Option<u32>) -> (String, bool) {
    let n = text.chars().count();
    let Some(f) = frame.map(|f| f as usize) else {
        return (cut(text, STEP_VIEW), false);
    };
    let long = n > STEP_VIEW;
    if f < TYPE_FRAMES {
        let shown = n.min(STEP_VIEW) * (f + 1) / TYPE_FRAMES;
        return (text.chars().take(shown).collect(), long || shown < n);
    }
    if !long {
        return (text.to_string(), false);
    }
    let moved = (f - TYPE_FRAMES).saturating_sub(HOLD_FRAMES);
    if moved >= SCROLL_LOOPS * (n + GAP) {
        return (cut(text, STEP_VIEW), false);
    }
    let off = moved % (n + GAP);
    let t = text
        .chars()
        .chain(std::iter::repeat_n(' ', GAP))
        .cycle()
        .skip(off)
        .take(STEP_VIEW)
        .collect();
    (t, true)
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

/// Balon satırları; boşlar atlanır.
fn join<const N: usize>(lines: [String; N]) -> String {
    lines
        .into_iter()
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Balon başlığı üst sınırı (karakter)
const TITLE_MAX: usize = 32;

/// Proje adının ilk 2 kelimesi: `lowmonitor-event-notification-3dcb4a` → `lowmonitor-event`.
fn short_project(p: &str) -> &str {
    match p.match_indices(['-', '_', ' ', '.']).nth(1) {
        Some((i, _)) => &p[..i],
        None => p,
    }
}

/// Claude masaüstü oturum kaydından balon başlığı (ADR-0071): gerçek proje klasörü (`originCwd`; worktree'nin
/// rastgele adı değil), projesiz (scratch) oturumda oturum başlığı.
pub fn record_title(doc: &[u8]) -> Option<String> {
    let root = json::root(doc).filter(|&r| json::is_object(doc, r))?;
    let field = |k| json::member(doc, root, k).and_then(|v| json::as_string(doc, v));
    let cwd = field("originCwd").or_else(|| field("cwd"))?;
    let parts: Vec<&str> = cwd.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    let name = if parts.contains(&"scratch-workspaces") {
        field("title")?
    } else {
        let end = parts
            .windows(2)
            .position(|w| w == [".claude", "worktrees"])
            .unwrap_or(parts.len());
        parts[..end].last()?.to_string()
    };
    (!name.trim().is_empty()).then(|| cut(name.trim(), TITLE_MAX))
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
    /// Süreç içinde tekrarlanmayan numara: panel tıkı oturumu bununla bulur (ADR-0068)
    key: usize,
    source: Source,
    id: String,
    project: String,
    /// Masaüstü kaydından başlık (`record_title`); boş = `project` kullanılır
    title: String,
    /// Araç, hata veya Stop'taki ilk arka plan işi
    detail: String,
    bg: usize,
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
    /// Süren turun başlangıcı (Unix s)
    started: i64,
    /// Plan adımları ve geçerli adım (ADR-0067); turlar arasında korunur
    plan: Vec<String>,
    step: Option<usize>,
    /// Son araç ("Edit · ui.rs"); tur başında silinir
    last: String,
    /// Çalışan alt ajanlar (ADR-0068 Faz 1; `tool_use_id` ile eşlenir)
    agents: Vec<Agent>,
    /// Biten olayı gelmemiş araç başına ajanı (`Event::agent`): izni isteyen hep buradadır
    open: Vec<String>,
}

impl Agent {
    fn stale(&self, now: i64) -> bool {
        now - self.since >= WORKING_STALE_SEC
    }
}

impl Session {
    fn status(&self, lang: Lang) -> String {
        if self.bg > 0 {
            format!(
                "{} · {} {}",
                text(&self.label, lang),
                self.bg,
                pick(lang, "arka planda", "in background")
            )
        } else {
            text(&self.label, lang)
        }
    }

    fn row(&self, lang: Lang, now: i64, count_only: bool) -> PanelRow {
        let step = match self.step.and_then(|i| Some((i, self.plan.get(i)?))) {
            Some((i, t)) if self.kind != Kind::Done => {
                let n = format!(
                    "{} {}/{}",
                    pick(lang, "Adım", "Step"),
                    i + 1,
                    self.plan.len()
                );
                join([n, cut(t, DETAIL_MAX)]).replace('\n', " · ")
            }
            _ => String::new(),
        };
        let tail = match self.label {
            Label::Input => &self.last, // izin bekleyen araç
            _ => &self.detail,
        };
        let parts = [self.status(lang), step, cut(tail, DETAIL_MAX)];
        let names = pick(lang, "alt ajan", "subagent(s)");
        let n = self.agents.len();
        let mut agents: Vec<_> = self
            .agents
            .iter()
            .take(if count_only { 0 } else { PANEL_AGENTS })
            .map(|a| {
                let label = if a.label.is_empty() {
                    &a.kind
                } else {
                    &a.label
                };
                (label.clone(), elapsed(now - a.since, lang))
            })
            .collect();
        if n > agents.len() {
            let plus = if agents.is_empty() { "" } else { "+" };
            agents.push((format!("{plus}{} {names}", n - agents.len()), String::new()));
        }
        let head = if self.title.is_empty() {
            short_project(&self.project)
        } else {
            &self.title
        };
        let since = if self.kind == Kind::Working {
            self.started
        } else {
            self.at
        };
        PanelRow {
            key: self.key,
            source: self.source,
            org: self.org.clone(),
            kind: self.kind,
            head: cut(head, DETAIL_MAX),
            status: join(parts).replace('\n', " · "),
            elapsed: elapsed(now - since, lang),
            agents,
            openable: self.window != 0 || !self.host.is_empty(),
        }
    }

    fn stale(&self, now: i64) -> bool {
        match self.kind {
            Kind::Done => self.source == Source::OpenCode && now - self.at >= OC_DONE_SEC,
            Kind::Error => false,
            Kind::Working if !matches!(self.label, Label::Tool(_)) => {
                now - self.at >= WORKING_STALE_SEC
            }
            Kind::Working | Kind::Waiting => now - self.at >= WAITING_STALE_SEC,
        }
    }

    /// Claude araç olayı, süren beklemeyi (izin / soru) kapatmaz mı: başka bir ajanındır (ADR-0075).
    /// `open`'ı günceller; yok sayılan olay eklenmez, yoksa ajanın sonraki olayı beklemeyi silerdi.
    fn keeps_waiting(&mut self, ev: &Event, now: i64) -> bool {
        let start = ev.hook == Hook::PreToolUse;
        let known = self.open.iter().position(|a| *a == ev.agent);
        let waiting = self.kind == Kind::Waiting;
        // Hook'lar sırasız varabilir (async): bildirimin hemen ardından gelen başlangıç isteyenin kendisidir
        let late = waiting && self.label == Label::Input && start && now - self.at <= 1;
        let keep = late
            || waiting
                && !is_question(&ev.tool)
                && match self.label {
                    // Reddedilen sorunun bitiş olayı yok: ana ajanın sonraki aracı kapatır
                    Label::Question => !(start && ev.agent.is_empty()),
                    Label::Input => known.is_none(),
                    _ => false,
                };
        if start && (late || !keep) {
            // shortcut: reddedilen aracın kaydı kalır (o ajanın olayı beklemeyi siler), üst sınır yeter
            if self.open.len() >= 32 {
                self.open.remove(0);
            }
            self.open.push(ev.agent.clone());
        } else if !start && let Some(i) = known {
            self.open.remove(i);
        }
        keep
    }

    /// Plan adımı, son araç (ADR-0067) ve alt ajan takibi (ADR-0068 Faz 1).
    /// `advance` metin taşımaz: liste burada tutulur.
    fn track(&mut self, ev: &Event, now: i64) {
        if let Some(p) = &ev.plan {
            (self.plan, self.step) = (p.clone(), None);
        }
        let len = self.plan.len();
        match ev.step {
            Some(Step::At(n)) => self.step = n.checked_sub(1).filter(|&i| i < len),
            Some(Step::Next) => self.step = self.step.map(|i| i + 1).filter(|&i| i < len),
            None => {}
        }
        if ev.source == Source::Claude && matches!(ev.tool.as_str(), "Agent" | "Task") {
            match ev.hook {
                Hook::PreToolUse if !ev.tool_use_id.is_empty() => {
                    if let Some(i) = self.agents.iter().position(|a| a.id == ev.tool_use_id) {
                        self.agents.remove(i);
                    } else if self.agents.len() >= MAX_AGENTS {
                        self.agents.remove(0);
                    }
                    self.agents.push(Agent {
                        id: ev.tool_use_id.clone(),
                        label: cut(&ev.detail, DETAIL_MAX),
                        kind: ev.tool.clone(),
                        since: now,
                    });
                }
                Hook::PostToolUse | Hook::PostToolUseFailure if !ev.tool_use_id.is_empty() => {
                    self.agents.retain(|a| a.id != ev.tool_use_id);
                }
                _ => {}
            }
        }
        // Ana ajanın (`""`) bitişi gelmemiş araçları tur sınırında düşer; arka plan alt ajanları sürebilir
        if matches!(
            ev.hook,
            Hook::Stop | Hook::StopFailure | Hook::UserPromptSubmit
        ) {
            self.open.retain(|a| !a.is_empty());
        }
        if matches!(ev.hook, Hook::Stop | Hook::StopFailure) {
            self.agents.clear();
        }
        let plan_tool = ev.plan.is_some() || ev.step.is_some();
        // İzin beklerken başka ajanın aracı "bekleyen araç"ın üstüne yazmaz; bildirimin hemen ardından
        // gelen başlangıç isteyenin kendisidir (`keeps_waiting`)
        let held = self.label == Label::Input && now - self.at > 1;
        // Antigravity'de `PreToolUse` yalnız soru aracı için kurulu (ADR-0066): son araç `PostToolUse`'tan
        let announced = ev.hook == Hook::PreToolUse
            || (ev.hook == Hook::PostToolUse && ev.source == Source::Antigravity);
        match ev.hook {
            Hook::UserPromptSubmit => self.last.clear(),
            _ if announced
                && !held
                && !plan_tool
                && !ev.tool.is_empty()
                && !is_question(&ev.tool) =>
            {
                self.last = tool_label(&ev.tool);
                if !ev.detail.is_empty() {
                    self.last = format!("{} · {}", self.last, ev.detail);
                }
            }
            _ => {}
        }
    }
}

/// Açık Claude Code oturumlarının durumu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    sessions: Vec<Session>,
    /// Sıradaki `Session::key`
    next_key: usize,
}

/// Oturum panelinin bir oturumu (ADR-0068 Faz 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelRow {
    pub key: usize,
    pub source: Source,
    pub org: String,
    pub kind: Kind,
    pub head: String,
    pub status: String,
    /// Çalışırken turun, diğerlerinde son durumun süresi
    pub elapsed: String,
    /// Alt ajanlar: (metin, süre)
    pub agents: Vec<(String, String)>,
    /// Penceresi ya da masaüstü kimliği biliniyor: tık oturumu açabilir
    pub openable: bool,
}

fn elapsed(sec: i64, lang: Lang) -> String {
    match sec.max(0) {
        s @ ..60 => format!("{s} {}", pick(lang, "sn", "s")),
        s @ ..3600 => format!("{} {}", s / 60, pick(lang, "dk", "min")),
        s => format!("{} {}", s / 3600, pick(lang, "sa", "h")),
    }
}

impl Activity {
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Olayı işler; gösterilecek durum değişmiş olabilir (`current`).
    pub fn apply(&mut self, ev: &Event, now: i64) {
        let pos = self.sessions.iter().position(|s| s.id == ev.session);
        if matches!(ev.source, Source::Claude | Source::Codex)
            && (ev.interrupted || matches!(ev.hook, Hook::PostToolUse | Hook::PostToolUseFailure))
            && pos.is_some_and(|i| matches!(self.sessions[i].label, Label::Done | Label::ApiError))
        {
            return;
        }
        if ev.source == Source::Claude
            && matches!(
                ev.hook,
                Hook::PreToolUse | Hook::PostToolUse | Hook::PostToolUseFailure
            )
            && let Some(s) = pos.map(|i| &mut self.sessions[i])
            && s.keeps_waiting(ev, now)
        {
            s.track(ev, now);
            return;
        }
        let (kind, label) = match ev.hook {
            Hook::SessionEnd => {
                // `codex exec` `Stop`'tan hemen sonra `SessionEnd` yollar: "bitti" tıklanana dek kalsın
                if ev.source == Source::Codex
                    && pos.is_some_and(|i| self.sessions[i].kind == Kind::Done)
                {
                    return;
                }
                if let Some(i) = pos {
                    self.sessions.remove(i);
                }
                return;
            }
            Hook::UserPromptSubmit | Hook::PostToolUse => (Kind::Working, Label::Thinking),
            Hook::PreToolUse if is_question(&ev.tool) => (Kind::Waiting, Label::Question),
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
            Hook::SubagentStop => return,
        };
        let bg = if ev.hook == Hook::Stop { ev.bg } else { 0 };
        let detail = if bg > 0
            || matches!(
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
                if ev.hook == Hook::UserPromptSubmit
                    || matches!(s.label, Label::Done | Label::ApiError)
                {
                    s.started = now;
                }
                s.source = ev.source;
                s.bg = bg;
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
                self.next_key += 1;
                self.sessions.push(Session {
                    key: self.next_key,
                    source: ev.source,
                    id: ev.session.clone(),
                    project: ev.project.clone(),
                    title: String::new(),
                    bg,
                    detail,
                    kind,
                    label,
                    window: ev.window,
                    host: ev.host.clone(),
                    org: ev.org.clone(),
                    at: now,
                    started: now,
                    plan: Vec::new(),
                    step: None,
                    last: String::new(),
                    agents: Vec::new(),
                    open: Vec::new(),
                });
            }
        }
        // yeni oturum sona eklendi; var olanın sırası değişmedi
        let i = pos.unwrap_or(self.sessions.len() - 1);
        self.sessions[i].track(ev, now);
    }

    /// Oturumun balon başlığını yazar; oturum yoksa iş yapmaz.
    pub fn set_title(&mut self, session: &str, title: String) {
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == session) {
            s.title = title;
        }
    }

    /// `prune` bir şey düşürür mü (kopyasız ön denetim: gösterge saniyede birkaç kez çizilir).
    pub fn has_stale(&self, now: i64) -> bool {
        self.sessions
            .iter()
            .any(|s| s.stale(now) || s.agents.iter().any(|a| a.stale(now)))
    }

    /// Bayatları düşürür ("çalışıyor" 10 dk, "bekliyor" 60 dk). "Bitti" / "hata" süreyle düşmez
    /// (ADR-0051): sonraki olay, `SessionEnd` ya da balona tık (`dismiss_shown`). Bir şey düştüyse `true`.
    pub fn prune(&mut self, now: i64) -> bool {
        let before = self.sessions.len();
        let mut changed = false;
        self.sessions.retain_mut(|s| {
            let keep = !s.stale(now);
            if keep {
                let n = s.agents.len();
                s.agents.retain(|a| !a.stale(now));
                changed |= s.agents.len() != n;
            }
            keep
        });
        changed || self.sessions.len() != before
    }

    /// Yalnız çalışan (`true`) ya da yalnız dikkat isteyen (bekliyor / hata / bitti, `false`) oturumlar:
    /// iki balon ayrı içerik gösterir (ADR-0070).
    pub fn split(&self, working: bool) -> Self {
        self.filter(|s| (s.kind == Kind::Working) == working)
    }

    /// Yalnız `key` numaralı oturum (panelde tıklanan satır).
    pub fn only(&self, key: usize) -> Self {
        self.filter(|s| s.key == key)
    }

    fn filter(&self, f: impl Fn(&Session) -> bool) -> Self {
        Self {
            sessions: self.sessions.iter().filter(|s| f(s)).cloned().collect(),
            next_key: self.next_key,
        }
    }

    /// Oturum paneli (ADR-0068 Faz 2): bütün açık oturumlar, `current` önceliğiyle; bitenlerin en yeni üçü.
    pub fn panel(&self, lang: Lang, now: i64, count_only: bool) -> Vec<PanelRow> {
        let mut list: Vec<&Session> = self.sessions.iter().collect();
        list.sort_by_key(|s| (s.kind, std::cmp::Reverse(s.at)));
        let open = list.iter().filter(|s| s.kind != Kind::Done).count();
        list.truncate(open + PANEL_DONE); // `Done` sırada en sonda
        list.into_iter()
            .map(|s| s.row(lang, now, count_only))
            .collect()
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
        let t = join([self.head(s, lang), s.status(lang), s.detail.clone()]);
        Some((s.kind, t))
    }

    /// Ayrıntılı balon (ADR-0067): proje / durum / `Adım n/m · metin` / ayrıntı ya da `son: araç`.
    /// `frame`: adım değişiminden beri `FRAME_MS`'lik kare (`step_frame`); `None` = sabit metin.
    /// Üçüncü değer: sonraki karede metin değişebilir (animasyon sürüyor).
    pub fn verbose_lines(
        &self,
        lang: Lang,
        frame: Option<u32>,
        now: i64,
        count_only: bool,
    ) -> Option<(Kind, String, bool)> {
        let s = self.top()?;
        let mut status = s.status(lang);
        if let Some(minutes) = self.shown_tool_minutes(now) {
            status.push_str(&format!(" · {minutes} {}", pick(lang, "dk", "min")));
        }
        let mut agents = String::new();
        if let Some(agent) = s.agents.last() {
            agents = format!(
                "{} {}",
                s.agents.len(),
                pick(lang, "alt ajan", "subagent(s)")
            );
            if !count_only && !agent.label.is_empty() {
                agents.push_str(" · ");
                agents.push_str(&agent.label);
            }
        }
        let mut more = false;
        let step = s
            .step
            .and_then(|i| Some((i, s.plan.get(i)?)))
            .map(|(i, t)| {
                let (t, m) = step_frame(t, frame);
                more = m;
                let n = format!("{} {}/{}", pick(lang, "Adım", "Step"), i + 1, s.plan.len());
                if t.is_empty() {
                    n
                } else {
                    format!("{n} · {t}")
                }
            })
            .unwrap_or_default();
        let tail = match s.label {
            Label::Input => s.last.clone(),
            Label::Thinking if !s.last.is_empty() => {
                format!("{} {}", pick(lang, "son:", "last:"), s.last)
            }
            _ => s.detail.clone(),
        };
        let t = join([self.head(s, lang), status, step, tail, agents]);
        Some((s.kind, t, more))
    }

    pub fn shown_tool_minutes(&self, now: i64) -> Option<i64> {
        let s = self.top()?;
        let elapsed = now - s.at;
        (matches!(s.label, Label::Tool(_)) && elapsed > 30).then_some((elapsed / 60).max(1))
    }

    /// Balondaki oturumun geçerli plan adımı: (sıra, adım sayısı, metin). Değişince animasyon baştan başlar.
    pub fn shown_step(&self) -> Option<(usize, usize, &str)> {
        let s = self.top()?;
        let i = s.step?;
        Some((i, s.plan.len(), s.plan.get(i)?.as_str()))
    }

    /// Balonun ilk satırı: `proje (ilk 2 kelime)[ · +N oturum]`; çalışan oturumda bitenler sayılmaz.
    fn head(&self, s: &Session, lang: Lang) -> String {
        let others = self
            .sessions
            .iter()
            .filter(|o| o.id != s.id && (o.kind != Kind::Done || s.kind != Kind::Working))
            .count();
        let mut head = if s.title.is_empty() {
            short_project(&s.project).to_string()
        } else {
            s.title.clone()
        };
        if others > 0 {
            if !head.is_empty() {
                head.push_str(" · ");
            }
            head.push_str(&format!("+{others} {}", pick(lang, "oturum", "session(s)")));
        }
        head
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

    /// Balona tık: araç hatası kapanır, bitmiş tur silinir.
    pub fn dismiss_shown(&mut self, now: i64) -> bool {
        let key = self.split(false).top().map(|s| s.key);
        key.is_some_and(|k| self.dismiss(k, now))
    }

    /// `dismiss_shown`'ın `key` numaralı oturum için olanı; çalışan ve bekleyen oturuma dokunmaz.
    pub fn dismiss(&mut self, key: usize, now: i64) -> bool {
        let Some(s) = self.sessions.iter_mut().find(|s| s.key == key) else {
            return false;
        };
        if !matches!(s.kind, Kind::Done | Kind::Error) {
            return false;
        }
        if matches!(s.label, Label::ToolFailed(_)) {
            s.kind = Kind::Working;
            s.label = Label::Thinking;
            s.at = now;
            s.detail.clear();
        } else {
            self.sessions.retain(|s| s.key != key);
        }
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

    /// Simge sayaçları (ADR-0082): [süren, soru bekleyen, biten (tıklanmamış)]; `org` süzer.
    /// Araç hatası sürmekte olan iştir (sayaç 1→0→1 titremesin); API hatası sayılmaz.
    pub fn counts(&self, src: Source, org: impl Fn(&str) -> bool) -> [u8; 3] {
        let mut n = [0u8; 3];
        for s in self
            .sessions
            .iter()
            .filter(|s| s.source == src && org(&s.org))
        {
            let i = match s.kind {
                Kind::Working => 0,
                Kind::Error if matches!(s.label, Label::ToolFailed(_)) => 0,
                Kind::Waiting => 1,
                Kind::Done => 2,
                Kind::Error => continue,
            };
            n[i] = n[i].saturating_add(1);
        }
        n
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

    /// Gösterilen oturumun açık alt ajanları (ADR-0068 Faz 1).
    pub fn shown_agents(&self) -> &[Agent] {
        self.top().map(|s| s.agents.as_slice()).unwrap_or(&[])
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
            interrupted: false,
            tool: tool.into(),
            project: String::new(),
            detail: String::new(),
            bg: 0,
            window: 0,
            host: String::new(),
            org: String::new(),
            plan: None,
            step: None,
            arg_keys: String::new(),
            tool_use_id: String::new(),
            agent: String::new(),
        }
    }

    #[test]
    fn background_stop_and_late_results() {
        let mut stop = parse_hook(
            br#"{"session_id":"s","hook_event_name":"Stop","bg":2,"bg_label":"scan api"}"#,
        )
        .unwrap();
        for source in [Source::Claude, Source::Codex] {
            let mut a = Activity::default();
            stop.source = source;
            let tool = |hook| Event {
                source,
                ..ev("s", hook, "Bash")
            };
            a.apply(&tool(Hook::PreToolUse), 1);
            a.apply(&stop, 2);
            assert_eq!(
                a.lines(Lang::Tr),
                Some((Kind::Done, "Bitti · 2 arka planda\nscan api".into()))
            );
            assert_eq!(
                a.verbose_lines(Lang::En, None, 2, false),
                Some((Kind::Done, "Done · 2 in background\nscan api".into(), false))
            );
            let cut =
                br#"{"session_id":"s","hook_event_name":"PostToolUseFailure","interrupt":"1"}"#;
            let mut interrupted = parse_hook(cut).unwrap();
            interrupted.source = source;
            a.apply(&interrupted, 3);
            assert_eq!(
                a.lines(Lang::En).unwrap().1,
                "Done · 2 in background\nscan api"
            );
            for end in [Hook::Stop, Hook::StopFailure] {
                a.apply(&tool(Hook::PreToolUse), 3);
                a.apply(&tool(end), 4);
                let before = a.clone();
                for late in [Hook::PostToolUse, Hook::PostToolUseFailure] {
                    a.apply(&tool(late), 5);
                    assert_eq!(a, before);
                }
                assert!(a.top().unwrap().open.is_empty());
                a.apply(&tool(Hook::PreToolUse), 6);
                assert!(a.has_working(source));
            }
            a.apply(&stop, 7);
            a.apply(&tool(Hook::UserPromptSubmit), 8);
            assert_eq!(a.lines(Lang::En), Some((Kind::Working, "Thinking…".into())));
            a.apply(&stop, 9);
            a.apply(&tool(Hook::Stop), 10);
            assert_eq!(a.lines(Lang::En), Some((Kind::Done, "Done".into())));
        }
    }

    #[test]
    fn tool_duration_permission_and_expiry() {
        let mut a = Activity::default();
        a.apply(&ev("s", Hook::PreToolUse, "Bash"), 0);
        assert_eq!(a.shown_tool_minutes(30), None);
        assert_eq!(a.shown_tool_minutes(31), Some(1));
        assert_eq!(
            a.verbose_lines(Lang::Tr, None, 120, false).unwrap().1,
            "Bash… · 2 dk"
        );
        assert!(!a.prune(WORKING_STALE_SEC));
        assert!(!a.prune(WAITING_STALE_SEC - 1));
        assert!(a.prune(WAITING_STALE_SEC));
        a.apply(&ev("s", Hook::PreToolUse, "Bash"), 0);
        a.apply(&ev("s", Hook::Notification, ""), 1);
        assert_eq!(
            a.verbose_lines(Lang::En, None, 120, false).unwrap().1,
            "Waiting for input\nBash"
        );
    }

    #[test]
    fn permission_wait_keeps_the_asking_tool() {
        let mut a = Activity::default();
        a.apply(&ev("s", Hook::PreToolUse, "Bash"), 1);
        a.apply(&ev("s", Hook::Notification, ""), 2);
        let mut sub = ev("s", Hook::PreToolUse, "Read");
        sub.agent = "sub1".into();
        a.apply(&sub, 10);
        assert_eq!(
            a.verbose_lines(Lang::En, None, 10, false).unwrap().1,
            "Waiting for input\nBash"
        );
    }

    #[test]
    fn panel_lists_sessions_by_priority() {
        let mut a = Activity::default();
        for (i, id) in ["d1", "d2", "d3", "d4"].into_iter().enumerate() {
            a.apply(&ev(id, Hook::Stop, ""), i as i64);
        }
        let mut w = ev("w", Hook::UserPromptSubmit, "");
        w.project = "low-mon-itor".into();
        w.plan = Some(vec!["oku".into(), "yaz".into()]);
        w.step = Some(Step::At(2));
        a.apply(&w, 100);
        let mut agent = ev("w", Hook::PreToolUse, "Agent");
        (agent.tool_use_id, agent.detail) = ("t1".into(), "API taraması".into());
        a.apply(&agent, 160);
        a.apply(&ev("q", Hook::PreToolUse, "AskUserQuestion"), 170);

        let p = a.panel(Lang::Tr, 225, false);
        let kinds: Vec<_> = p.iter().map(|r| r.kind).collect();
        use Kind::*;
        assert_eq!(kinds, [Waiting, Working, Done, Done, Done]); // en eski biten (d1) yok
        assert_eq!(p[1].head, "low-mon");
        assert_eq!(p[1].status, "Agent… · Adım 2/2 · yaz · API taraması");
        assert_eq!(p[1].elapsed, "2 dk"); // tur başından; son olaydan değil
        assert_eq!(p[0].elapsed, "55 sn");
        assert_eq!(p[1].agents, [("API taraması".into(), "1 dk".into())]);
        let p = a.panel(Lang::Tr, 225, true);
        assert_eq!(p[1].agents, [("1 alt ajan".into(), String::new())]);
    }

    #[test]
    fn panel_click_finds_its_own_session() {
        let mut a = Activity::default();
        let mut stop = ev("a", Hook::Stop, "");
        stop.window = 7;
        a.apply(&stop, 1);
        a.apply(&ev("b", Hook::Stop, ""), 2);
        a.apply(&ev("c", Hook::UserPromptSubmit, ""), 3);
        let key = |a: &Activity, id: &str| a.sessions.iter().find(|s| s.id == id).unwrap().key;
        let (ka, kc) = (key(&a, "a"), key(&a, "c"));
        assert_eq!(a.only(ka).shown_window(), Some(7)); // balonda "b" öndeydi
        assert!(!a.dismiss(kc, 4) && a.dismiss(ka, 4));
        assert!(!a.dismiss(ka, 4)); // kapanmış satıra ikinci tık
        assert_eq!(a.sessions.len(), 2);
        // kapanan oturumun numarası yeniden kullanılmaz
        a.apply(&ev("d", Hook::Stop, ""), 5);
        assert_ne!(key(&a, "d"), ka);
    }

    #[test]
    fn dismiss_tool_failure_keeps_session() {
        let mut a = Activity::default();
        a.apply(&ev("s", Hook::PreToolUse, "Bash"), 1);
        a.apply(&ev("s", Hook::PostToolUseFailure, "Bash"), 2);
        assert!(a.dismiss_shown(WORKING_STALE_SEC + 3));
        assert!(!a.prune(WORKING_STALE_SEC + 3));
        assert_eq!(a.current(), Some((Kind::Working, &Label::Thinking)));
        assert_eq!(a.top().unwrap().last, "Bash");
        assert!(a.top().unwrap().detail.is_empty());
    }

    #[test]
    fn tracks_parallel_agents_by_tool_use_id() {
        let mut a = Activity::default();
        let mut e1 = ev("s1", Hook::PreToolUse, "Agent");
        e1.tool_use_id = "u1".into();
        e1.detail = "scan api".into();
        let mut e2 = ev("s1", Hook::PreToolUse, "Task");
        e2.tool_use_id = "u2".into();
        e2.detail = "read docs".into();
        a.apply(&e1, 100);
        a.apply(&e2, 105);
        assert_eq!(a.shown_agents().len(), 2);
        assert!(
            a.verbose_lines(Lang::En, None, 105, false)
                .unwrap()
                .1
                .ends_with("\n2 subagent(s) · read docs")
        );
        assert!(
            a.verbose_lines(Lang::Tr, None, 105, true)
                .unwrap()
                .1
                .ends_with("\n2 alt ajan")
        );
        // Out-of-order completion by tool_use_id
        let mut d1 = ev("s1", Hook::PostToolUse, "Agent");
        d1.tool_use_id = "u1".into();
        a.apply(&d1, 110);
        assert_eq!(a.shown_agents().len(), 1);
        assert_eq!(a.shown_agents()[0].id, "u2");
        assert_eq!(a.shown_agents()[0].label, "read docs");
        // Stop clears remaining open agents
        a.apply(&ev("s1", Hook::Stop, ""), 120);
        assert!(a.shown_agents().is_empty());
        // Stale agent is pruned even while session stays alive
        a.apply(&e2, 200);
        a.apply(
            &ev("s1", Hook::UserPromptSubmit, ""),
            200 + WORKING_STALE_SEC - 10,
        );
        assert!(a.has_stale(200 + WORKING_STALE_SEC));
        assert!(a.prune(200 + WORKING_STALE_SEC));
        assert!(a.shown_agents().is_empty());
    }

    fn plan_ev(session: &str, plan: Option<&[&str]>, step: Option<Step>) -> Event {
        let mut e = ev(session, Hook::PreToolUse, "mcp__ccd_turn__update_plan");
        e.plan = plan.map(|p| p.iter().map(|s| s.to_string()).collect());
        e.step = step;
        e
    }

    fn step_of(a: &Activity) -> Option<(usize, usize, String)> {
        a.shown_step().map(|(i, n, t)| (i, n, t.to_string()))
    }

    #[test]
    fn plan_state_machine() {
        let mut a = Activity::default();
        a.apply(&ev("s", Hook::UserPromptSubmit, ""), 1);
        assert_eq!(step_of(&a), None);
        // items: 2. adım sürüyor
        a.apply(
            &plan_ev("s", Some(&["Bak", "Kodla", "Test"]), Some(Step::At(2))),
            2,
        );
        assert_eq!(step_of(&a), Some((1, 3, "Kodla".into())));
        // araç ve düşünme adımı silmez
        a.apply(&ev("s", Hook::PostToolUse, "mcp__ccd_turn__update_plan"), 3);
        a.apply(&ev("s", Hook::PreToolUse, "Bash"), 4);
        a.apply(&ev("s", Hook::PostToolUse, "Bash"), 5);
        assert_eq!(step_of(&a), Some((1, 3, "Kodla".into())));
        // advance: metin yok, liste tray'de
        a.apply(&plan_ev("s", None, Some(Step::Next)), 6);
        assert_eq!(step_of(&a), Some((2, 3, "Test".into())));
        // tur biter, devam turunda plan korunur
        a.apply(&ev("s", Hook::Stop, ""), 7);
        a.apply(&ev("s", Hook::UserPromptSubmit, ""), 8);
        assert_eq!(step_of(&a), Some((2, 3, "Test".into())));
        // son adımdan sonra advance → sürmekte olan yok; yeniden advance da yok
        a.apply(&plan_ev("s", None, Some(Step::Next)), 9);
        assert_eq!(step_of(&a), None);
        a.apply(&plan_ev("s", None, Some(Step::Next)), 10);
        assert_eq!(step_of(&a), None);
        // start N; liste dışı ve 0 → yok
        a.apply(&plan_ev("s", None, Some(Step::At(1))), 11);
        assert_eq!(step_of(&a), Some((0, 3, "Bak".into())));
        a.apply(&plan_ev("s", None, Some(Step::At(9))), 12);
        assert_eq!(step_of(&a), None);
        a.apply(&plan_ev("s", None, Some(Step::At(3))), 13);
        a.apply(&plan_ev("s", None, Some(Step::At(0))), 14);
        assert_eq!(step_of(&a), None);
        // yeni liste eskisini ve sırayı değiştirir; adımsız liste → yok
        a.apply(&plan_ev("s", Some(&["A", "B"]), Some(Step::At(1))), 15);
        assert_eq!(step_of(&a), Some((0, 2, "A".into())));
        a.apply(&plan_ev("s", Some(&["X"]), None), 16);
        assert_eq!(step_of(&a), None);
        // oturumlar ayrı: başka oturumun advance'ı bu planı ilerletmez
        a.apply(&plan_ev("s", Some(&["A", "B"]), Some(Step::At(1))), 17);
        a.apply(&plan_ev("t", None, Some(Step::Next)), 18);
        a.apply(&ev("t", Hook::Stop, ""), 19);
        assert_eq!(step_of(&a), Some((0, 2, "A".into())));
        // SessionEnd planı oturumla düşürür
        a.apply(&ev("s", Hook::SessionEnd, ""), 20);
        a.apply(&ev("s", Hook::UserPromptSubmit, ""), 21);
        assert_eq!(step_of(&a), None);
    }

    #[test]
    fn verbose_lines_keep_step_and_last_tool() {
        let mut a = Activity::default();
        let mut p = ev("s", Hook::UserPromptSubmit, "");
        p.project = "lowmonitor".into();
        a.apply(&p, 1);
        a.apply(&plan_ev("s", Some(&["Bak", "Kodla"]), Some(Step::At(2))), 2);
        let mut edit = ev("s", Hook::PreToolUse, "Edit");
        edit.detail = "ui.rs".into();
        a.apply(&edit, 3);
        // araç sürerken: bugünkü ayrıntı
        assert_eq!(
            a.verbose_lines(Lang::Tr, None, 3, false),
            Some((
                Kind::Working,
                "lowmonitor\nEdit…\nAdım 2/2 · Kodla\nui.rs".into(),
                false
            ))
        );
        // düşünürken: adım ve son araç kalır
        a.apply(&ev("s", Hook::PostToolUse, "Edit"), 4);
        assert_eq!(
            a.verbose_lines(Lang::En, None, 4, false).map(|v| v.1),
            Some("lowmonitor\nThinking…\nStep 2/2 · Kodla\nlast: Edit · ui.rs".into())
        );
        // compact görünüm değişmez
        assert_eq!(
            a.lines(Lang::Tr),
            Some((Kind::Working, "lowmonitor\nDüşünüyor…".into()))
        );
        // plan aracı ve soru son aracı ezmez; tur başı siler
        a.apply(&plan_ev("s", None, Some(Step::At(1))), 5);
        a.apply(&ev("s", Hook::PreToolUse, "AskUserQuestion"), 6);
        a.apply(&ev("s", Hook::PostToolUse, "AskUserQuestion"), 7);
        assert!(
            a.verbose_lines(Lang::Tr, None, 7, false)
                .unwrap()
                .1
                .ends_with("Adım 1/2 · Bak\nson: Edit · ui.rs")
        );
        a.apply(&ev("s", Hook::Stop, ""), 8);
        a.apply(&ev("s", Hook::UserPromptSubmit, ""), 9);
        assert_eq!(
            a.verbose_lines(Lang::Tr, None, 9, false).map(|v| v.1),
            Some("lowmonitor\nDüşünüyor…\nAdım 1/2 · Bak".into())
        );
        // boş adım metni (hook'ta uzun adım yer tutucusu): yalnız sayaç
        a.apply(&plan_ev("s", Some(&["", "B"]), Some(Step::At(1))), 10);
        assert!(
            a.verbose_lines(Lang::Tr, None, 10, false)
                .unwrap()
                .1
                .ends_with("\nAdım 1/2")
        );
    }

    #[test]
    fn step_frames_type_then_scroll() {
        // kısa metin: 4 karede açılır, sonra durur
        assert_eq!(step_frame("abcdefgh", Some(0)), ("ab".into(), true));
        assert_eq!(step_frame("abcdefgh", Some(2)), ("abcdef".into(), true));
        assert_eq!(step_frame("abcdefgh", Some(3)), ("abcdefgh".into(), false));
        assert_eq!(step_frame("abcdefgh", Some(99)), ("abcdefgh".into(), false));
        assert_eq!(step_frame("", Some(0)), (String::new(), false));
        // uzun metin: ilk pencere yazılır, bekler, sonra karakter karakter kayar ve döner
        let long: String = ('a'..='z').chain('A'..='J').collect(); // 36 karakter
        let head: String = long.chars().take(STEP_VIEW).collect();
        assert_eq!(step_frame(&long, Some(3)), (head.clone(), true));
        let hold = (TYPE_FRAMES + HOLD_FRAMES) as u32;
        assert_eq!(step_frame(&long, Some(hold)), (head, true));
        let (t, more) = step_frame(&long, Some(hold + 1));
        assert!(more && t.starts_with("bcd") && t.chars().count() == STEP_VIEW);
        let cycle = (36 + GAP) as u32;
        assert_eq!(
            step_frame(&long, Some(hold + 5)),
            step_frame(&long, Some(hold + 5 + cycle))
        );
        let (t, _) = step_frame(&long, Some(hold + 34));
        assert!(t.starts_with("IJ   ab"), "{t}");
        // iki tur sonra durur
        assert!(step_frame(&long, Some(hold + 2 * cycle - 1)).1);
        assert_eq!(
            step_frame(&long, Some(hold + 2 * cycle)),
            step_frame(&long, None)
        );
        // animasyonsuz: kesik
        let (t, more) = step_frame(&long, None);
        assert!(!more && t.chars().count() == STEP_VIEW && t.ends_with('…'));
        // çok baytlı karakter güvenli
        assert_eq!(step_frame("çğış", Some(1)).0, "çğ");
    }

    #[test]
    fn parses_plan_fields() {
        let doc = br#"{"hook_event_name":"PreToolUse","session_id":"s","tool_name":"TodoWrite","plan":["Bak","Kodla \"x\"",""],"step":"2"}"#;
        let e = parse_hook(doc).unwrap();
        assert_eq!(
            e.plan,
            Some(vec!["Bak".into(), "Kodla \"x\"".into(), String::new()])
        );
        assert_eq!(e.step, Some(Step::At(2)));
        let adv = br#"{"hook_event_name":"PreToolUse","session_id":"s","step":"+"}"#;
        let e = parse_hook(adv).unwrap();
        assert_eq!((e.plan, e.step), (None, Some(Step::Next)));
        // bozuk adım, dizi olmayan plan → yok sayılır; uzun adım kırpılır
        let bad = br#"{"hook_event_name":"PreToolUse","session_id":"s","plan":"x","step":"-1"}"#;
        let e = parse_hook(bad).unwrap();
        assert_eq!((e.plan, e.step), (None, None));
        let long = format!(
            r#"{{"hook_event_name":"PreToolUse","session_id":"s","plan":["{}"],"step":"1"}}"#,
            "a".repeat(200)
        );
        let e = parse_hook(long.as_bytes()).unwrap();
        assert_eq!(e.plan.unwrap()[0].chars().count(), STEP_MAX);
        // arg_keys: yalnız ad karakterleri
        let ok = br#"{"source":"antigravity","hook_event_name":"PostToolUse","session_id":"s","tool_name":"task_boundary","arg_keys":"TaskName,TaskStatus"}"#;
        assert_eq!(parse_hook(ok).unwrap().arg_keys, "TaskName,TaskStatus");
        let bad = br#"{"hook_event_name":"PostToolUse","session_id":"s","arg_keys":"a b,c"}"#;
        assert_eq!(parse_hook(bad).unwrap().arg_keys, "");
    }

    #[test]
    fn org_is_validated() {
        let ok = br#"{"hook_event_name":"UserPromptSubmit","session_id":"c","org":"11111111-2222-4333-8444-555555555555"}"#;
        assert_eq!(
            parse_hook(ok).unwrap().org,
            "11111111-2222-4333-8444-555555555555"
        );
        let bad = br#"{"hook_event_name":"UserPromptSubmit","session_id":"c","org":"../../x-2222-4333-8444-555555555555"}"#;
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
            parse_hook(br#"{"hook_event_name":"UnknownEvent","session_id":"s"}"#),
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
        assert!(!a.dismiss_shown(7));
        a.apply(&ev("c", Hook::SessionEnd, ""), 8);
        assert!(a.dismiss_shown(8));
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
        assert!(a.dismiss_shown(121 + WAITING_STALE_SEC * 10));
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

    /// İzin isteminde yalnız isteyenin olayı beklemeyi kapatır (ADR-0075).
    #[test]
    fn permission_prompt_survives_other_agents() {
        let by = |hook, agent: &str| Event {
            agent: agent.into(),
            ..ev("s", hook, "Bash")
        };
        let waiting = Some((Kind::Waiting, &Label::Input));
        let mut a = Activity::default();
        a.apply(&ev("s", Hook::UserPromptSubmit, ""), 1);
        // isteyen ana ajan: alt ajanın başlayan ve biten araçları silmez
        a.apply(&by(Hook::PreToolUse, ""), 2);
        a.apply(&ev("s", Hook::Notification, ""), 3);
        for h in [Hook::PreToolUse, Hook::PostToolUse, Hook::PreToolUse] {
            a.apply(&by(h, "x"), 9);
            assert_eq!(a.current(), waiting);
        }
        a.apply(&by(Hook::PostToolUse, ""), 10);
        assert!(!a.any_waiting());
        // isteyen alt ajan: ana ajan arka planda sürer, onaydan sonra kapanır
        a.apply(&by(Hook::PreToolUse, "y"), 11);
        a.apply(&ev("s", Hook::Notification, ""), 12);
        a.apply(&by(Hook::PreToolUse, ""), 20);
        a.apply(&by(Hook::PostToolUse, ""), 21);
        assert_eq!(a.current(), waiting);
        a.apply(&by(Hook::PostToolUse, "y"), 22);
        assert!(!a.any_waiting());
        // bildirim, isteyenin başlangıcını geçti
        a.apply(&ev("s", Hook::Notification, ""), 30);
        a.apply(&by(Hook::PreToolUse, "z"), 30);
        assert_eq!(a.current(), waiting);
        a.apply(&by(Hook::PostToolUse, "z"), 40);
        assert!(!a.any_waiting());
    }

    /// Soru, başka araçların olaylarıyla değil yanıtla (ya da Esc / yeni istemle) kapanır.
    #[test]
    fn question_survives_other_tools_until_answered() {
        let mut a = Activity::default();
        a.apply(&ev("s", Hook::UserPromptSubmit, ""), 1);
        for end in [
            "PostToolUse",
            "PostToolUseFailure",
            "Interrupt",
            "UserPromptSubmit",
        ] {
            a.apply(&ev("s", Hook::PreToolUse, "AskUserQuestion"), 2);
            for h in [
                Hook::PreToolUse,
                Hook::PostToolUse,
                Hook::PostToolUseFailure,
            ] {
                let agent = if h == Hook::PreToolUse { "x" } else { "" };
                let e = Event {
                    agent: agent.into(),
                    ..ev("s", h, "Read")
                };
                a.apply(&e, 3);
                assert_eq!(a.current(), Some((Kind::Waiting, &Label::Question)));
            }
            let json = format!(
                r#"{{"hook_event_name":"{end}","session_id":"s","tool_name":"AskUserQuestion"}}"#
            );
            a.apply(&parse_hook(json.as_bytes()).unwrap(), 4);
            assert!(!a.any_waiting(), "{end}");
        }
        // reddedilen soru: bitiş olayı yok, ana ajan sürüyor
        a.apply(&ev("s", Hook::PreToolUse, "AskUserQuestion"), 5);
        a.apply(&ev("s", Hook::PreToolUse, "Read"), 6);
        assert!(!a.any_waiting());
    }

    #[test]
    fn title_from_desktop_record() {
        let t = |s: &str| record_title(s.as_bytes());
        // worktree'de gerçek proje; kaydın kendi `originCwd`'si de worktree olabilir
        assert_eq!(
            t(
                r#"{"cwd":"E:\\p\\komur-ton-saat\\.claude\\worktrees\\reverent-hawking-4722a7","originCwd":"E:\\p\\komur-ton-saat","title":"x"}"#
            ),
            Some("komur-ton-saat".into())
        );
        assert_eq!(
            t(r#"{"originCwd":"E:\\p\\laptop-holder\\.claude\\worktrees\\ecstatic-saha-a2"}"#),
            Some("laptop-holder".into())
        );
        assert_eq!(
            t(
                r#"{"originCwd":"C:\\d\\scratch-workspaces\\a\\b\\scratch-2026-12-20-e5","title":"Yerel model"}"#
            ),
            Some("Yerel model".into())
        );
        assert_eq!(t(r#"{"title":"x"}"#), None);
        assert_eq!(t("bozuk"), None);
        // başlık sonraki olaylarda klasör adına dönmez
        let mut a = Activity::default();
        a.apply(&ev("a", Hook::UserPromptSubmit, ""), 1);
        a.set_title("a", "komur-ton-saat".into());
        let mut e = ev("a", Hook::PreToolUse, "Bash");
        e.project = "reverent-hawking-4722a7".into();
        a.apply(&e, 2);
        assert_eq!(a.lines(Lang::Tr).unwrap().1, "komur-ton-saat\nBash…");
    }

    #[test]
    fn done_is_reachable_while_another_works() {
        let mut a = Activity::default();
        let mut stop = ev("work", Hook::Stop, "");
        (stop.window, stop.org) = (7, "org2".into());
        a.apply(&ev("home", Hook::UserPromptSubmit, ""), 1);
        a.apply(&stop, 2);
        a.apply(&ev("home", Hook::PreToolUse, "Bash"), 3);
        let (w, alert) = (a.split(true), a.split(false));
        assert_eq!(w.current().map(|c| c.0), Some(Kind::Working));
        assert_eq!(w.shown_window(), None);
        assert_eq!(alert.current(), Some((Kind::Done, &Label::Done)));
        assert_eq!(
            (alert.shown_window(), alert.shown_org()),
            (Some(7), Some("org2"))
        );
        // bekleyen "bitti"nin önünde, sıradaki sayılır; tık bekleyeni silmez, sonra "bitti"yi siler
        a.apply(&ev("ask", Hook::PreToolUse, "AskUserQuestion"), 4);
        assert_eq!(
            a.split(false).lines(Lang::En),
            Some((Kind::Waiting, "+1 session(s)\nWaiting for answer".into()))
        );
        assert!(!a.dismiss_shown(4));
        a.apply(&ev("ask", Hook::SessionEnd, ""), 5);
        assert!(a.dismiss_shown(5));
        assert!(a.split(false).is_empty() && !a.split(true).is_empty());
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
        assert!(!a.has_stale(WORKING_STALE_SEC - 1));
        assert!(!a.prune(WORKING_STALE_SEC - 1));
        assert!(a.has_stale(WORKING_STALE_SEC));
        assert!(a.prune(WORKING_STALE_SEC));
        assert!(!a.has_stale(WORKING_STALE_SEC));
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

    #[test]
    fn opencode_done_lingers_then_drops() {
        let mut a = Activity::default();
        let mut stop = ev("oc", Hook::Stop, "");
        stop.source = Source::OpenCode;
        a.apply(&stop, 100);
        a.apply(&ev("cl", Hook::Stop, ""), 100);
        assert!(!a.has_stale(100 + OC_DONE_SEC - 1));
        assert!(a.prune(100 + OC_DONE_SEC));
        assert_eq!(a.shown_source(), Some(Source::Claude));
    }

    #[test]
    fn codex_done_survives_session_end() {
        let mut a = Activity::default();
        let cx = |hook| {
            let mut e = ev("cx", hook, "");
            e.source = Source::Codex;
            e
        };
        a.apply(&cx(Hook::UserPromptSubmit), 1);
        a.apply(&cx(Hook::Stop), 2);
        a.apply(&cx(Hook::SessionEnd), 3);
        assert_eq!(a.current().map(|c| c.0), Some(Kind::Done));
        // çalışırken gelen `SessionEnd` (alt ajan bitişi) oturumu düşürür
        a.apply(&cx(Hook::UserPromptSubmit), 4);
        a.apply(&cx(Hook::SessionEnd), 5);
        assert!(a.is_empty());
    }

    #[test]
    fn counts_working_waiting_done() {
        let mut a = Activity::default();
        for (s, h) in [
            ("w", Hook::UserPromptSubmit),
            ("f", Hook::PostToolUseFailure),
            ("q", Hook::UserPromptSubmit),
            ("q", Hook::Notification),
            ("d", Hook::UserPromptSubmit),
            ("d", Hook::Stop),
            ("e", Hook::StopFailure),
        ] {
            a.apply(&ev(s, h, ""), 1);
        }
        assert_eq!(a.counts(Source::Claude, |_| true), [2, 1, 1]);
        assert_eq!(a.counts(Source::Codex, |_| true), [0, 0, 0]);
        assert_eq!(a.counts(Source::Claude, |o| !o.is_empty()), [0, 0, 0]);
    }
}
