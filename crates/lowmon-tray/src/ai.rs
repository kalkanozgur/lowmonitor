//! AI kullanımı (ADR-0032 Faz 2): `lowmon-ai` işçisi + `lowmon-taskbar` göstergesi, UI thread'inde.
//! Gösterge iki blokludur (ADR-0033): sistem ızgarası (`sys`, blok 0) ve AI (blok 1). Aynı taskbar'da
//! sistem sağda, AI solunda; varsayılan ayarda sistem ızgarası ikinci monitör takılıysa oradadır.
//! İşçi durum değişince `WM_AI` gönderir; kalan süre metni için 30 s'lik zamanlayıcı yeniden çizer.
use lowmon_ai::{Config, Running, State, api::Window, text, text::tr, usage, usage::Level};
use lowmon_deck::{AI_TEXT_MAX, AiUsage, AiWindow};
use lowmon_taskbar::{
    AiMode, Bar, Bubble, EV_BUBBLE, EV_LEFT, EV_MOVED, EV_RIGHT, Grid, Line, Provider,
};
use std::{cell::RefCell, ptr};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard},
        Memory::{GlobalLock, GlobalUnlock},
    },
    UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, HMENU, KillTimer, MB_ICONERROR, MB_ICONINFORMATION,
        MB_ICONWARNING, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MessageBoxW, PostMessageW,
        SetTimer, WM_APP,
    },
};

pub const WM_AI: u32 = WM_APP + 3;
pub const WM_BAR: u32 = WM_APP + 4;
/// Kuyruktaki hook olaylarını işle (`on_hook` → `drain_hooks`, ADR-0053)
pub const WM_HOOK: u32 = WM_APP + 10;
pub const TIMER: usize = 0xA1;
/// "Çalışıyor"da Claude simgesini yanıp söndürür (ADR-0051); yalnız o durumda kurulu
pub const TIMER_BLINK: usize = 0xA3;
/// En kısa renk kademesi ~160 ms, dalga / balon karesi 250 ms: 125 ms hiçbirini atlamaz (ADR-0072)
const BLINK_STEP_MS: u32 = 125;
const BLINK_PERIOD_MS: i64 = 2000;
/// Yanıp sönerken tam `render` aralığı
const RENDER_EVERY_MS: i64 = 2000;
/// Renk kademesi sayısı − 1: metin rengi, ¼, ½, ¾, sarı. Tur (2 s) başına 8 çizim (her tikte değil).
const BLINK_LEVELS: f32 = 4.0;
/// Antigravity 4-renk dalgası: tur (2 s) başına 8 faz = 4 çizim/s (Claude bütçesiyle aynı).
const WAVE_STEPS: i64 = 8;
/// Balonu `FADE_AFTER_MS` sonra soldurur (yalnız "çalışıyor", ADR-0051), sonra `FADE_STEP_MS` adımlarla
pub const TIMER_FADE: usize = 0xA4;
/// `rotate` modunda sağlayıcıyı değiştirir (ADR-0046)
pub const TIMER_ROT: usize = 0xA5;
/// Balonun üzerine gelme geçişi (~200 ms); yalnız geçiş sürerken kurulu (ADR-0069)
pub const TIMER_HOVER: usize = 0xA6;
const HOVER_STEP_MS: u32 = 15;
const FADE_AFTER_MS: u32 = 10_000;
const FADE_STEP_MS: u32 = 30;
pub const ID_NOW: usize = lowmon_core::tray::cmd::AI_NOW;
pub const ID_CFG: usize = lowmon_core::tray::cmd::AI_CFG;
pub const ID_RELOAD: usize = lowmon_core::tray::cmd::AI_RELOAD;
pub const ID_KEY_SAVE: usize = lowmon_core::tray::cmd::KEY_SAVE;
pub const ID_KEY_DEL: usize = lowmon_core::tray::cmd::KEY_DEL;
pub const ID_REPORT: usize = lowmon_core::tray::cmd::AI_REPORT;
pub const ID_HOOK_SET: usize = lowmon_core::tray::cmd::HOOK_SET;
pub const ID_HOOK_DEL: usize = lowmon_core::tray::cmd::HOOK_DEL;
pub const ID_AG_HOOK_SET: usize = lowmon_core::tray::cmd::AG_HOOK_SET;
pub const ID_AG_HOOK_DEL: usize = lowmon_core::tray::cmd::AG_HOOK_DEL;
pub const ID_VIEW_SIDE: usize = lowmon_core::tray::cmd::VIEW_SIDE;
pub const ID_VIEW_ROT: usize = lowmon_core::tray::cmd::VIEW_ROT;
/// Sağlayıcı onay kutuları: `ID_PROV + Provider::ALL` sırası (50..=52)
pub const ID_PROV: usize = lowmon_core::tray::cmd::PROV;
pub const ID_PROV_LAST: usize = ID_PROV + Provider::ALL.len() - 1;
const TICK_MS: u32 = 30_000;
/// AI bloğu: sistem ızgarasının (`sys::BLOCK` = 0) solunda.
const BLOCK: usize = 1;

/// `lowmon-hook`'un `COPYDATASTRUCT.dwData` değeri ("LMH1"); `tools/lowmon-hook` ile aynı olmalı.
const HOOK_MAGIC: usize = 0x4C4D_4831;
/// Hook iletisi üst sınırı (kısa alanlar + plan adımları, ADR-0067: 20 × 120 bayt); büyüğü yok sayılır.
const HOOK_MAX: u32 = 4096;

thread_local! {
    static AI: RefCell<Option<(Config, Running)>> = const { RefCell::new(None) };
    /// Claude Code etkinliği (ADR-0034); yalnız hook olayı geldikçe değişir.
    static ACTIVITY: RefCell<lowmon_ai::activity::Activity> = RefCell::new(Default::default());
    /// Taskbar göstergesi (iki blok); `sys` de buradan çizer.
    pub static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
    /// `[ai] enabled`
    static SHOW: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// `[ai] bubble`
    static BUBBLE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// `[ai] bubble_verbose` (ADR-0067)
    static VERBOSE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Ayrıntılı balon animasyonu: (adım değişim anı ms, son çizilen kare, sürüyor mu)
    static ANIM: std::cell::Cell<(i64, u32, bool)> = const { std::cell::Cell::new((0, 0, false)) };
    /// Son görülen plan adımı (sıra, sayı, metin): değişince animasyon baştan başlar
    static STEP_SEEN: RefCell<Option<(usize, usize, String)>> = const { RefCell::new(None) };
    /// Log'a yazılmış Antigravity araç adları (veri toplama, ADR-0067; süreç başına bir kez)
    static AG_TOOLS: RefCell<std::collections::HashSet<String>> = RefCell::default();
    /// Log'a yazılmış Claude alt ajan olay türleri (veri toplama, ADR-0068 Faz 0; süreç başına bir kez)
    static CLAUDE_PROBE: RefCell<std::collections::HashSet<String>> = RefCell::default();
    /// `[ai] providers` / `mode` (ADR-0046); `start` sonrası boş olmaz (Claude'a düşer)
    static PROVIDERS: RefCell<Vec<Provider>> = const { RefCell::new(Vec::new()) };
    static MODE: std::cell::Cell<AiMode> = const { std::cell::Cell::new(AiMode::Side) };
    /// Claude giriş adları, dosya sırasıyla (ADR-0059); `all_accounts` kapalıysa boş → tek Claude bloğu
    static LABELS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Org → giriş adı (`accounts.txt`); hook gelince tazelenir
    static ORG_LABELS: RefCell<std::collections::HashMap<String, String>> = RefCell::default();
    /// `rotate` modunda sıradaki sağlayıcı
    static ROT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Codex durumu önbelleği: (okuma zamanı, durum); dosya taramasını sıklaştırmamak için
    static CODEX: RefCell<(i64, State)> = RefCell::new((0, State::default()));
    /// Mevcut `BAR` içindeki AI blok sayısı (`side` modunda dinamik Gemini havuzları değişince bar yenilenir)
    static BAR_SLOTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Son çizilen yanıp sönme kademesi / dalga fazı: değişmeyen tikte çizim atlanır
    /// Son tam `render`: (an ms, açık tema); arada kareler yalnız simgeyi boyar (`recolor`)
    static RENDERED: std::cell::Cell<(i64, bool)> = const { std::cell::Cell::new((0, false)) };
    static BLINK_LAST: std::cell::Cell<Option<(Option<u32>, Option<u8>)>> = const { std::cell::Cell::new(None) };
    /// Tray penceresi (balon zamanlayıcısı için)
    static OWNER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// ai.toml / taskbar.toml okuma hatası (varsayılanla devam edilir)
    static CFG_ERR: RefCell<Option<String>> = const { RefCell::new(None) };
    /// İşlenmeyi bekleyen hook olayları (`WM_COPYDATA` gönderilmiş mesaj; ADR-0053)
    static HOOKS: RefCell<Vec<lowmon_ai::activity::Event>> = const { RefCell::new(Vec::new()) };
    /// Deck'e son yayınlanan AI kullanımı: hub kilidi (soket yazımı ≤ 2 s) her çizimde alınmasın
    static LAST_AI: RefCell<Option<Option<AiUsage>>> = const { RefCell::new(None) };
    /// Antigravity taskbar havuz görünürlüğü (`[ai] antigravity_gemini`, `antigravity_claude_gpt`)
    static AG_POOLS: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((true, true)) };
}

struct GeminiCache {
    groups: Vec<lowmon_ai::antigravity::QuotaGroup>,
    last_fetch: i64,
    fetching: bool,
    last_err: String,
}

static GEMINI: std::sync::Mutex<GeminiCache> = std::sync::Mutex::new(GeminiCache {
    groups: Vec::new(),
    last_fetch: 0,
    fetching: false,
    last_err: String::new(),
});

fn is_gemini_pool(name: &str) -> bool {
    name.to_ascii_lowercase().contains("gemini")
}

fn filter_gemini_groups(
    groups: Vec<lowmon_ai::antigravity::QuotaGroup>,
    show_gemini: bool,
    show_claude_gpt: bool,
) -> Vec<lowmon_ai::antigravity::QuotaGroup> {
    if !show_gemini && !show_claude_gpt {
        return groups;
    }
    groups
        .into_iter()
        .filter(|g| {
            if is_gemini_pool(&g.name) {
                show_gemini
            } else {
                show_claude_gpt
            }
        })
        .collect()
}

