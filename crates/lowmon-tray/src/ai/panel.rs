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
const CLOSE_TICKS: u32 = 3;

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
    let mut list = ACTIVITY.with_borrow(|a| a.panel(text::lang(), now(), AGENT_COUNT_ONLY.get()));
    ORDER.with_borrow_mut(|o| keep_order(&mut list, o));
    let light = lowmon_taskbar::light_theme();
    let rows = list.iter().flat_map(|r| rows_of(r, light)).collect();
    BAR.with_borrow_mut(|b| b.as_mut().is_some_and(|b| b.panel(block, rows)))
}

/// Görünen oturumlar yerinde kalır, yeni gelen en üste eklenir (panel alttan sabit, yukarı uzar).
pub(super) fn keep_order(list: &mut [activity::PanelRow], order: &mut Vec<usize>) {
    list.sort_by_key(|r| order.iter().position(|k| *k == r.key).map_or(0, |i| i + 1));
    *order = list.iter().map(|r| r.key).collect();
}

/// Oturum satırı ve altında alt ajanları.
fn rows_of(r: &activity::PanelRow, light: bool) -> Vec<PanelRow> {
    let (normal, dim) = (color(Level::Normal, light), color(Level::Dim, light));
    let (mark, mark_rgb, status_rgb) = match r.kind {
        Kind::Working => ("●", working_rgb(light), normal),
        Kind::Waiting => ("●", color(Level::Warn, light), color(Level::Warn, light)),
        Kind::Error => (
            "●",
            color(Level::Critical, light),
            color(Level::Critical, light),
        ),
        Kind::Done => ("○", done_rgb(light), dim),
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
    let line = |text: &str, rgb| Line {
        text: text.into(),
        rgb,
    };
    let head_rgb = if r.kind == Kind::Done { dim } else { normal };
    let main = PanelRow {
        key: r.key,
        cells: [
            line(mark, mark_rgb),
            line(&head, head_rgb),
            line(&r.status, status_rgb),
            line(&r.elapsed, dim),
            line(&letter.map(String::from).unwrap_or_default(), dim),
        ],
    };
    let agents = r.agents.iter().map(|(text, time)| PanelRow {
        key: r.key,
        cells: [
            line("", dim),
            line("", dim),
            line(&format!("└ {text}"), dim),
            line(time, dim),
            line("", dim),
        ],
    });
    std::iter::once(main).chain(agents).collect()
}
