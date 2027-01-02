//! AI kullanımı (ADR-0032 Faz 2): `lowmon-ai` işçisi + `lowmon-taskbar` göstergesi, UI thread'inde.
//! Gösterge iki blokludur (ADR-0033): sistem ızgarası (`sys`, blok 0) ve AI (blok 1). Aynı taskbar'da
//! sistem sağda, AI solunda; varsayılan ayarda sistem ızgarası ikinci monitör takılıysa oradadır.
//! İşçi durum değişince `WM_AI` gönderir; kalan süre metni için 30 s'lik zamanlayıcı yeniden çizer.
use lowmon_ai::{Config, Running, State, api::Window, text, text::tr, usage, usage::Level};
use lowmon_deck::{AI_TEXT_MAX, AiUsage, AiWindow};
use lowmon_taskbar::{AiMode, Bar, Bubble, Grid, Line, Provider};
use std::{cell::RefCell, ptr};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        KillTimer, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MessageBoxW, PostMessageW,
        SetTimer, WM_APP,
    },
};

mod bubble;
mod focus;
mod gemini;
mod grid;
mod hooks;
mod key;
mod menu;
mod panel;
pub use {bubble::*, focus::*, hooks::*, key::*, menu::*, panel::*};
use {gemini::*, grid::*};

pub const WM_AI: u32 = WM_APP + 3;
pub const WM_BAR: u32 = WM_APP + 4;
/// Kuyruktaki hook olaylarını işle (`on_hook` → `drain_hooks`, ADR-0053)
pub const WM_HOOK: u32 = WM_APP + 10;
pub const TIMER: usize = 0xA1;
/// `rotate` modunda sağlayıcıyı değiştirir (ADR-0046)
pub const TIMER_ROT: usize = 0xA5;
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
pub const ID_CODEX_HOOK_SET: usize = lowmon_core::tray::cmd::CODEX_HOOK_SET;
pub const ID_CODEX_HOOK_DEL: usize = lowmon_core::tray::cmd::CODEX_HOOK_DEL;
pub const ID_VIEW_SIDE: usize = lowmon_core::tray::cmd::VIEW_SIDE;
pub const ID_VIEW_ROT: usize = lowmon_core::tray::cmd::VIEW_ROT;
pub const ID_VIEW_LONG: usize = lowmon_core::tray::cmd::VIEW_LONG;
pub const ID_OC_HOOK_SET: usize = lowmon_core::tray::cmd::OC_HOOK_SET;
pub const ID_OC_HOOK_DEL: usize = lowmon_core::tray::cmd::OC_HOOK_DEL;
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

