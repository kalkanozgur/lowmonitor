//! Oturum paneli (ADR-0068 Faz 2): AI bloğunda fareyle beklenince bütün oturumlar; satıra tık oturumu açar.
use super::*;
use lowmon_ai::activity::{self, Kind, Source};
use lowmon_taskbar::PanelRow;

/// Yalnız panel açıkken (ve kapatan tıktan sonra fare çıkana dek) kurulu
pub const TIMER_PANEL: usize = 0xAA;
const STEP_MS: u32 = 100;
/// Satırlar saniyede bir tazelenir; içerik aynıysa çizim yok
const REFRESH_TICKS: u32 = 10;
/// Fare bu kadar tik dışarıdaysa kapanır: blokla panel arasındaki boşluk geçilebilsin
const CLOSE_TICKS: u32 = 4;
/// En çok oturum satırı; bundan (`AGENTS_UPTO`) kalabalıksa alt ajanlar tek satırda sayılır
const ROWS_MAX: usize = 10;
const AGENTS_UPTO: usize = 6;

#[derive(Clone, Copy)]
struct Track {
    block: usize,
    ticks: u32,
    away: u32,
    /// Tıkla kapandı: fare bloktan çıkmadan yeniden açılmaz
    muted: bool,
}

thread_local! {
    static TRACK: std::cell::Cell<Option<Track>> = const { std::cell::Cell::new(None) };
    /// Açık paneldeki oturumların sırası: tam tıklanırken satırlar yer değiştirmesin
    static ORDER: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// Fare blokta durdu. Balon ayarı kapalıysa panel de yok.
pub(super) fn panel_hover(block: usize) {
    if block < BLOCK || !BUBBLE.get() || TRACK.get().is_some() {
        return;
    }
    ORDER.take();
    if refresh(block) {
        track(block, false);
    }
}

fn track(block: usize, muted: bool) {
    TRACK.set(Some(Track {
        block,
        ticks: 0,
        away: 0,
        muted,
    }));
    // SAFETY: kendi penceremiz.
    unsafe { SetTimer(OWNER.get() as HWND, TIMER_PANEL, STEP_MS, None) };
}

/// Tıktan sonra kapatır ve fare çıkana dek açtırmaz; panel açılmadan tıklanan AI bloğunda da
/// (bekleme olayı tıktan sonra gelir). Sistem bloğunda iş yok.
pub(super) fn panel_close(block: usize) {
    if block >= BLOCK || TRACK.get().is_some() {
        track(block, true);
        BAR.with_borrow_mut(|b| b.as_mut().map(Bar::panel_hide));
    }
}

/// `TIMER_PANEL`: fareyi izler, satırları tazeler, fare çıkınca kapatır.
pub fn panel_tick(hwnd: HWND) {
    let keep = TRACK.get().and_then(|mut t| {
        let (over, visible) = BAR.with_borrow_mut(|b| {
            b.as_mut().map_or((false, false), |b| {
                (b.panel_track(BLOCK), b.panel_visible())
            })
        });
        t.ticks += 1;
        t.away = if over { 0 } else { t.away + 1 };
        let mut keep = t.away < CLOSE_TICKS && (t.muted || visible);
        if keep && t.ticks.is_multiple_of(REFRESH_TICKS) {
            keep = !user_away() && (t.muted || refresh(t.block));
        }
        keep.then_some(t)
    });
    TRACK.set(keep);
    if keep.is_none() {
        BAR.with_borrow_mut(|b| b.as_mut().map(Bar::panel_hide));
        // SAFETY: kendi zamanlayıcımız.
        unsafe { KillTimer(hwnd, TIMER_PANEL) };
    }
}

/// Satırları yazar; panel ekrandaysa `true`.
fn refresh(block: usize) -> bool {
    let get = |count| ACTIVITY.with_borrow(|a| a.panel(text::lang(), now(), count));
    let mut list = get(AGENT_COUNT_ONLY.get());
    if list.len() > AGENTS_UPTO {
        list = get(true); // kalabalıkta alt ajanlar yalnız sayı: panel ekrana sığsın
    }
    let more = list.len().saturating_sub(ROWS_MAX);
    list.truncate(ROWS_MAX); // sıra öncelikli: düşen en az önemli olan
    ORDER.with_borrow_mut(|o| keep_order(&mut list, o));
    let light = lowmon_taskbar::light_theme();
    let rows = rows_of(&list, more, light);
    BAR.with_borrow_mut(|b| b.as_mut().is_some_and(|b| b.panel(block, rows)))
}

/// Görünen oturumlar yerinde kalır, yeni gelen en üste eklenir (panel alttan sabit, yukarı uzar).
pub(super) fn keep_order(list: &mut [activity::PanelRow], order: &mut Vec<usize>) {
    list.sort_by_key(|r| order.iter().position(|k| *k == r.key).map_or(0, |i| i + 1));
    *order = list.iter().map(|r| r.key).collect();
}

/// Panelin renkleri: zemini opak olduğundan gösterge paletinden ayrı, vurgulu satırda da ≥ 4,5:1.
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

/// Oturum satırları, altlarında alt ajanları; sonda sığmayan oturum sayısı.
pub(super) fn rows_of(list: &[activity::PanelRow], more: usize, light: bool) -> Vec<PanelRow> {
    let (normal, dim) = (color(Level::Normal, light), panel_rgb(None, light));
    let line = |text: &str, rgb| Line {
        text: text.into(),
        rgb,
    };
    // Bitenler sonda toplanmışsa üstlerine çizgi (açıkken sıra sabit: araya karışmış olabilirler)
    let open = list
        .iter()
        .rposition(|r| r.kind != Kind::Done)
        .map_or(0, |i| i + 1);
    let mut rows = Vec::new();
    for (i, r) in list.iter().enumerate() {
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
            rule: i > 0 && i == open,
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
    rows
}
