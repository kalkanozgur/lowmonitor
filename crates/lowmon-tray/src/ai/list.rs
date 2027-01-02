//! Oturum listesi (ADR-0104): AI bloğunun üstündeki tek pencere. Dururken en önemli üç oturum; fare blokta
//! bekleyince aynı yerde hepsi, alt ajanlarıyla. En önemli satır en altta, bloğa en yakın.
use super::*;
use lowmon_ai::activity::{self, Kind, REST_ROWS, Source};
use lowmon_taskbar::PanelRow;

/// Yalnız liste ekrandayken (ya da fare izlenirken) kurulu
pub const TIMER_LIST: usize = 0xAA;
/// Fare izlenirken; dururken `REST_MS` süreleri tazeler ve tam ekranı yoklar. İçerik aynıysa çizim yok
const TRACK_MS: u32 = 100;
const REST_MS: u32 = 1000;
/// İzlerken satırlar bu kadar tikte bir tazelenir
const REFRESH_TICKS: u32 = 10;
/// Fare bu kadar tik dışarıdaysa küçülür: blokla liste arasındaki boşluk geçilebilsin
const CLOSE_TICKS: u32 = 4;
/// Büyükken en çok oturum satırı; `AGENTS_UPTO`'dan kalabalıksa alt ajanlar tek satırda sayılır
const ROWS_MAX: usize = 10;
const AGENTS_UPTO: usize = 6;
/// Hook kurulumundan sonraki deneme satırının süresi
const TEST_SEC: i64 = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Büyük
    Open,
    /// Küçük, imleç satırlarda: yalnız vurgu izlenir
    Watch,
    /// Tıkla küçüldü: fare çıkmadan yeniden büyümez
    Muted,
}

#[derive(Clone, Copy)]
struct Track {
    mode: Mode,
    ticks: u32,
    away: u32,
}