fn gemini_groups() -> Vec<lowmon_ai::antigravity::QuotaGroup> {
    let raw = GEMINI.lock().map(|g| g.groups.clone()).unwrap_or_default();
    let (show_g, show_c) = AG_POOLS.get();
    filter_gemini_groups(raw, show_g, show_c)
}

fn gemini_len() -> usize {
    gemini_groups().len()
}

fn poll_gemini(now: i64, refresh_sec: u64) {
    let interval = (refresh_sec as i64).clamp(15, 60);
    let should_fetch = {
        let Ok(mut g) = GEMINI.lock() else { return };
        if g.fetching || (g.last_fetch != 0 && now - g.last_fetch < interval) {
            false
        } else {
            g.fetching = true;
            g.last_fetch = now;
            true
        }
    };
    if !should_fetch {
        return;
    }
    let owner = OWNER.get();
    std::thread::spawn(move || {
        let res = lowmon_ai::antigravity::fetch_groups(refresh_sec);
        let fetched_at = self::now();
        if let Ok(mut g) = GEMINI.lock() {
            match res {
                Ok(groups) => {
                    g.groups = groups;
                    g.last_err.clear();
                }
                Err(e) => {
                    log(&format!("antigravity: {e}"));
                    g.last_err = e;
                }
            }
            g.last_fetch = fetched_at;
            g.fetching = false;
        }
        if owner != 0 {
            // SAFETY: pencere yok olduysa PostMessage yalnız başarısız döner.
            unsafe { PostMessageW(owner as HWND, WM_AI, 0, 0) };
        }
    });
}

fn log(m: &str) {
    lowmon_deck::log::write(&format!("ai: {m}"));
}

fn now() -> i64 {
    lowmon_ai::fetch::now_ms() / 1000
}

/// İşçiyi ve göstergeyi (yeniden) başlatır; ayarlar dosyadan okunur.
pub fn start(hwnd: HWND) {
    AI.set(None); // eski işçi durur
    BAR.set(None); // eski pencere/kanca bırakılır
    let mut errs = Vec::new();
    let cfg = Config::load(&lowmon_ai::config_path()).unwrap_or_else(|e| {
        errs.push(e);
        Config::default()
    });
    let mut tb = lowmon_taskbar::Config::load(&lowmon_taskbar::config_path()).unwrap_or_else(|e| {
        errs.push(format!("taskbar.toml: {e}"));
        lowmon_taskbar::Config::default()
    });
    for e in &errs {
        log(e);
    }
    CFG_ERR.set(errs.into_iter().next());
    text::set_lang(cfg.language); // tray menüsü ve iletiler de bu dilde
    let owner = hwnd as usize;
    // SAFETY: pencere yok olduysa PostMessage yalnız başarısız döner.
    let on_change = Box::new(move |_: &State| unsafe {
        PostMessageW(owner as HWND, WM_AI, 0, 0);
    });
    // ADR-0059: birden çok Claude girişi → her hesap ayrı blok
    let labels: Vec<String> = if cfg.all_accounts {
        lowmon_ai::account_files()
            .iter()
            .map(|p| lowmon_ai::fetch::account_label(p))
            .collect()
    } else {
        Vec::new()
    };
    LABELS.set(if labels.len() >= 2 {
        labels
    } else {
        Vec::new()
    });
    ORG_LABELS.set(lowmon_ai::org_labels());
    // Kurulumda Claude / Codex seçilmediyse (ADR-0058) sorgu ve gösterge yok
    if crate::autostart::installed("Claude") {
        let run = lowmon_ai::start(cfg.clone(), on_change, log);
        AI.set(Some((cfg, run)));
    } else {
        tb.ai.enabled = false;
    }
    SHOW.set(tb.ai.enabled);
    BUBBLE.set(tb.ai.bubble);
    VERBOSE.set(tb.ai.bubble_verbose);
    AG_POOLS.set((tb.ai.antigravity_gemini, tb.ai.antigravity_claude_gpt));
    OWNER.set(hwnd as usize);
    upgrade_hooks();
    let sys = tb.sys;
    let mut providers = tb.ai.providers.clone();
    if providers.is_empty() {
        providers.push(Provider::Claude);
    }
    let (mode, rotate_ms) = (tb.ai.mode, tb.ai.rotate_sec.max(2).saturating_mul(1000));
    let n_slots = slots_of(&providers).len();
    let blocks = if mode == AiMode::Side { n_slots } else { 1 };
    // sıra: sys::BLOCK, sonra sağlayıcı blokları (BLOCK..)
    let mut monitors = vec![sys.monitor];
    monitors.extend(std::iter::repeat_n(tb.ai.monitor, blocks));
    MODE.set(mode);
    ROT.set(0);
    // SAFETY: kendi penceremiz.
    unsafe {
        // Gemini havuz sayısı RPC'den sonra belli olur: tek yuvayla başlasa da zamanlayıcı kurulur
        if mode == AiMode::Rotate && (n_slots > 1 || providers.contains(&Provider::Gemini)) {
            SetTimer(hwnd, TIMER_ROT, rotate_ms, None);
        } else {
            KillTimer(hwnd, TIMER_ROT);
        }
    }
    PROVIDERS.set(providers);
    BAR_SLOTS.set(blocks);
    BAR.set(Some(Bar::new(hwnd, WM_BAR, tb, &monitors)));
    crate::sys::start(hwnd, sys);
    // SAFETY: kendi penceremiz; aynı kimlik yeniden kurulursa süre güncellenir.
    unsafe { SetTimer(hwnd, TIMER, TICK_MS, None) };
    render();
    show_activity(); // ayar yeniden yüklendiyse balon yeni göstergeye taşınır
}

pub fn stop(hwnd: HWND) {
    // SAFETY: kendi penceremiz.
    unsafe {
        KillTimer(hwnd, TIMER);
        KillTimer(hwnd, TIMER_ROT);
    }
    crate::sys::stop();
    BAR.set(None);
    AI.set(None);
}

/// Seviye → renk (C++ widget'la aynı palet).
pub fn color(level: Level, light: bool) -> u32 {
    match level {
        Level::Critical => 0xE5484D,
        Level::Warn => 0xF0A030,
        Level::Dim if light => 0x707070,
        Level::Dim => 0x9A9A9A,
        Level::Normal if light => 0x1A1A1A,
        Level::Normal => 0xFFFFFF,
    }
}

/// Telefon / `lowmon-ui` için (deck `TOPIC_AI`); veri yoksa None.
pub fn usage_of(st: &State, cfg: &Config, now: i64) -> Option<AiUsage> {
    let s = st.snapshot.as_ref()?;
    // Ham seviye; "eski" ayrı alan (istemci soluk gösterir)
    let (l1, l2) = usage::levels(s, now, &cfg.colors, false);
    let win = |w: &Option<Window>, l: Level| {
        w.map(|w| AiWindow {
            pct: (w.utilization * 10.0).round().clamp(0.0, u16::MAX as f64) as u16,
            resets_at: w.resets_at.unwrap_or(0).max(0) as u64,
            level: match l {
                Level::Warn => 1,
                Level::Critical => 2,
                _ => 0,
            },
        })
    };
    Some(AiUsage {
        session: win(&s.five_hour, l1),
        week: win(&s.seven_day, l2),
        fetched_at: st.fetched_at.max(0) as u64,
        stale: st.stale(now, cfg.refresh_sec),
        source: clip(st.source, AI_TEXT_MAX),
        error: clip(&st.error, AI_TEXT_MAX),
    })
}

/// `WM_COPYDATA` (`lowmon-hook`): olayı kopyalar, kuyruğa alır ve kendine `WM_HOOK` gönderir.
/// Gönderilmiş (sent) mesaj tray thread'i explorer'ı beklerken de gelir (`BAR` ödünçteyken); burada
/// gösterge / balona dokunmak `RefCell` paniğiyle süreci düşürüyordu (0xc0000409, ADR-0053).
/// İleti bizim değilse `false`.
pub fn on_hook(lp: isize) -> bool {
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    // SAFETY: WM_COPYDATA'da lp, gönderen SendMessage'dan dönene dek geçerli bir COPYDATASTRUCT'tır;
    // veri hemen kopyalanır (parse_hook sahipli dizgiler üretir).
    let ev = unsafe {
        let Some(cds) = (lp as *const COPYDATASTRUCT).as_ref() else {
            return false;
        };
        if cds.dwData != HOOK_MAGIC || cds.lpData.is_null() || cds.cbData > HOOK_MAX {
            return false;
        }
        let data = std::slice::from_raw_parts(cds.lpData.cast::<u8>(), cds.cbData as usize);
        lowmon_ai::activity::parse_hook(data)
    };
    if let Some(ev) = ev {
        HOOKS.with_borrow_mut(|q| q.push(ev));
        // SAFETY: kendi penceremiz; kuyruk mesajı, gönderen beklemez.
        unsafe { PostMessageW(OWNER.get() as HWND, WM_HOOK, 0, 0) };
    }
    true
}

