//! Etkinlik renkleri, yanıp sönme ve konuşma balonu (ADR-0051, ADR-0066, ADR-0067, ADR-0070, ADR-0072).
use super::*;

/// "Çalışıyor"da Claude simgesini yanıp söndürür (ADR-0051); yalnız o durumda kurulu
pub const TIMER_BLINK: usize = 0xA3;
/// En kısa renk kademesi ~160 ms, dalga / balon karesi 250 ms: 125 ms hiçbirini atlamaz (ADR-0072)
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
/// Balonu `FADE_AFTER_MS` sonra soldurur (yalnız "çalışıyor", ADR-0051), sonra `FADE_STEP_MS` adımlarla
pub const TIMER_FADE: usize = 0xA4;
/// Balonun üzerine gelme geçişi (~200 ms); yalnız geçiş sürerken kurulu (ADR-0069)
pub const TIMER_HOVER: usize = 0xA6;
/// OpenCode "bitti" süresi dolunca tek seferlik çizim (30 s'lik tur beklenmez, ADR-0081)
pub const TIMER_LINGER: usize = 0xA8;
/// Tam ekranda gizlenen balon da izlenir; solmuş veya boş balon için çalışmaz.
pub const TIMER_SCREEN: usize = 0xA9;
const HOVER_STEP_MS: u32 = 15;
const FADE_AFTER_MS: u32 = 10_000;
const FADE_STEP_MS: u32 = 30;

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

/// "Çalışıyor" sarısı: simge sayacı ve panel (yanıp sönmez).
pub(super) fn working_rgb(light: bool) -> u32 {
    if light { 0x8D6E00 } else { 0xFFE082 }
}

/// "Bitti" yeşili: simge ve balon kenarı (ADR-0051).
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
    screen_tick();
    // Ayrıntılı balon karesi (ADR-0067): kare değiştiyse balon yeniden yazılır (metin aynıysa çizim yok)
    let (t0, frame, more) = ANIM.get();
    if !away
        && VERBOSE.get()
        && more
        && ((now_ms - t0) / lowmon_ai::activity::FRAME_MS) as u32 != frame
    {
        show_activity();
    }
}