thread_local! {
    static TRACK: std::cell::Cell<Option<Track>> = const { std::cell::Cell::new(None) };
    /// Büyük listedeki oturumların sırası: tam tıklanırken satırlar yer değiştirmesin
    static ORDER: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// Kurulu zamanlayıcının süresi (ms); 0 = yok
    static PERIOD: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Deneme satırı bu ana dek görünür (Unix s)
    static TEST_UNTIL: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

fn is_open() -> bool {
    TRACK.get().is_some_and(|t| t.mode == Mode::Open)
}

fn track(mode: Mode) {
    TRACK.set(Some(Track {
        mode,
        ticks: 0,
        away: 0,
    }));
    refresh();
}

/// Fare blokta durdu: liste büyür. Ayar kapalıysa ya da oturum yoksa iş yok.
pub(super) fn list_hover(block: usize) {
    let free = TRACK.get().is_none_or(|t| t.mode == Mode::Watch);
    if block >= BLOCK && free && BUBBLE.get() && ACTIVITY.with_borrow(|a| !a.is_empty()) {
        ORDER.take();
        track(Mode::Open);
    }
}

/// Fare küçük listede durdu: satır vurgusu izlenir.
pub(super) fn list_watch() {
    if TRACK.get().is_none() {
        track(Mode::Watch);
    }
}

/// Tıktan sonra küçülür ve fare çıkana dek büyümez; büyümeden tıklanan AI bloğunda da (bekleme olayı
/// tıktan sonra gelir). Sistem bloğunda iş yok.
pub(super) fn list_close(block: usize) {
    if block >= BLOCK || TRACK.get().is_some() {
        track(Mode::Muted);
    }
}

/// Satır vurgusunu imlece uydurur; dönüş: imleç listede ya da bir AI bloğunda mı.
pub(super) fn list_pointer() -> bool {
    BAR.with_borrow_mut(|b| b.as_mut().is_some_and(|b| b.list_track(BLOCK)))
}

/// `TIMER_LIST`: fareyi izler, satırları tazeler, fare çıkınca küçültür.
pub fn list_tick() {
    let over = list_pointer();
    let Some(mut t) = TRACK.get() else {
        return refresh();
    };
    t.ticks += 1;
    t.away = if over { 0 } else { t.away + 1 };
    let due = t.ticks.is_multiple_of(REFRESH_TICKS);
    let keep = t.away < CLOSE_TICKS && !(due && user_away());
    TRACK.set(keep.then_some(t));
    if due || !keep {
        refresh();
    }
}

/// Güncel etkinliği listeye ve simge zamanlayıcısına yazar.
pub(super) fn show_activity() {
    refresh();
    sync_blink();
}

fn refresh() {
    let open = is_open();
    let light = lowmon_taskbar::light_theme();
    let rows = if !SHOW.get() || !BUBBLE.get() {
        Vec::new()
    } else if open {
        open_rows(light)
    } else {
        rest_rows(light)
    };
    let period = match (TRACK.get(), rows.is_empty()) {
        (Some(_), _) => TRACK_MS,
        (None, false) => REST_MS,
        (None, true) => 0,
    };
    BAR.with_borrow_mut(|b| {
        if let Some(b) = b {
            b.list(BLOCK, rows, open);
        }
    });
    if PERIOD.replace(period) == period {
        return; // sık gelen olaylar zamanlayıcıyı başa sarmasın
    }
    let owner = OWNER.get() as HWND;
    // SAFETY: kendi penceremiz ve zamanlayıcımız.
    unsafe {
        if period > 0 {
            SetTimer(owner, TIMER_LIST, period, None);
        } else {
            KillTimer(owner, TIMER_LIST);
        }
    }
}

/// Gösterge kalktı: zamanlayıcı durur, izleme unutulur; sonraki `show_activity` yeniden kurar.
pub(super) fn list_stop() {
    TRACK.set(None);
    PERIOD.set(0);
    // SAFETY: kendi zamanlayıcımız.
    unsafe { KillTimer(OWNER.get() as HWND, TIMER_LIST) };
}

fn sessions(count_only: bool) -> Vec<activity::PanelRow> {
    ACTIVITY.with_borrow(|a| a.panel(text::lang(), now(), count_only))
}

fn rest_rows(light: bool) -> Vec<PanelRow> {
    let mut list = sessions(true);
    if list.is_empty() && now() < TEST_UNTIL.get() {
        return vec![test_row(light)];
    }
    let more = list.len().saturating_sub(REST_ROWS);
    list.truncate(REST_ROWS);
    for r in &mut list {
        r.agents.clear(); // durum metni yeter: küçük liste üç satırı aşmasın
    }
    rows_of(&list, more, light)
}

fn open_rows(light: bool) -> Vec<PanelRow> {
    let mut list = sessions(AGENT_COUNT_ONLY.get());
    if list.len() > AGENTS_UPTO {
        list = sessions(true); // kalabalıkta alt ajanlar yalnız sayı: liste ekrana sığsın
    }
    let more = list.len().saturating_sub(ROWS_MAX);
    list.truncate(ROWS_MAX); // sıra öncelikli: düşen en az önemli olan
    ORDER.with_borrow_mut(|o| keep_order(&mut list, o));
    rows_of(&list, more, light)
}

/// Görünen oturumlar yerinde kalır, yeni gelen sona (ekranda en üste) eklenir: liste alttan sabit, yukarı uzar.
pub(super) fn keep_order(list: &mut [activity::PanelRow], order: &mut Vec<usize>) {
    let at = |r: &activity::PanelRow| order.iter().position(|k| *k == r.key);
    list.sort_by_key(|r| at(r).unwrap_or(usize::MAX));
    *order = list.iter().map(|r| r.key).collect();
}

/// Hook kurulumundan sonra olayların görüneceği yeri gösteren satır (issue #101). Liste kapalıysa ya da AI
/// bloğu gizliyse `false`; gerçek oturum varsa o görünür.
pub(super) fn test_bubble() -> bool {
    if !BUBBLE.get() || !SHOW.get() {
        return false;
    }
    TEST_UNTIL.set(now() + TEST_SEC);
    refresh();
    true
}

fn test_row(light: bool) -> PanelRow {
    let text = tr(
        "Hook'lar kuruldu · Claude Code'u yeniden başlatın",
        "Hooks installed · restart Claude Code",
    );
    let rgb = color(Level::Normal, light);
    PanelRow {
        cells: ["", "LowMonitor", text, "", ""].map(|t| Line {
            text: t.into(),
            rgb,
        }),
        ..Default::default()
    }
}

/// Listenin renkleri: zemini opak olduğundan gösterge paletinden ayrı, vurgulu satırda da ≥ 4,5:1.
pub(super) fn panel_rgb(kind: Option<Kind>, light: bool) -> u32 {
    let (dark_rgb, light_rgb) = match kind {
        Some(Kind::Waiting) => (0xF5AE45, 0x7A4A00),
        Some(Kind::Error) => (0xFF8A8A, 0xA81E12),
        Some(Kind::Working) => (0xFFE082, 0x6B5300),
        Some(Kind::Done) => (0x66BB6A, 0x22652A),
        None => (0xB8B8B8, 0x505050), // ikincil yazı
    };
    if light { light_rgb } else { dark_rgb }
}

/// Tık ne yapar (`on_bar` `EV_PANEL`): açar ve biten / hatalı kaydı listeden düşürür.
pub(super) fn hint_of(r: &activity::PanelRow) -> &'static str {
    match (r.openable, matches!(r.kind, Kind::Done | Kind::Error)) {
        (true, false) => tr("Aç", "Open"),
        (true, true) => tr("Aç · kaldır", "Open · dismiss"),
        (false, true) => tr("Kaldır", "Dismiss"),
        (false, false) => tr("Pencere yok", "No window"),
    }
}