/// Oturumun hesabı (ADR-0059): AI sekmesi hesaba göre süzer. Hook org'u yalnız pencere olaylarında
/// yollar; araç olayındaki boş org bilinenle doldurulur, yoksa tray yeniden açılınca iş oturumu
/// varsayılan hesabın bloğunda yanıyordu (kullanıcı, 2026-12-13).
fn remember_session(ev: &mut lowmon_ai::activity::Event) {
    thread_local! {
        static KNOWN: RefCell<Option<std::collections::HashMap<String, String>>> = RefCell::default();
    }
    // Hook'tan gelen değerler dosyaya satır olarak girer: sekme / satır sonu taşıyan reddedilir
    if ev.session.is_empty()
        || ev.session.contains(['\t', '\n', '\r'])
        || ev.org.contains(['\t', '\n', '\r'])
    {
        return;
    }
    let known = KNOWN.with_borrow_mut(|k| {
        let k = k.get_or_insert_with(lowmon_ai::session_orgs);
        let old = k.get(&ev.session).cloned();
        if ev.org.is_empty() {
            ev.org = old.clone().unwrap_or_default();
        }
        k.insert(ev.session.clone(), ev.org.clone());
        old
    });
    // Yeni oturum ya da ilk kez öğrenilen org; shortcut: dosya oturum başına ~50 B büyür, budanmaz
    if known.is_some_and(|o| !o.is_empty() || ev.org.is_empty()) {
        return;
    }
    use std::io::Write;
    let _ = std::fs::create_dir_all(lowmon_ai::data_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(lowmon_ai::session_org_file())
    {
        let _ = writeln!(f, "{}\t{}", ev.session, ev.org);
    }
}

/// `WM_HOOK`: kuyruktaki hook olaylarını etkinlik durumuna işler (kuyruk mesajı: yeniden giriş yok).
pub fn drain_hooks() {
    for mut ev in HOOKS.take() {
        if ev.source == lowmon_ai::activity::Source::Claude {
            remember_session(&mut ev);
            // ADR-0052: kullanıcının yazdığı oturumun hesabı aktif (org'suz = terminal CLI, OAuth hesabı)
            if ev.hook == lowmon_ai::activity::Hook::UserPromptSubmit {
                AI.with_borrow(|a| {
                    if let Some((_, r)) = a {
                        r.set_account(&ev.org);
                    }
                });
            }
            if !ev.arg_keys.is_empty() {
                let tag = if ev.tool.is_empty() {
                    format!("{:?}", ev.hook)
                } else {
                    format!("{:?}:{}", ev.hook, ev.tool)
                };
                if CLAUDE_PROBE.with_borrow_mut(|s| s.insert(tag.clone())) {
                    // ADR-0068 Faz 0: yalnız olay türü ve üst düzey alan adları (değer yok)
                    log(&format!(
                        "claude alt-ajan alanları: {} [{}]",
                        tag, ev.arg_keys
                    ));
                }
            }
        } else if !ev.tool.is_empty() && AG_TOOLS.with_borrow_mut(|t| t.insert(ev.tool.clone())) {
            // ADR-0067 Faz 2 için: yalnız araç adı ve argüman adları (değer yok)
            log(&format!("antigravity araç: {} [{}]", ev.tool, ev.arg_keys));
        }
        // Yalnız tur başı / sonu ve bekleme olaylarında dolu: kayıt araç başına okunmaz
        let title = (!ev.host.is_empty())
            .then(|| session_title(&ev.host))
            .flatten();
        activity_changed(|a| {
            a.apply(&ev, now());
            if let Some(t) = title {
                a.set_title(&ev.session, t);
            }
        });
    }
    if LABELS.with_borrow(|l| !l.is_empty()) {
        ORG_LABELS.set(lowmon_ai::org_labels());
    }
}

/// Etkinlik durumunu değiştirir; gösterilecek durum değiştiyse balonu ve Claude simgesini günceller.
fn activity_changed(f: impl FnOnce(&mut lowmon_ai::activity::Activity)) {
    let (changed, wait) = ACTIVITY.with_borrow_mut(|a| {
        let keys =
            |a: &lowmon_ai::activity::Activity| [true, false].map(|w| bubble_key(&a.split(w)));
        let (before, waited) = (keys(a), a.any_waiting());
        f(a);
        let wait = (a.any_waiting() != waited).then_some(!waited);
        (keys(a) != before, wait)
    });
    if let Some(raise) = wait {
        input_alarm(raise); // kilit dışında: deck geri çağrısı ACTIVITY'ye dokunabilir
    }
    if changed {
        show_activity();
        render(); // simge rengi (render içindeki prune bir şey düşürmezse buraya dönmez)
    }
}

/// Claude simgesinin etkinlik rengi (ADR-0051); etkinlik yoksa `None` (veri durumu rengi kalır).
fn activity_rgb(light: bool) -> Option<u32> {
    let kind = ACTIVITY.with_borrow(|a| a.kinds().map(|(k, _)| k).min())?;
    Some(kind_rgb(kind, light))
}

fn wave_phase(now_ms: i64) -> u8 {
    ((now_ms.rem_euclid(BLINK_PERIOD_MS) * WAVE_STEPS) / BLINK_PERIOD_MS) as u8
}

/// Antigravity etkinlik rengi / dalga fazı (ADR-0066): çalışırken 4-renk dalgası (4 Hz),
/// bekliyor/hata/bitti sabit uyarı rengi.
fn ag_activity(light: bool) -> (Option<u32>, Option<u8>) {
    use lowmon_ai::activity::{Kind, Source};
    let Some(kind) =
        ACTIVITY.with_borrow(|a| a.kinds_for(Source::Antigravity).map(|(k, _)| k).min())
    else {
        return (None, None);
    };
    if kind == Kind::Working {
        (
            Some(color(Level::Normal, light)),
            Some(wave_phase(lowmon_ai::fetch::now_ms())),
        )
    } else {
        (Some(kind_rgb(kind, light)), None)
    }
}

/// Hesabın (giriş sırası) etkinlik rengi: her blok kendi oturumlarıyla yanar, hepsi aynı anda yanıp
/// söner (kullanıcı, 2026-12-13). Hesabı bilinmeyen oturum ilk bloğun.
fn account_rgb(i: usize, light: bool) -> Option<u32> {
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
        Kind::Working => blink(color(Level::Normal, light), lowmon_ai::fetch::now_ms()),
    }
}

/// "Bitti" yeşili: simge ve balon kenarı (ADR-0051).
fn done_rgb(light: bool) -> u32 {
    if light { 0x2E7D32 } else { 0x66BB6A }
}