/// Son çizilen animasyon: Claude rengi, Antigravity fazı, Codex ve OpenCode rengi
type BlinkKey = (Option<u32>, Option<u8>, Option<u32>, Option<u32>);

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
    static AGENT_COUNT_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TOOL_MINUTES: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
    /// Ayrıntılı balon animasyonu: (adım değişim anı ms, son çizilen kare, sürüyor mu)
    static ANIM: std::cell::Cell<(i64, u32, bool)> = const { std::cell::Cell::new((0, 0, false)) };
    /// Son gösterilen plan adımları ve animasyonlarının başlangıcı (ms); sondaki şu an balonda
    static STEPS_SEEN: RefCell<Vec<(bubble::Step, i64)>> = const { RefCell::new(Vec::new()) };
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
    /// Son tam `render`: (an ms, açık tema); arada kareler yalnız simgeyi boyar (`recolor`)
    static RENDERED: std::cell::Cell<(i64, bool)> = const { std::cell::Cell::new((0, false)) };
    /// Son çizilen yanıp sönme kademesi / dalga fazı: değişmeyen tikte çizim atlanır
    static BLINK_LAST: std::cell::Cell<Option<BlinkKey>> = const { std::cell::Cell::new(None) };
    /// Taskbar satırları uzun biçimde mi (`[ai] long_lines`, ADR-0080)
    static LONG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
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
    AGENT_COUNT_ONLY.set(tb.ai.bubble_agents == lowmon_taskbar::BubbleAgents::Count);
    LONG.set(tb.ai.long_lines);
    AG_POOLS.set((tb.ai.antigravity_gemini, tb.ai.antigravity_claude_gpt));
    OWNER.set(hwnd as usize);
    sync_hooks(&tb.ai.providers);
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
    sync_screen();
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
    let s = st.measured(now)?;
    // Ham seviye; "eski" ayrı alan (istemci soluk gösterir)
    let (l1, l2) = usage::levels(&s, now, &cfg.colors, false);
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
        } else if ev.source == lowmon_ai::activity::Source::Antigravity {
            if matches!(
                ev.hook,
                lowmon_ai::activity::Hook::Stop
                    | lowmon_ai::activity::Hook::StopFailure
                    | lowmon_ai::activity::Hook::SessionEnd // alt ajan bitişi (ADR-0078)
            ) {
                lowmon_ai::antigravity::turn_ended(); // ADR-0077
            } else if !ev.tool.is_empty() && AG_TOOLS.with_borrow_mut(|t| t.insert(ev.tool.clone()))
            {
                // ADR-0067 Faz 2 için: yalnız araç adı ve argüman adları (değer yok)
                log(&format!("antigravity araç: {} [{}]", ev.tool, ev.arg_keys));
            }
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
        // Simge sayaçları ve OpenCode simgesi, balondaki öncelikli oturum değişmese de güncellenmeli
        let tally = |a: &lowmon_ai::activity::Activity| {
            use lowmon_ai::activity::Source;
            [
                Source::Claude,
                Source::Antigravity,
                Source::Codex,
                Source::OpenCode,
            ]
            .map(|s| {
                a.kinds_for(s)
                    .map(|(k, o)| (k, o.to_owned()))
                    .collect::<Vec<_>>()
            })
        };
        let (before, waited, had) = (keys(a), a.any_waiting(), tally(a));
        f(a);
        let wait = (a.any_waiting() != waited).then_some(!waited);
        (keys(a) != before || tally(a) != had, wait)
    });
    if let Some(raise) = wait {
        input_alarm(raise); // kilit dışında: deck geri çağrısı ACTIVITY'ye dokunabilir
    }
    let done = ACTIVITY.with_borrow(|a| {
        a.kinds_for(lowmon_ai::activity::Source::OpenCode)
            .any(|(k, _)| k == lowmon_ai::activity::Kind::Done)
    });
    if done && changed {
        let ms = (lowmon_ai::activity::OC_DONE_SEC + 1) as u32 * 1000;
        // SAFETY: kendi penceremiz.
        unsafe { SetTimer(OWNER.get() as HWND, TIMER_LINGER, ms, None) };
    }
    if changed {
        show_activity();
        render(); // simge rengi (render içindeki prune bir şey düşürmezse buraya dönmez)
    }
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
    show_activity(); // yeni göstergenin balonları boş: süren "çalışıyor / bekliyor" kaybolmasın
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
    if VERBOSE.get()
        && BUBBLE.get()
        && ACTIVITY.with_borrow(|a| a.split(true).shown_tool_minutes(now)) != TOOL_MINUTES.get()
    {
        show_activity();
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
            let bare = |(p, i): (Provider, usize)| match p {
                Provider::Claude if LABELS.with_borrow(|l| !l.is_empty()) => {
                    account_grid(&st, i, cfg, now, light, account_rgb(i, light))
                }
                Provider::Claude => provider_grid(p, &st, cfg, now, light, activity_rgb(light)),
                Provider::Codex => {
                    provider_grid(p, &codex_state(now), cfg, now, light, codex_activity(light))
                }
                Provider::Gemini => gemini_grid(i, cfg, now, light),
                Provider::OpenCode => opencode_grid(light),
            };
            let grid = |s: (Provider, usize)| bare(s).with_counts(icon_counts(s.0, s.1, light));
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

/// `TIMER_LINGER`: süresi dolan "bitti" düşer (`render` içindeki prune).
pub fn linger_tick(hwnd: HWND) {
    // SAFETY: kendi zamanlayıcımız.
    unsafe { KillTimer(hwnd, TIMER_LINGER) };
    render();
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
    let r = match std::fs::read_to_string(&path) {
        // Okunamayan dosya boş sayılmaz: bütün ayarların üzerine tek satır yazılırdı
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        old => {
            let new = lowmon_taskbar::set_ai_key(&old.unwrap_or_default(), key, value);
            // Satır tabanlı düzenleme elle çok satıra bölünmüş diziyi bozar: geçersiz dosya yazılmaz
            lowmon_taskbar::Config::parse(&new)
                .map_err(|e| std::io::Error::other(e.to_string()))
                .and_then(|_| path.parent().map_or(Ok(()), std::fs::create_dir_all))
                .and_then(|_| lowmon_ai::win::write_atomic(&path, new.as_bytes()))
        }
    };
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

/// Menü: kısa ↔ uzun satırlar.
pub fn toggle_long(hwnd: HWND) {
    set_cfg(
        hwnd,
        "long_lines",
        if LONG.get() { "false" } else { "true" },
    );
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
        provider_added(p);
    }
    let v: Vec<String> = list.iter().map(|p| format!("\"{}\"", p.key())).collect();
    set_cfg(hwnd, "providers", &format!("[{}]", v.join(", ")));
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

/// Aktif hesabın org'u (ADR-0052); boş = OAuth hesabı.
fn account() -> String {
    AI.with_borrow(|a| a.as_ref().map(|(_, r)| r.account()).unwrap_or_default())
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

#[cfg(test)]
mod tests;