/// Ekran satırları, yukarıdan aşağı: sığmayan oturum sayısı, sonra oturumlar (`list`in ilki en altta),
/// her birinin altında alt ajanları.
pub(super) fn rows_of(list: &[activity::PanelRow], more: usize, light: bool) -> Vec<PanelRow> {
    let (normal, dim) = (color(Level::Normal, light), panel_rgb(None, light));
    let line = |text: &str, rgb| Line {
        text: text.into(),
        rgb,
    };
    let mut rows = Vec::new();
    if more > 0 {
        let text = format!("+{more} {}", tr("oturum", "session(s)"));
        rows.push(PanelRow {
            cells: [
                Line::default(),
                line(&text, dim),
                Line::default(),
                Line::default(),
                Line::default(),
            ],
            agent: true,
            ..Default::default()
        });
    }
    for r in list.iter().rev() {
        let rgb = panel_rgb(Some(r.kind), light);
        // Durum renksiz de ayrılsın: her birinin şekli başka
        let (mark, head_rgb, status_rgb) = match r.kind {
            Kind::Waiting => ("◆", normal, rgb),
            Kind::Error => ("✕", normal, rgb),
            Kind::Working => ("⬤", normal, normal),
            Kind::Done => ("✓", dim, dim),
        };
        let source = match r.source {
            Source::Claude => "",
            Source::Antigravity => Provider::Gemini.name(),
            Source::Codex => Provider::Codex.name(),
            Source::OpenCode => Provider::OpenCode.name(),
        };
        let head = [r.head.as_str(), source]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let letter = (r.source == Source::Claude)
            .then(|| account_badge(&r.org))
            .flatten();
        rows.push(PanelRow {
            key: r.key,
            cells: [
                line(mark, rgb),
                line(&head, head_rgb),
                line(&r.status, status_rgb),
                line(&r.elapsed, dim),
                line(&letter.map(String::from).unwrap_or_default(), dim),
            ],
            hint: hint_of(r).into(),
            accent: matches!(r.kind, Kind::Waiting | Kind::Error).then_some(rgb),
            agent: false,
            pass: r.kind == Kind::Working,
        });
        rows.extend(r.agents.iter().map(|(text, time)| PanelRow {
            key: r.key,
            cells: [
                Line::default(),
                line(&format!("└ {text}"), dim),
                Line::default(),
                line(time, dim),
                Line::default(),
            ],
            agent: true,
            ..Default::default()
        }));
    }
    rows
}