/// Metin rengi ↔ sarı `#FFB74D`, `sin²` ile `BLINK_LEVELS` kademede, `BLINK_PERIOD_MS` tur; zaman tabanlı
/// (zamanlayıcı kayması rengi bozmaz). Kademe: aynı renk art arda gelir, `blink_tick` çizimi atlar.
fn blink(base: u32, now_ms: i64) -> u32 {
    const YELLOW: u32 = 0xFFB74D;
    let t = now_ms.rem_euclid(BLINK_PERIOD_MS) as f32 / BLINK_PERIOD_MS as f32;
    let k = ((std::f32::consts::PI * t).sin().powi(2) * BLINK_LEVELS).round() / BLINK_LEVELS;
    let ch = |s: u32| {
        let (a, b) = (((base >> s) & 0xFF) as f32, ((YELLOW >> s) & 0xFF) as f32);
        ((a + (b - a) * k).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

/// Yanıp sönme zamanlayıcısı yalnız Claude ya da Antigravity "çalışıyor" ve ilgili blok görünürken kurulu.
fn sync_blink() {
    use lowmon_ai::activity::Source;
    let (c_work, ag_work) = ACTIVITY.with_borrow(|a| {
        (
            a.has_working(Source::Claude),
            a.has_working(Source::Antigravity),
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
    let active = (c_work && visible(Provider::Claude)) || (ag_work && visible(Provider::Gemini));
    let owner = OWNER.get() as HWND;
    // SAFETY: kendi penceremiz; çalışan zamanlayıcıyı yeniden kurmak yalnız süresini yeniler.
    unsafe {
        if active {
            SetTimer(owner, TIMER_BLINK, BLINK_STEP_MS, None);
        } else {
            KillTimer(owner, TIMER_BLINK);
        }
    }
}

/// Etkinliği olan blokların yalnız simgesini boyar; biri hazır değilse `false` (tam `render` gerekir).
fn recolor(light: bool) -> bool {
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
                Provider::Codex => (None, None),
            };
            rgb.is_none_or(|rgb| b.recolor(BLOCK + k, rgb, wave))
        })
    })
}

/// `TIMER_BLINK`: Claude rengi ya da Antigravity dalga fazı değiştiyse yeniden çizer (≤ 4 çizim/s, ADR-0051/0066).
pub fn blink_tick() {
    use lowmon_ai::activity::Source;
    let (c_work, ag_work) = ACTIVITY.with_borrow(|a| {
        (
            a.has_working(Source::Claude),
            a.has_working(Source::Antigravity),
        )
    });
    let now_ms = lowmon_ai::fetch::now_ms();
    // Kademe yeter: tema (kayıt defteri) her tikte okunmaz, değişimi `DEFER_THEME` çizer
    let c = c_work.then(|| blink(color(Level::Normal, false), now_ms));
    let w = ag_work.then(|| wave_phase(now_ms));
    if BLINK_LAST.replace(Some((c, w))) != Some((c, w)) {
        let (at, light) = RENDERED.get();
        // Tam tur sürer: Codex / Gemini okuması ve süre metinleri `render`'da
        if !(0..RENDER_EVERY_MS).contains(&(now_ms - at)) || !recolor(light) {
            render();
        }
    }
    // Balonun üzerine gelince saydamlaşma (ADR-0069)
    if BAR.with_borrow_mut(|b| b.as_mut().is_some_and(Bar::bubble_track)) {
        // SAFETY: kendi penceremiz.
        unsafe { SetTimer(OWNER.get() as HWND, TIMER_HOVER, HOVER_STEP_MS, None) };
    }
    // Ayrıntılı balon karesi (ADR-0067): kare değiştiyse balon yeniden yazılır (metin aynıysa çizim yok)
    let (t0, frame, more) = ANIM.get();
    if VERBOSE.get() && more && ((now_ms - t0) / lowmon_ai::activity::FRAME_MS) as u32 != frame {
        show_activity();
    }
}

/// Claude girdi bekliyor (izin istemi / soru): deck'e alarm olayı → telefon alarm bandı + perde, LM UI bandı.
/// shortcut: servis olay deposuna yazılmaz (sıcaklık alarmı gibi, `sys.rs` `push_temp`).
fn input_alarm(raise: bool) {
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
fn bubble_key(a: &lowmon_ai::activity::Activity) -> Option<(lowmon_ai::activity::Kind, String)> {
    if VERBOSE.get() {
        a.verbose_lines(text::lang(), None).map(|(k, t, _)| (k, t))
    } else {
        a.lines(text::lang())
    }
}

/// "Çalışıyor" balonunun metni. Ayrıntılı görünümde plan adımı değişince animasyon baştan başlar; kare
/// `TIMER_BLINK` tikinde ilerler (≤ 4 çizim/s, ADR-0067).
fn working_text() -> Option<(lowmon_ai::activity::Kind, String)> {
    use lowmon_ai::activity::FRAME_MS;
    let a = ACTIVITY.with_borrow(|a| a.split(true));
    if !VERBOSE.get() {
        return a.lines(text::lang());
    }
    let now_ms = lowmon_ai::fetch::now_ms();
    let step = a.shown_step().map(|(i, n, t)| (i, n, t.to_owned()));
    let mut t0 = ANIM.get().0;
    if STEP_SEEN.with_borrow(|s| *s != step) {
        STEP_SEEN.set(step);
        t0 = now_ms;
    }
    let frame = ((now_ms - t0).max(0) / FRAME_MS) as u32;
    let Some((kind, t, more)) = a.verbose_lines(text::lang(), Some(frame)) else {
        ANIM.set((t0, 0, false));
        return None;
    };
    ANIM.set((t0, frame, more));
    Some((kind, t))
}

/// Güncel etkinliği AI bloğunun üstündeki iki balona yazar (etkinlik yoksa / `[ai] bubble = false` → gizler):
/// altta çalışan oturum, üstte bekliyor / hata / bitti (ADR-0070).
fn show_activity() {
    use lowmon_ai::activity::Kind;
    let on = BUBBLE.get();
    let working = working_text().filter(|_| on);
    let alert = ACTIVITY
        .with_borrow(|a| bubble_key(&a.split(false)))
        .filter(|_| on);
    // Çalışıyor 10 s sonra solar (ayrıntılı görünümde solmaz: adım görünür kalsın, ADR-0067);
    // bekliyor, bitti, hata tıklanana dek kalır (ADR-0060)
    let fade = (!VERBOSE.get() && working.is_some()).then_some(FADE_AFTER_MS);
    // kayan yazıda balon daralmaz; adım değişince (kare 0) serbest kalır
    let (_, frame, more) = ANIM.get();
    let hold = VERBOSE.get() && more && frame > 0;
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
fn test_bubble() -> bool {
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
    // SAFETY: kendi penceremiz.
    unsafe { SetTimer(OWNER.get() as HWND, TIMER_FADE, FADE_AFTER_MS, None) };
    true
}

/// `TIMER_FADE`: ilk tetiklemede adım aralığına geçer, her adımda balonu biraz daha soldurur.
pub fn fade_tick(hwnd: HWND) {
    let more = BAR.with_borrow_mut(|b| b.as_mut().is_some_and(|b| b.fade_bubble(32)));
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

fn recreate_bar(blocks: usize) {
    let hwnd = OWNER.get() as HWND;
    if hwnd.is_null() {
        return;
    }
    let tb = lowmon_taskbar::Config::load(&lowmon_taskbar::config_path()).unwrap_or_default();
    let mut monitors = vec![tb.sys.monitor];
    monitors.extend(std::iter::repeat_n(tb.ai.monitor, blocks));
    BAR_SLOTS.set(blocks);
    BAR.set(None);
    BAR.set(Some(Bar::new(hwnd, WM_BAR, tb, &monitors)));
    crate::sys::render();
}

/// Son durumla göstergeyi çizer (veri hiç yoksa gizler) ve deck'e yayınlar (değiştiyse gider).
/// 30 s'lik turda da çağrılır: süresi dolan etkinlik kayıtları burada düşer (kayıt yoksa iş yok).
pub fn render() {
    let now = now();
    if ACTIVITY.with_borrow(|a| a.has_stale(now)) {
        activity_changed(|a| {
            a.prune(now);
        });
    }
    AI.with_borrow(|a| {
        let Some((cfg, run)) = a else { return };
        if PROVIDERS.with_borrow(|p| p.contains(&Provider::Gemini)) {
            poll_gemini(now, cfg.refresh_sec);
        }
        let slots = PROVIDERS.with_borrow(|p| slots_of(p));
        let side = MODE.get() == AiMode::Side;
        let blocks = if side { slots.len() } else { 1 };
        if side && BAR_SLOTS.get() != blocks {
            recreate_bar(blocks);
        }
        let st = run.state();
        let u = usage_of(&st, cfg, now);
        if LAST_AI.with_borrow(|l| l.as_ref() != Some(&u)) {
            crate::DECK.with_borrow(|d| {
                if let Some(d) = d {
                    d.hub.set_ai(u.clone());
                }
            });
            LAST_AI.set(Some(u));
        }
        BAR.with_borrow_mut(|b| {
            let Some(b) = b else { return };
            if !SHOW.get() {
                for i in 0..blocks {
                    b.hide(BLOCK + i);
                }
                return;
            }
            let light = lowmon_taskbar::light_theme();
            RENDERED.set((lowmon_ai::fetch::now_ms(), light));
            // Her Claude bloğu kendi hesabının oturumlarıyla yanar (balon gösterilenin bloğundan, `bubble_block`)
            let grid = |(p, i): (Provider, usize)| match p {
                Provider::Claude if LABELS.with_borrow(|l| !l.is_empty()) => {
                    account_grid(&st, i, cfg, now, light, account_rgb(i, light))
                }
                Provider::Claude => provider_grid(p, &st, cfg, now, light, activity_rgb(light)),
                Provider::Codex => provider_grid(p, &codex_state(now), cfg, now, light, None),
                Provider::Gemini => gemini_grid(i, cfg, now, light),
            };
            if side {
                for (k, &s) in slots.iter().enumerate() {
                    b.show(BLOCK + k, grid(s));
                }
            } else if !slots.is_empty() {
                b.show(BLOCK, grid(slots[ROT.get() % slots.len()]));
            }
        });
    });
}

/// Codex: yerel oturum dosyasından (ADR-0047); en çok 10 sn'de bir okunur.
fn codex_state(now: i64) -> State {
    CODEX.with_borrow_mut(|c| {
        if c.0 == 0 || now - c.0 >= 10 {
            *c = (
                now,
                lowmon_ai::codex::state(&lowmon_ai::codex::home_dir().join("sessions"), now),
            );
        }
        c.1.clone()
    })
}

/// Sağlayıcı bloğu: canlı veri; veri hiç yoksa boş anlık görüntüyle gri `S —` / `W —` (ADR-0045).
/// `activity`: Claude Code etkinlik rengi (ADR-0051), varsa simge onunla boyanır.
fn provider_grid(
    p: Provider,
    st: &State,
    cfg: &Config,
    now: i64,
    light: bool,
    activity: Option<u32>,
) -> Grid {
    let empty = Default::default();
    let s = st.snapshot.as_ref().unwrap_or(&empty);
    let stale = st.snapshot.is_none() || st.stale(now, cfg.refresh_sec);
    let [t1, t2] = text::lines(s, now, cfg.language);
    let (v1, v2) = usage::levels(s, now, &cfg.colors, stale);
    // Simge renksiz: canlıyken metin rengi; eski/veri yokken gri; kullanıcının düzeltebileceği giriş
    // hatasında turuncu (issue #101). Diğer hatalar gri kalır (ADR-0047 §5, Codex).
    let icon = activity.unwrap_or_else(|| {
        color(
            if hint(&st.error).is_some() {
                Level::Warn
            } else if stale {
                Level::Dim
            } else {
                Level::Normal
            },
            light,
        )
    });
    Grid::lines([
        Line {
            text: t1,
            rgb: color(v1, light),
        },
        Line {
            text: t2,
            rgb: color(v2, light),
        },
    ])
    .with_icon(p, icon)
}

/// Gösterge yuvaları (ADR-0059, ADR-0064): sağlayıcı sırası; Claude giriş sayısı, Gemini havuz sayısı kadar.
fn slots_of(provs: &[Provider]) -> Vec<(Provider, usize)> {
    let claude_n = LABELS.with_borrow(Vec::len).max(1);
    let gemini_n = gemini_len().max(1);
    provs
        .iter()
        .flat_map(|&p| {
            let count = match p {
                Provider::Claude => claude_n,
                Provider::Gemini => gemini_n,
                Provider::Codex => 1,
            };
            (0..count).map(move |i| (p, i))
        })
        .collect()
}

fn group_badge(groups: &[lowmon_ai::antigravity::QuotaGroup], idx: usize) -> Option<char> {
    if groups.len() < 2 {
        return None;
    }
    let name = groups.get(idx)?.name.as_str();
    let ch = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or('?', |c| c.to_lowercase().next().unwrap_or(c));
    Some(ch)
}

fn gemini_grid(i: usize, cfg: &Config, now: i64, light: bool) -> Grid {
    let groups = gemini_groups();
    let (ag_rgb, ag_wave) = ag_activity(light);
    let grid = match groups.get(i) {
        Some(g) => {
            let st = State {
                snapshot: Some(g.snapshot),
                fetched_at: g.fetched_at,
                source: g.source,
                // Varsayılan `false` durumu hep "eski" (soluk) çizdiriyordu; veri yalnız istemci açıkken gelir
                active: true,
                ..Default::default()
            };
            let grid = provider_grid(Provider::Gemini, &st, cfg, now, light, ag_rgb);
            match group_badge(&groups, i) {
                Some(b) => grid.with_badge(b),
                None => grid,
            }
        }
        None => {
            let mut g = placeholder_grid(Provider::Gemini, cfg, now, light);
            if let Some(rgb) = ag_rgb
                && let Some(ic) = &mut g.icon
            {
                ic.rgb = rgb;
            }
            g
        }
    };
    match ag_wave {
        Some(phase) => grid.with_wave(phase),
        None => grid,
    }
}

/// Org'un giriş sırası; org'suz oturum varsayılan (ilk) giriş. Bilinmiyorsa None.
fn account_of(org: &str) -> Option<usize> {
    LABELS.with_borrow(|labels| {
        let label = if org.is_empty() {
            labels.first().cloned()
        } else {
            ORG_LABELS.with_borrow(|m| m.get(org).cloned())
        }?;
        labels.iter().position(|l| *l == label)
    })
}

/// Hesap bloğunun rozet harfi (ADR-0059).
fn account_letter(cfg: &Config, label: &str) -> char {
    cfg.account_name(label)
        .chars()
        .next()
        .map_or('?', |c| c.to_lowercase().next().unwrap_or(c))
}

/// Balonun köşesindeki hesap harfi: yalnız birden çok Claude hesabı gösterilirken ve hesap biliniyorsa.
fn bubble_letter(working: bool) -> Option<char> {
    let a = ACTIVITY.with_borrow(|a| a.split(working));
    if a.shown_source() != Some(lowmon_ai::activity::Source::Claude) {
        return None;
    }
    let i = account_of(a.shown_org()?)?;
    let label = LABELS.with_borrow(|l| l.get(i).cloned())?;
    AI.with_borrow(|ai| ai.as_ref().map(|(cfg, _)| account_letter(cfg, &label)))
}

/// Balonun çıktığı blok (`working`: hangi balon): yan yana görünümde kaynağa göre (Antigravity ise ilk
/// Gemini bloğu, Claude ise gösterilen oturumun hesap bloğu).
fn bubble_block(working: bool) -> usize {
    if MODE.get() != AiMode::Side {
        return BLOCK;
    }
    let a = ACTIVITY.with_borrow(|a| a.split(working));
    let want = if a.shown_source() == Some(lowmon_ai::activity::Source::Antigravity) {
        (Provider::Gemini, 0)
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

/// Bir Claude hesabının bloğu: simgede görünen adın baş harfi rozet (ADR-0059).
fn account_grid(
    st: &State,
    i: usize,
    cfg: &Config,
    now: i64,
    light: bool,
    activity: Option<u32>,
) -> Grid {
    let label = LABELS.with_borrow(|l| l.get(i).cloned().unwrap_or_default());
    // Ada göre: işçinin listesi (kopya giriş düştü) tray açıldığındakinden kısa olabilir
    let one = match st.accounts.iter().find(|a| a.label == label) {
        Some(a) => State {
            snapshot: a.snapshot,
            fetched_at: a.fetched_at,
            error: a.error.clone(),
            active: st.active,
            ..Default::default()
        },
        // İlk sorgu gelmeden: gri `S —`
        None => State::default(),
    };
    let badge = account_letter(cfg, &label);
    provider_grid(Provider::Claude, &one, cfg, now, light, activity).with_badge(badge)
}

/// Veri okuyucusu olmayan sağlayıcı (Codex / Gemini, ADR-0047): gri `S —` / `W —`.
fn placeholder_grid(p: Provider, cfg: &Config, now: i64, light: bool) -> Grid {
    let dim = color(Level::Dim, light);
    let [t1, t2] = text::lines(&Default::default(), now, cfg.language);
    Grid::lines([Line { text: t1, rgb: dim }, Line { text: t2, rgb: dim }]).with_icon(p, dim)
}

/// `TIMER_ROT`: `rotate` modunda sıradaki sağlayıcıya geçer.
pub fn rotate_tick() {
    ROT.set(ROT.get().wrapping_add(1));
    render();
    sync_blink();
}

/// `taskbar.toml` `[ai]` anahtarını değiştirir, sonra göstergeyi yeniden kurar (menü seçimleri).
fn set_cfg(hwnd: HWND, key: &str, value: &str) {
    let path = lowmon_taskbar::config_path();
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let new = lowmon_taskbar::set_ai_key(&old, key, value);
    let r = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|_| lowmon_ai::win::write_atomic(&path, new.as_bytes()));
    if let Err(e) = r {
        log(&format!("taskbar.toml yazılamadı: {e}"));
        message(
            hwnd,
            &format!("{}: {e}", tr("Ayar yazılamadı", "Could not write config")),
            MB_ICONERROR,
        );
        return;
    }
    start(hwnd);
}

/// Menü: görünüm modu.
pub fn set_view(hwnd: HWND, mode: AiMode) {
    let v = if mode == AiMode::Side {
        "side"
    } else {
        "rotate"
    };
    set_cfg(hwnd, "mode", &format!("\"{v}\""));
}

/// Menü: sağlayıcıyı aç/kapat (en az biri açık kalır).
pub fn toggle_provider(hwnd: HWND, p: Provider) {
    let mut list = PROVIDERS.with_borrow(Vec::clone);
    if let Some(i) = list.iter().position(|&x| x == p) {
        if list.len() > 1 {
            list.remove(i);
        }
    } else {
        list.push(p);
        list.sort_by_key(|x| Provider::ALL.iter().position(|a| a == x));
    }
    let v: Vec<String> = list.iter().map(|p| format!("\"{}\"", p.key())).collect();
    set_cfg(hwnd, "providers", &format!("[{}]", v.join(", ")));
}

/// Gösterge tıklamasında çağıranın yapacağı iş.
#[derive(Debug, PartialEq, Eq)]
pub enum Click {
    None,
    /// sağ tık → tray menüsü
    Menu,
    /// AI bloğuna sol tık → `lowmon-ui` AI sekmesi (rapor)
    Report,
    /// sistem ızgarasına sol tık → `lowmon-ui` Canlı sekmesi
    Live,
}

/// Taskbar olayı; `block` = tıklanan blok (`EV_MOVED`'da anlamsız).
pub fn on_bar(ev: usize, block: usize) -> Click {
    match ev {
        EV_MOVED => {
            BAR.with_borrow_mut(|b| b.as_mut().map(Bar::layout));
            Click::None
        }
        EV_LEFT if block == crate::sys::BLOCK => Click::Live,
        EV_BUBBLE => {
            focus_shown();
            Click::None
        }
        // Balon görünürken AI bloğuna tık da oturuma götürür (ADR-0053; çalışırken balon tıklanamaz)
        EV_LEFT
            if BAR.with_borrow(|b| b.as_ref().is_some_and(Bar::bubble_visible)) && {
                let a = clicked();
                a.shown_window().is_some() || a.shown_host().is_some()
            } =>
        {
            focus_shown();
            Click::None
        }
        EV_LEFT => Click::Report,
        EV_RIGHT => Click::Menu,
        _ => Click::None,
    }
}

/// Tıkın hedefi: dikkat balonundaki oturum, yoksa çalışan (AI bloğuna tık, ADR-0070).
fn clicked() -> lowmon_ai::activity::Activity {
    ACTIVITY.with_borrow(|a| {
        let alert = a.split(false);
        if alert.is_empty() {
            a.split(true)
        } else {
            alert
        }
    })
}

/// Balona (ya da balon görünürken AI bloğuna) tık: gösterilen oturumun penceresini (terminal / VS Code / Claude) öne getirir; "bitti" /
/// "hata" ise kayıt da silinir (ADR-0051). Tutamaç `lowmon-hook`'tan gelir; geçersiz / görünmezse
/// yalnız silme. Tık bu sürece girdi olarak geldiğinden `SetForegroundWindow` ön plan kilidine takılmaz.
fn focus_shown() {
    focus_window();
    open_host_session();
    activity_changed(|a| {
        a.dismiss_shown();
    });
}

/// Claude masaüstü oturumuysa o oturumu açar: `claude://code/continue?session=local_…` (ADR-0051 eki).
/// Kimlik `activity::parse_hook`'ta biçimce denetlendi (URL'ye ek parametre giremez).
// shortcut: belgelenmemiş masaüstü derin bağlantısı; uygulama yolu değiştirirse yalnız pencere öne gelir.
fn open_host_session() {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let Some(host) = clicked().shown_host().map(String::from) else {
        return;
    };
    let url = format!("claude://code/continue?session={host}");
    // `claude://` hep varsayılan masaüstü profiline gider; ek profilin (`%APPDATA%\Claude-<ad>`) oturumu
    // orada yok, yeni oturum açılıyordu. Bağlantı o profilin çalışan örneğine argümanla verilir (kullanıcı
    // elle doğruladı, 2026-12-13). shortcut: yalnız MSIX kurulumunun `claude-desktop.exe` takma adı.
    let appdata = env_path("APPDATA");
    let found = appdata
        .as_deref()
        .and_then(|d| other_profile(d, &host))
        .or_else(|| msix_roots().find_map(|d| other_profile(&d, &host)));
    let (file, params) = match (appdata.as_deref(), found) {
        (Some(appdata), Some(dir)) => {
            let Some(exe) = env_path("LOCALAPPDATA")
                .map(|d| d.join(r"Microsoft\WindowsApps\claude-desktop.exe"))
                .filter(|p| p.is_file())
            else {
                return; // yalnız pencere öne gelir
            };
            // Yalnız klasör adı: çalışan Claude örneği `%APPDATA%\<ad>` ile başlatıldı;
            // MSIX bu yolu LocalCache'e yönlendirir.
            let Some(profile) = dir.file_name() else {
                return;
            };
            let params = format!(
                "--user-data-dir=\"{}\" {url}",
                appdata.join(profile).display()
            );
            (exe.to_string_lossy().into_owned(), Some(params))
        }
        _ => (url, None),
    };
    let params = params.map(|p| crate::wide(&p));
    // SAFETY: NUL sonlu dizgeler; dönüş değeri yalnız günlük için.
    let r = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            crate::wide("open").as_ptr(),
            crate::wide(&file).as_ptr(),
            params.as_ref().map_or(ptr::null(), |p| p.as_ptr()),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (r as isize) <= 32 {
        log(&format!("claude:// açılamadı ({})", r as isize));
    }
}

fn env_path(k: &str) -> Option<std::path::PathBuf> {
    std::env::var_os(k).map(Into::into)
}

/// Klasörün içindekiler; okunamazsa boş.
fn dirs(p: std::path::PathBuf) -> impl Iterator<Item = std::path::PathBuf> {
    std::fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}

fn named(p: &std::path::Path, f: impl Fn(&str) -> bool) -> bool {
    p.file_name().is_some_and(|n| f(&n.to_string_lossy()))
}

/// MSIX kurulumu: paket klasörü `Claude_<id>` sabitlenmez, `Claude_` önekiyle taranır;
/// oturumlar `%LOCALAPPDATA%\Packages\Claude_*\LocalCache\Roaming\Claude-<ad>` altında.
fn msix_roots() -> impl Iterator<Item = std::path::PathBuf> {
    env_path("LOCALAPPDATA")
        .into_iter()
        .flat_map(|d| dirs(d.join("Packages")))
        .filter(|p| named(p, |n| n.starts_with("Claude_")))
        .map(|p| p.join(r"LocalCache\Roaming"))
}

/// Profildeki oturum kaydı: `claude-code-sessions\*\*\<host>.json`.
fn session_record(profile: std::path::PathBuf, host: &str) -> Option<std::path::PathBuf> {
    let file = format!("{host}.json");
    dirs(profile.join("claude-code-sessions"))
        .flat_map(dirs)
        .map(|p| p.join(&file))
        .find(|p| p.is_file())
}

/// Oturumun ek Claude masaüstü profili (`<appdata>\Claude-*`).
fn other_profile(appdata: &std::path::Path, host: &str) -> Option<std::path::PathBuf> {
    dirs(appdata.to_path_buf())
        .filter(|p| named(p, |n| n.starts_with("Claude-")))
        .find(|p| session_record(p.clone(), host).is_some())
}

/// Masaüstü oturumunun balon başlığı (ADR-0071); kayıt varsayılan ya da ek profilde aranır.
// shortcut: belgelenmemiş kayıt biçimi; değişirse balon klasör adına döner.
fn session_title(host: &str) -> Option<String> {
    let data = env_path("LOCALAPPDATA").map(|d| d.join("Claude-Data"));
    let file = env_path("APPDATA")
        .into_iter()
        .chain(msix_roots())
        .flat_map(dirs)
        .filter(|p| named(p, |n| n == "Claude" || n.starts_with("Claude-")))
        .chain(data.into_iter().flat_map(dirs))
        .find_map(|p| session_record(p, host))?;
    lowmon_ai::activity::record_title(&std::fs::read(file).ok()?)
}

fn focus_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, IsWindow, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };
    let Some(w) = clicked().shown_window() else {
        return;
    };
    let w = w as HWND;
    // SAFETY: tutamaç dışarıdan geldi; IsWindow ile doğrulanır, yalnız pencere durumu çağrıları.
    unsafe {
        if IsWindow(w) == 0 || IsWindowVisible(w) == 0 {
            log("balon tıklaması: oturum penceresi yok");
            return;
        }
        if IsIconic(w) != 0 {
            ShowWindow(w, SW_RESTORE);
        }
        SetForegroundWindow(w);
    }
}

/// Explorer yeniden başladı ya da monitör düzeni değişti: bloklar taskbar'larına yeniden kurulur.
pub fn taskbar_created() {
    BAR.with_borrow_mut(|b| b.as_mut().map(Bar::reset))
        .unwrap_or(())
}

/// Uyku / ekran değişimi: bloklar taskbar'dan sökülür, `taskbar_created` geri kurar (ADR-0053).
pub fn pause() {
    BAR.with_borrow_mut(|b| b.as_mut().map(Bar::pause))
        .unwrap_or(())
}

pub fn refresh_now() {
    if let Ok(mut g) = GEMINI.lock() {
        g.last_fetch = 0;
    }
    AI.with_borrow(|a| {
        if let Some((_, r)) = a {
            r.refresh_now();
        }
    });
    render();
}

/// Tooltip için "%33/%68" (oturum/hafta); veri yoksa None.
pub fn short() -> Option<String> {
    AI.with_borrow(|a| {
        let (cfg, run) = a.as_ref()?;
        short_text(&run.state(), cfg.language)
    })
}

/// Sorgu hatası varsa yalnız "⚠ hata" (issue #101; yüzdeler zaten eski, tooltip 127 karakterde kesilir).
fn short_text(st: &State, lang: text::Lang) -> Option<String> {
    if !st.error.is_empty() {
        return Some(format!("⚠ {}", clip(&st.error, 40)));
    }
    short_of(st.snapshot.as_ref()?, lang)
}

/// Sorgu hatası Claude Code girişinden kaynaklanıyorsa çözüm ipucu (issue #101): tray, CLI açıkken
/// token'ı bilerek yenilemez (`fetch.rs` `may_refresh`); kullanıcı `claude` ile yeniletmeli.
pub fn hint(err: &str) -> Option<&'static str> {
    use text::Msg::*;
    let l = text::lang();
    [OAuthNoLogin, OAuthExpired, OAuthDenied, RefreshPrefix]
        .into_iter()
        .any(|m| err.contains(text::t(l, m)))
        .then(|| {
            tr(
                "Çözüm: terminalde `claude` çalıştırın, sonra Şimdi yenile",
                "Fix: run `claude` in a terminal, then Refresh now",
            )
        })
}

fn short_of(s: &lowmon_ai::api::Snapshot, lang: text::Lang) -> Option<String> {
    let p = |w: &Option<lowmon_ai::api::Window>| {
        w.map_or("–".into(), |w| text::pct(lang, w.utilization))
    };
    (s.five_hour.is_some() || s.seven_day.is_some())
        .then(|| format!("{}/{}", p(&s.five_hour), p(&s.seven_day)))
}

/// Aktif hesabın org'u (ADR-0052); boş = OAuth hesabı.
fn account() -> String {
    AI.with_borrow(|a| a.as_ref().map(|(_, r)| r.account()).unwrap_or_default())
}

/// sessionKey (yalnız varsayılan hesap; org'lu hesaplar OAuth girişiyle, ADR-0052).
fn session_file() -> std::path::PathBuf {
    lowmon_ai::data_dir().join("session.bin")
}

/// Panodaki metin (CF_UNICODETEXT); geçerli bir anahtar okunduysa pano temizlenir.
/// Dönen tampon sır içerebilir: çağıran sıfırlar.
fn take_clipboard_key(hwnd: HWND) -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: pano bu fonksiyonda açılıp kapanır; kilitli bellek NUL sonlu UTF-16.
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return None;
        }
        let mut buf: Vec<u16> = Vec::new();
        let h = GetClipboardData(CF_UNICODETEXT);
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let n = (0..).take_while(|&i| *p.add(i) != 0).count();
                buf.extend_from_slice(std::slice::from_raw_parts(p, n));
                GlobalUnlock(h);
            }
        }
        let text = String::from_utf16_lossy(&buf);
        lowmon_ai::win::wipe(&mut buf);
        let key = lowmon_ai::creds::parse_session_key(&text).map(str::to_owned);
        let mut text = text.into_bytes();
        lowmon_ai::win::wipe(&mut text);
        if key.is_some() {
            EmptyClipboard(); // sır panoda kalmasın
        }
        CloseClipboard();
        key
    }
}