pub(super) fn sync_screen() {
    thread_local! {
        static POLLING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let poll = BAR.with_borrow(|b| b.as_ref().is_some_and(Bar::bubble_needs_poll));
    if poll == POLLING.get() {
        return; // kayan yazı her karede zamanlayıcıyı başa sarmasın
    }
    let owner = OWNER.get() as HWND;
    // SAFETY: zamanlayıcı tray penceresine ait.
    unsafe {
        if poll {
            POLLING.set(SetTimer(owner, TIMER_SCREEN, 1000, None) != 0);
        } else {
            KillTimer(owner, TIMER_SCREEN);
            POLLING.set(false);
        }
    }
}

/// Tam ekranı ve imleci izle; çalışırken imleç için daha sık çağrılır (ADR-0069).
pub fn screen_tick() {
    if BAR.with_borrow_mut(|b| b.as_mut().is_some_and(Bar::bubble_track)) {
        // SAFETY: kendi penceremiz.
        unsafe { SetTimer(OWNER.get() as HWND, TIMER_HOVER, HOVER_STEP_MS, None) };
    }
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

/// Balon metni, değişim denetimi için: ayrıntılı görünümde animasyonsuz sabit metin (ADR-0067).
pub(super) fn bubble_key(
    a: &lowmon_ai::activity::Activity,
) -> Option<(lowmon_ai::activity::Kind, String)> {
    if VERBOSE.get() {
        a.verbose_lines(text::lang(), None, now(), AGENT_COUNT_ONLY.get())
            .map(|(k, t, _)| (k, t))
    } else {
        a.lines(text::lang())
    }
}

/// Plan adımı: (sıra, sayı, metin); adımsız oturumda `None`
pub(super) type Step = Option<(usize, usize, String)>;
/// Hatırlanan adım sayısı (aynı anda çalışan oturumlar)
const STEPS_MAX: usize = 8;

/// Adımın animasyon başlangıcı ve balondaki adımın değişip değişmediği. Birden çok oturum çalışırken balon
/// aralarında gidip gelir: dönülen adım kaldığı yerden sürer, yoksa kayan yazı hiç durmazdı (ADR-0075).
pub(super) fn step_start(seen: &mut Vec<(Step, i64)>, step: Step, now_ms: i64) -> (i64, bool) {
    if let Some((s, t0)) = seen.last()
        && *s == step
    {
        return (*t0, false);
    }
    let t0 = match seen.iter().position(|(s, _)| *s == step) {
        Some(i) => seen.remove(i).1,
        None => now_ms,
    };
    if seen.len() >= STEPS_MAX {
        seen.remove(0);
    }
    seen.push((step, t0));
    (t0, true)
}

/// "Çalışıyor" balonunun metni. Ayrıntılı görünümde yeni plan adımında animasyon baştan başlar; kare
/// `TIMER_BLINK` tikinde ilerler (≤ 4 çizim/s, ADR-0067). İkinci değer: balondaki adım değişti.
fn working_text() -> (Option<(lowmon_ai::activity::Kind, String)>, bool) {
    use lowmon_ai::activity::FRAME_MS;
    let a = ACTIVITY.with_borrow(|a| a.split(true));
    if !VERBOSE.get() {
        return (a.lines(text::lang()), false);
    }
    let now_ms = lowmon_ai::fetch::now_ms();
    let now = now_ms / 1000;
    TOOL_MINUTES.set(a.shown_tool_minutes(now));
    let step = a.shown_step().map(|(i, n, t)| (i, n, t.to_owned()));
    let (t0, changed) = STEPS_SEEN.with_borrow_mut(|s| step_start(s, step, now_ms));
    let frame = ((now_ms - t0).max(0) / FRAME_MS) as u32;
    let Some((kind, t, more)) =
        a.verbose_lines(text::lang(), Some(frame), now, AGENT_COUNT_ONLY.get())
    else {
        ANIM.set((t0, 0, false));
        return (None, changed);
    };
    ANIM.set((t0, frame, more));
    (Some((kind, t)), changed)
}

/// Güncel etkinliği AI bloğunun üstündeki iki balona yazar (etkinlik yoksa / `[ai] bubble = false` → gizler):
/// altta çalışan oturum, üstte bekliyor / hata / bitti (ADR-0070).
pub(super) fn show_activity() {
    use lowmon_ai::activity::Kind;
    let on = SHOW.get() && BUBBLE.get();
    let (working, changed) = working_text();
    let working = working.filter(|_| on);
    let alert = ACTIVITY
        .with_borrow(|a| bubble_key(&a.split(false)))
        .filter(|_| on);
    // Çalışıyor 10 s sonra solar (ayrıntılı görünümde solmaz: adım görünür kalsın, ADR-0067);
    // bekliyor, bitti, hata tıklanana dek kalır (ADR-0060)
    let fade = (!VERBOSE.get() && working.is_some()).then_some(FADE_AFTER_MS);
    // kayan yazıda balon daralmaz; adım değişince serbest kalır
    let (_, frame, more) = ANIM.get();
    let hold = VERBOSE.get() && more && frame > 0 && !changed;
    let light = lowmon_taskbar::light_theme();
    // "bitti": yazı normal (beyaz), kenar yeşil (kullanıcı, 2026-12-08)
    let edge = matches!(alert, Some((Kind::Done, _))).then(|| done_rgb(light));
    let line = |(kind, text)| Line {
        text,
        rgb: color(
            match kind {
                Kind::Working | Kind::Done => Level::Normal,
                Kind::Waiting => Level::Warn,
                Kind::Error => Level::Critical,
            },
            light,
        ),
    };
    let (working, alert) = (working.map(line), alert.map(line));
    let letters = [true, false].map(bubble_letter);
    BAR.with_borrow_mut(|b| {
        if let Some(b) = b {
            b.bubble_hold(hold);
            b.bubble(
                Bubble::Working,
                bubble_block(true),
                working,
                None,
                letters[0],
            );
            b.bubble(Bubble::Alert, bubble_block(false), alert, edge, letters[1]);
        }
    });
    sync_blink();
    sync_screen();
    let owner = OWNER.get() as HWND;
    // SAFETY: kendi penceremiz; aynı kimlikle yeniden kurmak süreyi baştan başlatır.
    unsafe {
        if let Some(ms) = fade {
            SetTimer(owner, TIMER_FADE, ms, None);
        } else {
            KillTimer(owner, TIMER_FADE);
        }
    }
}

/// Hook kurulumundan sonra deneme balonu (issue #101); `FADE_AFTER_MS` sonra solar.
/// Balon kapalıysa ya da AI bloğu gizliyse `false`.
pub(super) fn test_bubble() -> bool {
    if !BUBBLE.get() || !SHOW.get() {
        return false;
    }
    if ACTIVITY.with_borrow(|a| !a.is_empty()) {
        return true; // balonda gerçek etkinlik var (bekleyen oturum olabilir); üstüne yazılmaz
    }
    let line = Line {
        text: tr(
            "LowMonitor\nHook'lar kuruldu\nClaude Code'u yeniden başlatın",
            "LowMonitor\nHooks installed\nRestart Claude Code",
        )
        .into(),
        rgb: color(Level::Normal, lowmon_taskbar::light_theme()),
    };
    BAR.with_borrow_mut(|b| {
        if let Some(b) = b {
            b.bubble(Bubble::Working, bubble_block(true), Some(line), None, None);
        }
    });
    sync_screen();
    // SAFETY: kendi penceremiz.
    unsafe { SetTimer(OWNER.get() as HWND, TIMER_FADE, FADE_AFTER_MS, None) };
    true
}

/// `TIMER_FADE`: ilk tetiklemede adım aralığına geçer, her adımda balonu biraz daha soldurur.
pub fn fade_tick(hwnd: HWND) {
    let more = BAR.with_borrow_mut(|b| b.as_mut().is_some_and(|b| b.fade_bubble(32)));
    if !more {
        sync_screen();
    }
    // SAFETY: kendi zamanlayıcımız.
    unsafe {
        if more {
            SetTimer(hwnd, TIMER_FADE, FADE_STEP_MS, None);
        } else {
            KillTimer(hwnd, TIMER_FADE);
        }
    }
}

/// `TIMER_HOVER`: geçişin bir karesi; bitince zamanlayıcı kalkar.
pub fn hover_tick(hwnd: HWND) {
    if !BAR.with_borrow_mut(|b| b.as_mut().is_some_and(Bar::hover_step)) {
        // SAFETY: kendi zamanlayıcımız.
        unsafe { KillTimer(hwnd, TIMER_HOVER) };
    }
}

/// Tema değişti: balon rengi / zemini yeniden çizilir.
pub fn theme_changed() {
    BAR.with_borrow_mut(|b| {
        if let Some(b) = b {
            b.bubble(Bubble::Working, BLOCK, None, None, None);
            b.bubble(Bubble::Alert, BLOCK, None, None, None);
        }
    });
    show_activity();
}

/// Balonun köşesindeki hesap harfi: yalnız birden çok Claude hesabı gösterilirken ve hesap biliniyorsa.
fn bubble_letter(working: bool) -> Option<char> {
    let a = ACTIVITY.with_borrow(|a| a.split(working));
    if a.shown_source() != Some(lowmon_ai::activity::Source::Claude) {
        return None;
    }
    account_badge(a.shown_org()?)
}

/// Org'un hesap harfi; hesaplar gösterilmiyorsa ya da org bilinmiyorsa `None`.
pub(super) fn account_badge(org: &str) -> Option<char> {
    let i = account_of(org)?;
    let label = LABELS.with_borrow(|l| l.get(i).cloned())?;
    AI.with_borrow(|ai| ai.as_ref().map(|(cfg, _)| account_letter(cfg, &label)))
}

/// Balonun çıktığı blok (`working`: hangi balon): yan yana görünümde kaynağa göre (Antigravity ise ilk
/// Gemini bloğu, Claude ise gösterilen oturumun hesap bloğu).
pub(super) fn bubble_block(working: bool) -> usize {
    if MODE.get() != AiMode::Side {
        return BLOCK;
    }
    let a = ACTIVITY.with_borrow(|a| a.split(working));
    let want = if a.shown_source() == Some(lowmon_ai::activity::Source::Antigravity) {
        (Provider::Gemini, 0)
    } else if a.shown_source() == Some(lowmon_ai::activity::Source::Codex) {
        (Provider::Codex, 0)
    } else if a.shown_source() == Some(lowmon_ai::activity::Source::OpenCode) {
        (Provider::OpenCode, 0)
    } else {
        (
            Provider::Claude,
            a.shown_org().and_then(account_of).unwrap_or(0),
        )
    };
    BLOCK
        + PROVIDERS
            .with_borrow(|p| slots_of(p))
            .iter()
            .position(|&s| s == want)
            .unwrap_or(0)
}
