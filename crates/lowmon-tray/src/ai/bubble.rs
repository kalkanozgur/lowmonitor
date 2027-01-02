//! Blok simgelerinin etkinlik renkleri, sayaçları ve yanıp sönmesi (ADR-0051, ADR-0066, ADR-0072).
use super::*;

/// "Çalışıyor"da Claude simgesini yanıp söndürür (ADR-0051); yalnız o durumda kurulu
pub const TIMER_BLINK: usize = 0xA3;
/// En kısa renk kademesi ~160 ms, dalga karesi 250 ms: 125 ms hiçbirini atlamaz (ADR-0072)
pub(super) const BLINK_STEP_MS: u32 = 125;
const BLINK_PERIOD_MS: i64 = 2000;
/// PC'nin başında kimse yokken (bu süredir girdi yok) animasyon durur, zamanlayıcı seyrekleşir (ADR-0075)
const AWAY_AFTER_MS: u32 = 5 * 60_000;
const AWAY_STEP_MS: u32 = 1000;

thread_local! {
    /// Son `blink_tick`'te kullanıcı başında değildi
    static AWAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Tik sayacı 49 günde bir döner: fark sarmalı alınır.
pub(super) fn is_away(last_input: u32, now: u32) -> bool {
    now.wrapping_sub(last_input) >= AWAY_AFTER_MS
}

pub(super) fn user_away() -> bool {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut i = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: çıktı yapısı yığında, boyutu yazılı.
    unsafe { GetLastInputInfo(&mut i) != 0 && is_away(i.dwTime, GetTickCount()) }
}

/// Animasyon saati; kullanıcı yokken 0 = taban rengi (donmuş sarı "bekliyor" sanılmasın).
fn anim_ms() -> i64 {
    if AWAY.get() {
        0
    } else {
        lowmon_ai::fetch::now_ms()
    }
}
/// Yanıp sönerken tam `render` aralığı
const RENDER_EVERY_MS: i64 = 2000;
/// Renk kademesi sayısı − 1: metin rengi, ¼, ½, ¾, sarı. Tur (2 s) başına 8 çizim (her tikte değil).
const BLINK_LEVELS: f32 = 4.0;
/// Antigravity 4-renk dalgası: tur (2 s) başına 8 faz = 4 çizim/s (Claude bütçesiyle aynı).
const WAVE_STEPS: i64 = 8;
/// OpenCode "bitti" süresi dolunca tek seferlik çizim (30 s'lik tur beklenmez, ADR-0081)
pub const TIMER_LINGER: usize = 0xA8;
/// Claude simgesinin etkinlik rengi (ADR-0051); etkinlik yoksa `None` (veri durumu rengi kalır).
pub(super) fn activity_rgb(light: bool) -> Option<u32> {
    let kind = ACTIVITY.with_borrow(|a| a.kinds().map(|(k, _)| k).min())?;
    Some(kind_rgb(kind, light))
}

pub(super) fn wave_phase(now_ms: i64) -> u8 {
    ((now_ms.rem_euclid(BLINK_PERIOD_MS) * WAVE_STEPS) / BLINK_PERIOD_MS) as u8
}

/// Antigravity etkinlik rengi / dalga fazı (ADR-0066): çalışırken 4-renk dalgası (4 Hz),
/// bekliyor/hata/bitti sabit uyarı rengi.
pub(super) fn ag_activity(light: bool) -> (Option<u32>, Option<u8>) {
    use lowmon_ai::activity::{Kind, Source};
    let Some(kind) =
        ACTIVITY.with_borrow(|a| a.kinds_for(Source::Antigravity).map(|(k, _)| k).min())
    else {
        return (None, None);
    };
    if kind == Kind::Working {
        (
            Some(color(Level::Normal, light)),
            Some(wave_phase(anim_ms())),
        )
    } else {
        (Some(kind_rgb(kind, light)), None)
    }
}

/// Codex simgesinin etkinlik rengi: Claude ile aynı (çalışırken sarı yanıp söner, ADR-0079).
pub(super) fn codex_activity(light: bool) -> Option<u32> {
    use lowmon_ai::activity::Source;
    let kind = ACTIVITY.with_borrow(|a| a.kinds_for(Source::Codex).map(|(k, _)| k).min())?;
    Some(kind_rgb(kind, light))
}

/// OpenCode simgesi: çalışırken metin rengi ↔ şeftali nabzı.
pub(super) fn opencode_activity(light: bool) -> Option<u32> {
    use lowmon_ai::activity::{Kind, Source};
    let kind = ACTIVITY.with_borrow(|a| a.kinds_for(Source::OpenCode).map(|(k, _)| k).min())?;
    Some(if kind == Kind::Working {
        opencode_pulse(color(Level::Normal, light), anim_ms())
    } else {
        kind_rgb(kind, light)
    })
}

fn opencode_pulse(base: u32, now_ms: i64) -> u32 {
    pulse(base, 0xFAB283, now_ms)
}

/// Hesabın (giriş sırası) etkinlik rengi: her blok kendi oturumlarıyla yanar, hepsi aynı anda yanıp
/// söner (kullanıcı, 2026-12-13). Hesabı bilinmeyen oturum ilk bloğun.
pub(super) fn account_rgb(i: usize, light: bool) -> Option<u32> {
    let kind = ACTIVITY.with_borrow(|a| {
        a.kinds()
            .filter(|(_, org)| account_of(org).unwrap_or(0) == i)
            .map(|(k, _)| k)
            .min()
    })?;
    Some(kind_rgb(kind, light))
}

fn kind_rgb(kind: lowmon_ai::activity::Kind, light: bool) -> u32 {
    use lowmon_ai::activity::Kind;
    match kind {
        Kind::Waiting => color(Level::Warn, light),
        Kind::Error => color(Level::Critical, light),
        Kind::Done => done_rgb(light),
        Kind::Working => blink(color(Level::Normal, light), anim_ms()),
    }
}

/// Bir bloğun simge sayaçları ve renkleri (ADR-0082). Antigravity'de hesap/havuz ayrımı yok: ilk blokta.
pub(super) fn icon_counts(p: Provider, i: usize, light: bool) -> [(u8, u32); 3] {
    use lowmon_ai::activity::Source;
    let accounts = LABELS.with_borrow(|l| !l.is_empty());
    let src = match p {
        Provider::Claude => Source::Claude,
        Provider::Codex => Source::Codex,
        Provider::Gemini if i == 0 => Source::Antigravity,
        Provider::Gemini => return Default::default(),
        Provider::OpenCode => Source::OpenCode,
    };
    let n = ACTIVITY.with_borrow(|a| {
        a.counts(src, |org| {
            p != Provider::Claude || !accounts || account_of(org).unwrap_or(0) == i
        })
    });
    [
        (n[0], working_rgb(light)),
        (n[1], color(Level::Warn, light)),
        (n[2], done_rgb(light)),
    ]
}

/// "Çalışıyor" sarısı: simge sayacı (yanıp sönmez).
pub(super) fn working_rgb(light: bool) -> u32 {
    if light { 0x8D6E00 } else { 0xFFE082 }
}

/// "Bitti" yeşili (ADR-0051).
pub(super) fn done_rgb(light: bool) -> u32 {
    if light { 0x2E7D32 } else { 0x66BB6A }
}

/// Metin rengi ↔ sarı `#FFB74D`, `sin²` ile `BLINK_LEVELS` kademede, `BLINK_PERIOD_MS` tur; zaman tabanlı
/// (zamanlayıcı kayması rengi bozmaz). Kademe: aynı renk art arda gelir, `blink_tick` çizimi atlar.
pub(super) fn blink(base: u32, now_ms: i64) -> u32 {
    pulse(base, 0xFFB74D, now_ms)
}

fn pulse(base: u32, to: u32, now_ms: i64) -> u32 {
    let t = now_ms.rem_euclid(BLINK_PERIOD_MS) as f32 / BLINK_PERIOD_MS as f32;
    let k = ((std::f32::consts::PI * t).sin().powi(2) * BLINK_LEVELS).round() / BLINK_LEVELS;
    let ch = |s: u32| {
        let (a, b) = (((base >> s) & 0xFF) as f32, ((to >> s) & 0xFF) as f32);
        ((a + (b - a) * k).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

/// Herhangi bir ajan çalışıyor mu (tepsi simgesi).
pub fn working() -> bool {
    use lowmon_ai::activity::Source::*;
    ACTIVITY.with_borrow(|a| {
        [Claude, Antigravity, Codex, OpenCode]
            .into_iter()
            .any(|s| a.has_working(s))
    })
}

/// Yanıp sönme zamanlayıcısı yalnız Claude ya da Antigravity "çalışıyor" ve ilgili blok görünürken kurulu.
pub(super) fn sync_blink() {
    use lowmon_ai::activity::Source;
    let (c_work, ag_work, cx_work, oc_work) = ACTIVITY.with_borrow(|a| {
        (
            a.has_working(Source::Claude),
            a.has_working(Source::Antigravity),
            a.has_working(Source::Codex),
            a.has_working(Source::OpenCode),
        )
    });
    let visible = |target| {
        SHOW.get()
            && PROVIDERS.with_borrow(|p| {
                let s = slots_of(p);
                match MODE.get() {
                    AiMode::Side => p.contains(&target),
                    AiMode::Rotate => !s.is_empty() && s[ROT.get() % s.len()].0 == target,
                }
            })
    };
    let step = if AWAY.get() {
        AWAY_STEP_MS
    } else {
        BLINK_STEP_MS
    };
    let active = (c_work && visible(Provider::Claude))
        || (ag_work && visible(Provider::Gemini))
        || (cx_work && visible(Provider::Codex))
        || (oc_work && SHOW.get() && MODE.get() == AiMode::Side);
    let owner = OWNER.get() as HWND;
    // SAFETY: kendi penceremiz; çalışan zamanlayıcıyı yeniden kurmak yalnız süresini yeniler.
    unsafe {
        if active {
            SetTimer(owner, TIMER_BLINK, step, None);
        } else {
            KillTimer(owner, TIMER_BLINK);
        }
    }
}

/// Etkinliği olan blokların yalnız simgesini boyar; biri hazır değilse `false` (tam `render` gerekir).
pub(super) fn recolor(light: bool) -> bool {
    let slots = PROVIDERS.with_borrow(|p| slots_of(p));
    let accounts = LABELS.with_borrow(|l| !l.is_empty());
    let shown: Vec<_> = match MODE.get() {
        AiMode::Side => slots.into_iter().enumerate().collect(),
        AiMode::Rotate if slots.is_empty() => return true,
        AiMode::Rotate => vec![(0, slots[ROT.get() % slots.len()])],
    };
    BAR.with_borrow_mut(|b| {
        let Some(b) = b else { return true };
        shown.into_iter().all(|(k, (p, i))| {
            let (rgb, wave) = match p {
                Provider::Claude if accounts => (account_rgb(i, light), None),
                Provider::Claude => (activity_rgb(light), None),
                Provider::Gemini => ag_activity(light),
                Provider::Codex => (codex_activity(light), None),
                Provider::OpenCode => (opencode_activity(light), None),
            };
            rgb.is_none_or(|rgb| b.recolor(BLOCK + k, rgb, wave))
        })
    })
}

/// `TIMER_BLINK`: Claude rengi ya da Antigravity dalga fazı değiştiyse yeniden çizer (≤ 4 çizim/s, ADR-0051/0066).
pub fn blink_tick() {
    use lowmon_ai::activity::Source;
    let (c_work, ag_work, cx_work, oc_work) = ACTIVITY.with_borrow(|a| {
        (
            a.has_working(Source::Claude),
            a.has_working(Source::Antigravity),
            a.has_working(Source::Codex),
            a.has_working(Source::OpenCode),
        )
    });
    let away = user_away();
    if AWAY.replace(away) != away {
        sync_blink();
    }
    let now_ms = lowmon_ai::fetch::now_ms();
    // Kademe yeter: tema (kayıt defteri) her tikte okunmaz, değişimi `DEFER_THEME` çizer
    let c = c_work.then(|| blink(color(Level::Normal, false), anim_ms()));
    let w = ag_work.then(|| wave_phase(anim_ms()));
    let x = cx_work.then(|| blink(color(Level::Normal, false), anim_ms()));
    let o = oc_work.then(|| opencode_pulse(color(Level::Normal, false), anim_ms()));
    if BLINK_LAST.replace(Some((c, w, x, o))) != Some((c, w, x, o)) {
        let (at, light) = RENDERED.get();
        // Tam tur sürer: Codex / Gemini okuması ve süre metinleri `render`'da
        if !(0..RENDER_EVERY_MS).contains(&(now_ms - at)) || !recolor(light) {
            render();
        }
    }
    list_pointer();
}

/// Claude girdi bekliyor (izin istemi / soru): deck'e alarm olayı → telefon alarm bandı + perde, LM UI bandı.
/// shortcut: servis olay deposuna yazılmaz (sıcaklık alarmı gibi, `sys.rs` `push_temp`).
pub(super) fn input_alarm(raise: bool) {
    let Some(h) = crate::DECK_HUB.get() else {
        return;
    };
    h.push_event(lowmon_deck::EventItem {
        ts_ms: now() as u64 * 1000,
        kind: if raise { 0 } else { 1 },
        name: "Claude.Input".into(),
        value: 0,
    });
}

/// Org'un hesap harfi; hesaplar gösterilmiyorsa ya da org bilinmiyorsa `None`.
pub(super) fn account_badge(org: &str) -> Option<char> {
    let i = account_of(org)?;
    let label = LABELS.with_borrow(|l| l.get(i).cloned())?;
    AI.with_borrow(|ai| ai.as_ref().map(|(cfg, _)| account_letter(cfg, &label)))
}