fn message(hwnd: HWND, text: &str, flags: u32) {
    // SAFETY: NUL sonlu dizgeler; modal kutu.
    unsafe {
        MessageBoxW(
            hwnd,
            crate::wide(text).as_ptr(),
            crate::wide("LowMonitor AI").as_ptr(),
            flags,
        )
    };
}

/// "Panodan sessionKey kaydet" (C++ widget ile aynı akış).
pub fn save_key(hwnd: HWND) {
    let Some(key) = take_clipboard_key(hwnd) else {
        message(
            hwnd,
            tr(
                "Panoda sessionKey yok. claude.ai çerezlerinden sessionKey değerini (sk-ant-…) kopyalayıp tekrar deneyin.",
                "No sessionKey on the clipboard. Copy the sessionKey value (sk-ant-…) from the claude.ai cookies and try again.",
            ),
            MB_ICONWARNING,
        );
        return;
    };
    let r = lowmon_ai::fetch::save_session_key(&session_file(), &key);
    let mut key = key.into_bytes();
    lowmon_ai::win::wipe(&mut key);
    match r {
        Ok(()) => {
            message(
                hwnd,
                tr(
                    "sessionKey kaydedildi (DPAPI).",
                    "sessionKey saved (DPAPI).",
                ),
                MB_ICONINFORMATION,
            );
            refresh_now();
        }
        Err(e) => {
            log(&format!("sessionKey kaydedilemedi: {e}"));
            message(
                hwnd,
                &format!(
                    "{}: {e}",
                    tr("sessionKey kaydedilemedi", "Could not save sessionKey")
                ),
                MB_ICONERROR,
            );
        }
    }
}

/// "sessionKey'i sil"
pub fn delete_key() {
    if let Err(e) = std::fs::remove_file(session_file()) {
        log(&format!("sessionKey silinemedi: {e}"));
    }
    refresh_now();
}

fn claude_settings() -> std::path::PathBuf {
    lowmon_ai::claude_dir().join("settings.json")
}

#[derive(Clone, Copy)]
enum HookTarget {
    Claude,
    Antigravity,
}

fn hook_exe() -> Result<std::path::PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("lowmon-hook.exe");
    if !exe.exists() {
        return Err(format!("{} yok", exe.display()));
    }
    Ok(exe)
}

/// JSON hook dosyasına bizim girdileri yazar / siler; `when(metin)` `false` ise dokunmaz (`Ok(false)`).
fn write_hooks(
    target: HookTarget,
    path: &std::path::Path,
    install: bool,
    when: impl FnOnce(&str) -> bool,
) -> Result<bool, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    if !when(&text) {
        return Ok(false);
    }
    let out = if install {
        let exe = hook_exe()?;
        match target {
            HookTarget::Claude => {
                lowmon_ai::hooks::install(&text, &lowmon_ai::hooks::command(&exe))?
            }
            HookTarget::Antigravity => {
                lowmon_ai::hooks::ag_install(&text, &lowmon_ai::hooks::ag_command(&exe))?
            }
        }
    } else {
        let res = match target {
            HookTarget::Claude => lowmon_ai::hooks::uninstall(&text)?,
            HookTarget::Antigravity => lowmon_ai::hooks::ag_uninstall(&text)?,
        };
        match res {
            Some(t) => t,
            None => return Ok(false),
        }
    };
    let bak = path.with_extension("json.lowmon-backup");
    if !text.is_empty() && !bak.exists() {
        std::fs::write(&bak, &text).map_err(|e| e.to_string())?;
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    lowmon_ai::win::write_atomic(path, out.as_bytes()).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Açılışta: hook'lar kuruluysa ama olay listesi eskiyse (ADR-0051 / ADR-0066) kendi girdilerimizi yeniler, sessiz.
fn upgrade_hooks() {
    for (target, path, outdated) in [
        (
            HookTarget::Claude,
            claude_settings(),
            lowmon_ai::hooks::outdated as fn(&str) -> bool,
        ),
        (
            HookTarget::Antigravity,
            lowmon_ai::hooks::ag_config_path(),
            lowmon_ai::hooks::ag_outdated as fn(&str) -> bool,
        ),
    ] {
        match write_hooks(target, &path, true, outdated) {
            Ok(true) => log(&format!(
                "hook olay listesi güncellendi: {}",
                path.display()
            )),
            Ok(false) => {}
            Err(e) => log(&format!("hook güncellenemedi: {e}")),
        }
    }
}

fn install_hooks(hwnd: HWND, target: HookTarget, install: bool) {
    let path = match target {
        HookTarget::Claude => claude_settings(),
        HookTarget::Antigravity => lowmon_ai::hooks::ag_config_path(),
    };
    let r = write_hooks(target, &path, install, |_| true);
    let name = match target {
        HookTarget::Claude => "Claude Code",
        HookTarget::Antigravity => "Antigravity",
    };
    match r {
        Ok(changed) => {
            log(&format!(
                "{name} hook {}: {}",
                if install { "kuruldu" } else { "kaldırıldı" },
                path.display()
            ));
            let off = install && !test_bubble();
            let m = match (target, install, changed) {
                (HookTarget::Claude, true, _) if off => tr(
                    "Claude Code hook'ları kuruldu. Açık Claude Code oturumları yeniden başlatılınca etkin olur.\n\nEtkinlik balonu kapalı ya da AI bloğu gizli (taskbar.toml [ai] bubble / enabled).",
                    "Claude Code hooks installed. Restart open Claude Code sessions to activate them.\n\nThe activity bubble is off or the AI block is hidden (taskbar.toml [ai] bubble / enabled).",
                ).into(),
                (HookTarget::Claude, true, _) => tr(
                    "Claude Code hook'ları kuruldu. Açık Claude Code oturumları yeniden başlatılınca etkin olur.\n\nAI bloğunun üstündeki deneme balonu olayların görüneceği yer.",
                    "Claude Code hooks installed. Restart open Claude Code sessions to activate them.\n\nThe test bubble above the AI block is where events will appear.",
                ).into(),
                (HookTarget::Antigravity, true, _) if off => tr(
                    "Antigravity hook'ları kuruldu. Yeni tur / araç çağrılarında etkin olur.\n\nEtkinlik balonu kapalı ya da AI bloğu gizli (taskbar.toml [ai] bubble / enabled).",
                    "Antigravity hooks installed. Active on new turns / tool calls.\n\nThe activity bubble is off or the AI block is hidden (taskbar.toml [ai] bubble / enabled).",
                ).into(),
                (HookTarget::Antigravity, true, _) => tr(
                    "Antigravity hook'ları kuruldu. Yeni tur / araç çağrılarında etkin olur.\n\nAI bloğunun üstündeki deneme balonu olayların görüneceği yer.",
                    "Antigravity hooks installed. Active on new turns / tool calls.\n\nThe test bubble above the AI block is where events will appear.",
                ).into(),
                (_, false, true) => format!(
                    "{name} {}",
                    tr("hook'ları kaldırıldı.", "hooks removed.")
                ),
                (_, false, false) => tr(
                    "Kurulu LowMonitor hook'u yok.",
                    "No LowMonitor hooks installed.",
                ).into(),
            };
            message(hwnd, &m, MB_ICONINFORMATION);
        }
        Err(e) => {
            log(&format!("{name} hook ayarı yazılamadı: {e}"));
            message(
                hwnd,
                &format!(
                    "{name} {}\n{}\n\n{e}",
                    tr("ayarı değiştirilmedi:", "settings were not changed:"),
                    path.display()
                ),
                MB_ICONERROR,
            );
        }
    }
}

/// Claude Code hook'larını kur / kaldır (ADR-0034 Parça 4).
pub fn hooks(hwnd: HWND, install: bool) {
    install_hooks(hwnd, HookTarget::Claude, install);
}

/// Antigravity hook'larını kur / kaldır (`~/.gemini/config/hooks.json`, ADR-0066).
pub fn ag_hooks(hwnd: HWND, install: bool) {
    install_hooks(hwnd, HookTarget::Antigravity, install);
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        s.chars().take(n - 1).chain(['…']).collect()
    } else {
        s.to_owned()
    }
}

/// Menüdeki durum satırı.
pub fn status(st: &State, now: i64, cfg_err: Option<&str>) -> String {
    if let Some(e) = cfg_err {
        return clip(&format!("{}: {e}", tr("Ayar hatası", "Config error")), 80);
    }
    if !st.error.is_empty() {
        return clip(&format!("{}: {}", tr("Hata", "Error"), st.error), 80);
    }
    let closed = if st.active {
        ""
    } else {
        tr(" · Claude kapalı", " · Claude closed")
    };
    if st.fetched_at == 0 {
        return if st.active {
            tr("Sorgulanıyor…", "Querying…").into()
        } else {
            tr("Claude kapalı · sorgu yok", "Claude closed · not querying").into()
        };
    }
    format!(
        "{} · {} {}{closed}",
        st.source,
        (now - st.fetched_at).max(0) / 60,
        tr("dk önce", "min ago")
    )
}

/// Antigravity durum satırı (`Ayarlar ▸ AI kullanımı ▸ Antigravity`).
fn ag_status_line(now: i64) -> String {
    let Ok(g) = GEMINI.lock() else {
        return String::new();
    };
    if !g.last_err.is_empty() && g.groups.is_empty() {
        return clip(&format!("{}: {}", tr("Hata", "Error"), g.last_err), 80);
    }
    if g.groups.is_empty() {
        return tr(
            "Antigravity / agy kapalı · sorgu yok",
            "Antigravity / agy closed · not querying",
        )
        .into();
    }
    let src = match g.groups[0].source {
        "agy" => "agy CLI",
        _ => tr("yerel RPC", "local RPC"),
    };
    let mins = (now - g.last_fetch).max(0) / 60;
    format!(
        "{src} · {} {} · {mins} {}",
        g.groups.len(),
        tr("havuz", "pools"),
        tr("dk önce", "min ago")
    )
}

/// Arayüz Ayarlar'ı için durum (ADR-0055): menüdeki satırların aynısı + işaretler.
pub fn ui_status(out: &mut Vec<(&'static str, String)>) {
    let st = AI.with_borrow(|a| a.as_ref().map(|(_, r)| r.state()).unwrap_or_default());
    let line = CFG_ERR.with_borrow(|e| status(&st, now(), e.as_deref()));
    let line = [vec![line], account_lines(&st)].concat().join(" | ");
    let acc = account();
    out.push((
        "ai_status",
        if acc.is_empty() {
            line
        } else {
            format!("org {}… · {line}", &acc[..8])
        },
    ));
    out.push(("ag_status", ag_status_line(now())));
    out.push(("ai_hint", hint(&st.error).unwrap_or_default().into()));
    out.push((
        "ai_view_side",
        u8::from(MODE.get() == AiMode::Side).to_string(),
    ));
    let provs = PROVIDERS.with_borrow(Vec::clone);
    let on: Vec<String> = Provider::ALL
        .iter()
        .map(|p| u8::from(provs.contains(p)).to_string())
        .collect();
    out.push(("ai_providers", on.join(",")));
    out.push(("ai_key", u8::from(session_file().exists()).to_string()));
    let hooks =
        std::fs::read_to_string(claude_settings()).is_ok_and(|t| lowmon_ai::hooks::installed(&t));
    out.push(("ai_hooks", u8::from(hooks).to_string()));
    let ag_hooks = std::fs::read_to_string(lowmon_ai::hooks::ag_config_path())
        .is_ok_and(|t| lowmon_ai::hooks::ag_installed(&t));
    out.push(("ag_hooks", u8::from(ag_hooks).to_string()));
}

/// Hesap başına durum satırı (ADR-0059): "work · S 12% · W 30%" ya da hata.
fn account_lines(st: &State) -> Vec<String> {
    st.accounts
        .iter()
        .map(|a| match (&a.snapshot, a.error.is_empty()) {
            (Some(s), true) => {
                let p = |w: Option<lowmon_ai::api::Window>| {
                    w.map_or("—".into(), |w| format!("{:.0}%", w.utilization))
                };
                format!("{} · S {} · W {}", a.label, p(s.five_hour), p(s.seven_day))
            }
            _ => format!("{} · {}", a.label, a.error.lines().next().unwrap_or("—")),
        })
        .collect()
}

/// "AI kullanımı ▸"; dönen menü üst menüyle birlikte yok edilir.
pub fn menu() -> HMENU {
    let st = AI.with_borrow(|a| a.as_ref().map(|(_, r)| r.state()).unwrap_or_default());
    let line = CFG_ERR.with_borrow(|e| status(&st, now(), e.as_deref()));
    // ADR-0052: hangi hesabın gösterildiği
    let acc = account();
    let line = if acc.is_empty() {
        line
    } else {
        format!("org {}… · {line}", &acc[..8])
    };
    // SAFETY: dizgeler çağrı boyunca yaşar; menü tutamacı çağırana devredilir.
    unsafe {
        let sub = CreatePopupMenu();
        AppendMenuW(sub, MF_STRING | MF_GRAYED, 0, crate::wide(&line).as_ptr());
        for l in account_lines(&st) {
            AppendMenuW(sub, MF_STRING | MF_GRAYED, 0, crate::wide(&l).as_ptr());
        }
        if let Some(h) = hint(&st.error) {
            AppendMenuW(sub, MF_STRING | MF_GRAYED, 0, crate::wide(h).as_ptr());
        }
        AppendMenuW(sub, MF_SEPARATOR, 0, ptr::null());
        for (id, t) in [
            (
                ID_REPORT,
                tr("Rapor (token dökümü)", "Report (token breakdown)"),
            ),
            (ID_NOW, tr("Şimdi yenile", "Refresh now")),
            (ID_CFG, tr("Ayar dosyasını aç", "Open config file")),
            (ID_RELOAD, tr("Ayarı yeniden yükle", "Reload config")),
        ] {
            AppendMenuW(sub, MF_STRING, id, crate::wide(t).as_ptr());
        }
        // ADR-0046: görünüm modu ve sağlayıcılar (taskbar.toml'a yazılır)
        AppendMenuW(sub, MF_SEPARATOR, 0, ptr::null());
        let side = MODE.get() == AiMode::Side;
        for (id, t, on) in [
            (
                ID_VIEW_SIDE,
                tr("Görünüm: yan yana", "View: side by side"),
                side,
            ),
            (
                ID_VIEW_ROT,
                tr("Görünüm: dönüşümlü", "View: rotating"),
                !side,
            ),
        ] {
            let f = MF_STRING | if on { MF_CHECKED } else { 0 };
            AppendMenuW(sub, f, id, crate::wide(t).as_ptr());
        }
        let provs = PROVIDERS.with_borrow(Vec::clone);
        for (i, p) in Provider::ALL.into_iter().enumerate() {
            let on = provs.contains(&p);
            // son açık sağlayıcı kapatılamaz
            let f = MF_STRING
                | if on { MF_CHECKED } else { 0 }
                | if on && provs.len() == 1 { MF_GRAYED } else { 0 };
            AppendMenuW(sub, f, ID_PROV + i, crate::wide(p.name()).as_ptr());
        }
        // sessionKey: OAuth olmazsa claude.ai çerezi (DPAPI, `session.bin`)
        AppendMenuW(sub, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(
            sub,
            MF_STRING,
            ID_KEY_SAVE,
            crate::wide(tr(
                "Panodan sessionKey kaydet",
                "Save sessionKey from clipboard",
            ))
            .as_ptr(),
        );
        let has = if session_file().exists() {
            0
        } else {
            MF_GRAYED
        };
        AppendMenuW(
            sub,
            MF_STRING | has,
            ID_KEY_DEL,
            crate::wide(tr("sessionKey'i sil", "Delete sessionKey")).as_ptr(),
        );
        // ADR-0034: etkinlik balonu için Claude Code hook'ları
        let on = std::fs::read_to_string(claude_settings())
            .is_ok_and(|t| lowmon_ai::hooks::installed(&t));
        AppendMenuW(sub, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(
            sub,
            MF_STRING,
            ID_HOOK_SET,
            crate::wide(if on {
                tr(
                    "Claude Code hook'larını yeniden kur",
                    "Reinstall Claude Code hooks",
                )
            } else {
                tr("Claude Code hook'larını kur", "Install Claude Code hooks")
            })
            .as_ptr(),
        );
        AppendMenuW(
            sub,
            MF_STRING | if on { 0 } else { MF_GRAYED },
            ID_HOOK_DEL,
            crate::wide(tr(
                "Claude Code hook'larını kaldır",
                "Remove Claude Code hooks",
            ))
            .as_ptr(),
        );
        let ag_on = std::fs::read_to_string(lowmon_ai::hooks::ag_config_path())
            .is_ok_and(|t| lowmon_ai::hooks::ag_installed(&t));
        AppendMenuW(
            sub,
            MF_STRING,
            ID_AG_HOOK_SET,
            crate::wide(if ag_on {
                tr(
                    "Antigravity hook'larını yeniden kur",
                    "Reinstall Antigravity hooks",
                )
            } else {
                tr("Antigravity hook'larını kur", "Install Antigravity hooks")
            })
            .as_ptr(),
        );
        AppendMenuW(
            sub,
            MF_STRING | if ag_on { 0 } else { MF_GRAYED },
            ID_AG_HOOK_DEL,
            crate::wide(tr(
                "Antigravity hook'larını kaldır",
                "Remove Antigravity hooks",
            ))
            .as_ptr(),
        );
        sub
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blink_is_smooth_and_time_based() {
        assert_eq!(blink(0xFFFFFF, 0), 0xFFFFFF);
        assert_eq!(blink(0xFFFFFF, 1000), 0xFFB74D);
        assert_eq!(blink(0xFFFFFF, 2000), 0xFFFFFF);
        assert_eq!(blink(0xFFFFFF, -1000), 0xFFB74D);
        let mid = blink(0xFFFFFF, 500); // yarı yolda
        assert!((0xB7..0xFF).contains(&((mid >> 8) & 0xFF)), "{mid:06X}");
        // kademeli: 2 s'lik turda en çok 5 renk, 8 değişim (30 tik değil)
        let tones: Vec<u32> = (0..2000)
            .step_by(BLINK_STEP_MS as usize)
            .map(|t| blink(0xFFFFFF, t))
            .collect();
        let changes = tones.windows(2).filter(|w| w[0] != w[1]).count();
        let mut distinct = tones.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert!(
            distinct.len() == 5 && changes <= 8,
            "{distinct:06X?} {changes}"
        );
    }

    #[test]
    fn colors() {
        assert_eq!(color(Level::Normal, false), 0xFFFFFF);
        assert_eq!(color(Level::Normal, true), 0x1A1A1A);
        assert_eq!(color(Level::Critical, true), 0xE5484D);
        assert_eq!(color(Level::Dim, false), 0x9A9A9A);
    }

    #[test]
    fn empty_is_dim() {
        let s = lowmon_ai::api::Snapshot::default();
        let cfg = Config::default();
        assert_eq!(
            usage::levels(&s, 0, &cfg.colors, true),
            (Level::Dim, Level::Dim)
        );
        assert_eq!(text::lines(&s, 0, text::Lang::En), ["S —", "W —"]);
    }

    #[test]
    fn short_line() {
        use lowmon_ai::api::{Snapshot, Window};
        let w = |u| {
            Some(Window {
                utilization: u,
                resets_at: None,
            })
        };
        let s = Snapshot {
            five_hour: w(33.4),
            seven_day: w(68.0),
            ..Default::default()
        };
        assert_eq!(short_of(&s, text::Lang::Tr).as_deref(), Some("%33/%68"));
        let s = Snapshot {
            five_hour: None,
            ..s
        };
        assert_eq!(short_of(&s, text::Lang::En).as_deref(), Some("–/68%"));
        assert_eq!(short_of(&Snapshot::default(), text::Lang::Tr), None);
    }

    #[test]
    fn account_blocks_and_badge() {
        let cfg = Config::default();
        let acc = |l: &str| lowmon_ai::Account {
            label: l.into(),
            ..Default::default()
        };
        let st = State {
            accounts: vec![acc("claude"), acc("work")],
            ..Default::default()
        };
        LABELS.set(vec!["claude".into(), "work".into()]);
        let mut cfg = cfg;
        cfg.account_names.insert("work".into(), "İş".into());
        let g = account_grid(&st, 1, &cfg, 0, false, None);
        assert_eq!(g.icon.and_then(|i| i.badge), Some('i'));
        assert_eq!(
            slots_of(&[Provider::Claude, Provider::Codex]),
            vec![
                (Provider::Claude, 0),
                (Provider::Claude, 1),
                (Provider::Codex, 0)
            ]
        );
        assert_eq!(account_lines(&st)[1], "work · —");
        LABELS.set(Vec::new());
    }

    #[test]
    fn session_in_other_desktop_profile() {
        let root = std::env::temp_dir().join(format!("lowmon-test-prof-{}", std::process::id()));
        let d = root.join("Claude-personal/claude-code-sessions/u/org");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("local_a.json"), "{}").unwrap();
        std::fs::create_dir_all(root.join("Claude/claude-code-sessions/u/org")).unwrap();
        std::fs::write(
            root.join("Claude/claude-code-sessions/u/org/local_b.json"),
            "{}",
        )
        .unwrap();
        assert_eq!(
            other_profile(&root, "local_a"),
            Some(root.join("Claude-personal"))
        );
        assert_eq!(other_profile(&root, "local_b"), None); // varsayılan profil
        assert_eq!(other_profile(&root, "local_c"), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn session_in_msix_package_profile() {
        let root = std::env::temp_dir().join(format!("lowmon-test-msix-{}", std::process::id()));
        let appdata = root.join("AppData/Roaming");
        let msix = root.join("LocalAppData/Packages/Claude_x/LocalCache/Roaming");
        let d = msix.join("Claude-personal/claude-code-sessions/a/b");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("local_msix.json"), "{}").unwrap();
        assert_eq!(
            other_profile(&msix, "local_msix"),
            Some(msix.join("Claude-personal"))
        );
        // `--user-data-dir` yalnız klasör adını kullanır: %APPDATA%\Claude-personal
        let found = other_profile(&msix, "local_msix").unwrap();
        assert_eq!(
            appdata.join(found.file_name().unwrap()),
            appdata.join("Claude-personal")
        );
        assert_eq!(other_profile(&msix, "local_yok"), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn every_account_block_blinks_together() {
        use lowmon_ai::activity::{Event, Hook};
        let ev = |session: &str, org: &str| Event {
            source: lowmon_ai::activity::Source::Claude,
            session: session.into(),
            hook: Hook::UserPromptSubmit,
            tool: String::new(),
            project: String::new(),
            detail: String::new(),
            window: 0,
            host: String::new(),
            org: org.into(),
            plan: None,
            step: None,
            arg_keys: String::new(),
            tool_use_id: String::new(),
        };
        LABELS.set(vec!["personal".into(), "work".into()]);
        ORG_LABELS.set([("o-work".to_string(), "work".to_string())].into());
        ACTIVITY.with_borrow_mut(|a| {
            a.apply(&ev("p", ""), 10);
            a.apply(&ev("w", "o-work"), 11);
        });
        // İkisi de çalışıyor: ikisi de yanar (kademe zamana bağlı, `blink`)
        assert!(account_rgb(0, false).is_some());
        assert!(account_rgb(1, false).is_some());
        ACTIVITY.set(Default::default());
        assert_eq!(account_rgb(1, false), None);
        LABELS.set(Vec::new());
        ORG_LABELS.set(Default::default());
    }

    #[test]
    fn usage_for_deck() {
        use lowmon_ai::api::Snapshot;
        let cfg = Config::default();
        let now = 1_000_000;
        let mut st = State {
            snapshot: Some(Snapshot {
                five_hour: Some(Window {
                    utilization: 33.44,
                    resets_at: Some(now + 4 * 3600),
                }),
                seven_day: Some(Window {
                    utilization: 95.0,
                    resets_at: None,
                }),
                ..Default::default()
            }),
            fetched_at: now - 10,
            source: "OAuth",
            active: true,
            ..Default::default()
        };
        let u = usage_of(&st, &cfg, now).unwrap();
        let s = u.session.unwrap();
        assert_eq!(
            (s.pct, s.resets_at, s.level),
            (334, now as u64 + 4 * 3600, 1)
        ); // beklenen %20 → tempo önde
        let w = u.week.unwrap();
        assert_eq!((w.pct, w.resets_at, w.level), (950, 0, 2));
        assert!(!u.stale && u.error.is_empty() && u.source == "OAuth");
        st.active = false;
        assert!(usage_of(&st, &cfg, now).unwrap().stale);
        st.snapshot = None;
        assert_eq!(usage_of(&st, &cfg, now), None);
    }

    #[test]
    fn status_line() {
        let mut st = State::default();
        assert_eq!(status(&st, 100, None), "Claude kapalı · sorgu yok");
        st.active = true;
        assert_eq!(status(&st, 100, None), "Sorgulanıyor…");
        st.fetched_at = 1000;
        st.source = "OAuth";
        assert_eq!(status(&st, 1130, None), "OAuth · 2 dk önce");
        st.active = false;
        assert_eq!(status(&st, 1000, None), "OAuth · 0 dk önce · Claude kapalı");
        st.error = "x".repeat(100);
        assert_eq!(status(&st, 1000, None).chars().count(), 80);
        assert!(status(&st, 0, Some("ai.toml: bozuk")).starts_with("Ayar hatası"));
    }

    #[test]
    fn login_hint() {
        assert!(hint("OAuth: token süresi dolmuş").is_some());
        assert!(hint("OAuth yenileme: HTTP 400 | Web: sessionKey kayıtlı değil").is_some());
        assert!(hint("OAuth: HTTP 503").is_none());
        assert!(hint("").is_none());
    }

    #[test]
    fn filters_antigravity_pools() {
        use lowmon_ai::antigravity::QuotaGroup;
        let mk = |name: &str| QuotaGroup {
            name: name.into(),
            ..Default::default()
        };
        let all = || vec![mk("Gemini"), mk("Claude and GPT")];
        assert_eq!(filter_gemini_groups(all(), true, true).len(), 2);
        let g = filter_gemini_groups(all(), true, false);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].name, "Gemini");
        let c = filter_gemini_groups(all(), false, true);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].name, "Claude and GPT");
        assert_eq!(filter_gemini_groups(all(), false, false).len(), 2);
    }

    #[test]
    fn wave_phase_steps() {
        assert_eq!(wave_phase(0), 0);
        assert_eq!(wave_phase(250), 1);
        assert_eq!(wave_phase(1000), 4);
        assert_eq!(wave_phase(1750), 7);
        assert_eq!(wave_phase(2000), 0);
        assert_eq!(wave_phase(-250), 7);
    }
}
