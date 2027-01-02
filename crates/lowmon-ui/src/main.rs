//! LowMonitor PC arayüzü (ADR-0031, eski LowDeck masaüstü): Canlı, Olaylar, Geçmiş, Süreçler, AI.
//! Veri yalnız tray'deki deck'ten loopback (127.0.0.1); port + token `%APPDATA%\LowMonitor\deck.toml`'dan.
//! Medya/ses kontrolü yok (ADR-0031 §6): yalnız izler.
//! Kullanım: `lowmon-ui [port token]` (argümanlar deck.toml'u ezer; mock-server için `47810 dev`).
//! `lowmon-ui --ai`: AI sekmesiyle açılır; çalışan kopya varsa onu AI sekmesine geçirir (taskbar göstergesi sol tık).
//! `lowmon-ui --kill <pid> <ctime>`: yükseltilmiş kopya (UAC), pencere açmaz, sonuç = çıkış kodu.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

slint::include_modules!();

mod aitab;
mod chart;
mod events;
mod history;
mod histview;
mod netuse;
mod procs;
mod settings;
mod uistate;
#[cfg(windows)]
mod win;

use history::{History, Sample, nice_scale};
use lowdeck_client::{Client, Config, Event};
use lowdeck_proto::{
    AiUsage, C2S, EventItem, HistPoint, Metrics, S2C, Sensors, TOPIC_AI, TOPIC_EVENTS,
    TOPIC_METRICS, TOPIC_SENSORS,
};
use lowmon_ai::text::tr;
use lowmon_core::time::now_ms;
use slint::{Model, ModelRc, VecModel};
use std::rc::Rc;

mod charts_ui;
mod events_ui;
mod hist_ui;
mod live_ui;
mod procs_ui;
mod settings_ui;
use {charts_ui::*, events_ui::*, hist_ui::*, live_ui::*, procs_ui::*, settings_ui::*};

const HISTORY_MS: u64 = 24 * 3_600_000;

fn main() -> Result<(), slint::PlatformError> {
    // Tek örnek kontrolünden önce: yükseltilmiş kopya mutex'i görüp çıkmasın.
    if let Some(code) = kill_mode() {
        std::process::exit(code);
    }
    let page = page_arg(std::env::args());
    // Yükseltilmiş servis ayarı kopyası tek örnek kuralının dışında (ADR-0030 eki).
    let admin = std::env::args().any(|a| a == "--service-settings");
    #[cfg(windows)]
    if !admin && !win::single_instance(page) {
        return Ok(());
    }

    // Dil: tray ile aynı ayar (`ai.toml` `language`); dosya bozuksa Türkçe.
    let lang = lowmon_ai::Config::load(&lowmon_ai::config_path())
        .map(|c| c.language)
        .unwrap_or_default();
    lowmon_ai::text::set_lang(lang);
    let ui = MainWindow::new()?;
    ui.global::<Lang>()
        .set_english(lang == lowmon_ai::text::Lang::En);
    let offset = local_offset_s();
    ui.global::<Hover>()
        .on_text(move |kind, frac, _rev| hover_text(kind, frac, offset).into());
    #[cfg(windows)]
    {
        // RAM ölçeği baştan belli: kayıt sorgusu ilk örneği beklemesin
        let ram_mb = (lowmon_deck::ram_total_kb() / 1024) as u32;
        HQ.with_borrow_mut(|h| h.ram_total_mb = ram_mb);
        LAST_M.set((0, ram_mb));
    }
    charts_init(&ui);
    events_init(&ui, offset);
    hist_init(&ui, offset);
    procs_init(&ui, offset);
    settings_init(&ui, offset);
    #[cfg(windows)]
    {
        let w = ui.as_weak();
        ui.on_start_app(move || {
            win::start_tray();
            if let Some(ui) = w.upgrade() {
                // Açılmazsa ≤ 2 s sonraki denetim uyarıyı ve "Başlat"ı geri getirir
                ui.set_can_start(false);
                ui.set_status(tr("Başlatılıyor…", "Starting…").into());
            }
        });
    }
    live_cards(&ui, offset); // kart başlıkları baştan yerinde
    if admin {
        ui.set_admin(true);
        ui.set_settings_cat(4);
        ui.set_tab(4);
        svc_init(&ui);
    }
    window_events(&ui, offset);
    aitab::init(&ui, offset);
    #[cfg(windows)]
    if !admin {
        // Olaylar tek bekleyeni uyandırır: yönetici penceresi normal pencerenin isteğini kapmasın
        let w = ui.as_weak();
        win::on_show_page(move |tab| {
            let _ = w.upgrade_in_event_loop(move |ui| ui.set_tab(tab));
        });
    }
    if !admin {
        aitab::limits(&ui, false); // saklı kotalar baştan: kartlar sonradan gelip sayfayı itmesin
        uistate::restore(&ui);
        let w = ui.as_weak();
        ui.window().on_close_requested(move || {
            if let Some(ui) = w.upgrade() {
                ui.invoke_settings_save();
                uistate::save(&ui);
            }
            slint::CloseRequestResponse::HideWindow
        });
    }
    if let Some(tab) = page {
        ui.set_tab(tab);
    }

    match target() {
        Some((port, token)) => start_client(&ui, port, token, offset),
        // deck.toml'u tray ilk açılışta yazar; arayüz oluşturmaz (token tray'inkiyle aynı olmalı), bekler.
        None => link_down(&ui, "", offset),
    }
    ui.run()
}

/// İstemciyi başlatır; `Rc<Client>` kancaların (küçültme, Yenile, bağlanınca geçmiş) closure'larında yaşar.
fn start_client(ui: &MainWindow, port: u16, token: String, offset: i64) {
    let weak = ui.as_weak();
    // Port değişince eski istemcinin gecikmiş olayları (en geç "koptu") yeni bağlantıyı bozmasın
    let mine = CLIENT_GEN.get() + 1;
    CLIENT_GEN.set(mine);
    LINK.with_borrow_mut(|l| l.target = Some((port, token.clone())));
    replies_lost(); // eski istemcinin bekleyen sorgusu yeni yanıtların sırasını kaydırmasın
    live_wait(ui, offset);
    let client = Rc::new(Client::start(
        Config {
            host: "127.0.0.1".into(),
            port,
            token,
            name: tr("LowMonitor arayüzü", "LowMonitor interface").into(),
        },
        move |ev| {
            let _ = weak.upgrade_in_event_loop(move |ui| {
                if CLIENT_GEN.get() == mine {
                    apply(&ui, ev, offset);
                }
            });
        },
    ));
    client.subscribe(topics(MINIMIZED.with(|m| m.get())));
    CLIENT.with(|c| *c.borrow_mut() = Some(client.clone()));

    // Günlük temizlenmez (Geçmiş bantları da ondan); tekrar gelen olaylar `Log::add`'de elenir
    let query = move || {
        let now = now_ms();
        client.send(&C2S::QueryEvents {
            from_ms: now.saturating_sub(HISTORY_MS),
            to_ms: u64::MAX,
        });
    };
    // Her bağlanışta geçmiş yeniden istenir: `apply` Connected'ı görünce bu kancayı çağırır.
    QUERY.with(|q| *q.borrow_mut() = Some(Box::new(query)));
}

/// Küçültülünce metrik + AI + sensör düşer (tray sensör iş parçacığı da abone kalmazsa durur) (deck abone kalmazsa pipe'ı kapatır); olaylar sürer: alarm bandı + liste güncel.
fn topics(minimized: bool) -> lowdeck_proto::Topics {
    if minimized {
        TOPIC_EVENTS
    } else {
        TOPIC_METRICS | TOPIC_EVENTS | TOPIC_AI | TOPIC_SENSORS
    }
}

/// Pencere olayları tek kancada (winit kancası tek): küçültme → abonelik + süreç taraması durur.
fn window_events(ui: &MainWindow, offset: i64) {
    use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};
    let weak = ui.as_weak();
    let mods = std::cell::Cell::new(slint::winit_030::winit::keyboard::ModifiersState::empty());
    #[cfg(windows)]
    let iconed = std::cell::Cell::new(None);
    ui.window().on_winit_window_event(move |_window, ev| {
        // Pencere simgesi: winit sınıfında simge yok, Windows genel exe simgesini gösterir. Gizlenip
        // yeniden açılan pencere yeni olabilir, o yüzden kimlik başına bir kez.
        #[cfg(windows)]
        _window.with_winit_window(|w| {
            if iconed.replace(Some(w.id())) != Some(w.id()) {
                win::set_window_icon(w);
            }
        });
        if let WindowEvent::ModifiersChanged(m) = ev {
            mods.set(m.state());
        }
        if let WindowEvent::KeyboardInput { event, .. } = ev
            && event.state.is_pressed()
            && let Some(ui) = weak.upgrade()
            && shortcut(&ui, &event.logical_key, mods.get())
        {
            return EventResult::PreventDefault;
        }
        // Açılışta ve sonradan öne gelince (monitör çıkarılmış olabilir) pencere ekrana sığsın
        #[cfg(windows)]
        if let WindowEvent::Focused(true) = ev {
            _window.with_winit_window(win::fit_to_monitor);
        }
        // Kutu / UAC / Notepad'den dönüş: tray durumu değişmiş olabilir
        if let WindowEvent::Focused(true) = ev
            && let Some(ui) = weak.upgrade()
            && ui.get_tab() == 4
        {
            tray_refresh(&ui, 0, false);
        }
        // Windows'ta küçültme = 0×0 Resized; yalnız durum değişince işlem
        if let WindowEvent::Resized(s) = ev {
            let minimized = s.width == 0 && s.height == 0;
            if MINIMIZED.with(|m| m.replace(minimized)) != minimized {
                CLIENT.with(|c| c.borrow().as_ref().map(|c| c.subscribe(topics(minimized))));
                if let Some(ui) = weak.upgrade() {
                    if minimized {
                        live_stale(&ui, offset); // ölçüm aboneliği bırakıldı
                    } else {
                        live_refill(&ui, offset);
                    }
                    procs_sync(&ui);
                }
            }
        }
        EventResult::Propagate
    });
}

/// Klavye: Ctrl+1…6 sekme, Ctrl+F arama (Olaylar / Süreçler; başka sekmede Süreçler'i açar), Esc geri.
/// `true` = tuş tüketildi.
fn shortcut(
    ui: &MainWindow,
    key: &slint::winit_030::winit::keyboard::Key,
    m: slint::winit_030::winit::keyboard::ModifiersState,
) -> bool {
    use slint::winit_030::winit::keyboard::{Key, NamedKey};
    let tab = ui.get_tab();
    match key {
        // Alt hariç: AltGr = Ctrl+Alt, Türkçe klavyede simge yazar
        Key::Character(c) if m.control_key() && !m.alt_key() && !m.shift_key() => {
            match c.as_str() {
                "1" | "2" | "3" | "4" | "5" | "6" => ui.set_tab(c.as_bytes()[0] as i32 - 49),
                "f" | "F" => {
                    let k = ui.global::<Keys>();
                    if tab == 5 || tab == 2 {
                        k.set_find(k.get_find() + 1);
                    } else {
                        k.set_find_on_open(true);
                        ui.set_tab(2);
                    }
                }
                _ => return false,
            }
            true
        }
        Key::Named(NamedKey::Escape) => match tab {
            5 if !ui.global::<Events>().get_query().is_empty() => {
                let g = ui.global::<Events>();
                g.set_query("".into());
                g.invoke_filter_changed();
                true
            }
            1 if ui.global::<Hist>().get_focus() >= 0 => {
                ui.global::<Hist>().set_focus(-1);
                true
            }
            3 if ui.global::<Procs>().get_confirm() => {
                ui.global::<Procs>().invoke_cancel();
                true
            }
            3 if ui.global::<Procs>().get_has_detail() => {
                ui.global::<Procs>().invoke_close();
                true
            }
            _ => false,
        },
        _ => false,
    }
}

/// Modeli yerinde günceller: yalnız değişen satır yazılır, fazlası silinir / eksik eklenir (liste yeniden kurulmaz).
fn sync_model<T: Clone + PartialEq + 'static>(m: &ModelRc<T>, v: Vec<T>) {
    let Some(vm) = m.as_any().downcast_ref::<VecModel<T>>() else {
        return;
    };
    for (i, x) in v.iter().enumerate() {
        match vm.row_data(i) {
            Some(old) if old == *x => {}
            Some(_) => vm.set_row_data(i, x.clone()),
            None => vm.push(x.clone()),
        }
    }
    while vm.row_count() > v.len() {
        vm.remove(vm.row_count() - 1);
    }
}

thread_local! {
    /// Geçerli istemcinin sırası (`start_client`)
    static CLIENT_GEN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static CLIENT: std::cell::RefCell<Option<Rc<Client>>> = const { std::cell::RefCell::new(None) };
    static LINK: std::cell::RefCell<Link> = std::cell::RefCell::new(Link::default());
    static LINK_TIMER: slint::Timer = slint::Timer::default();
    /// Son AI durumu: geri sayım her metrik örneğinde yenilenir (ek timer yok).
    static LAST_AI: std::cell::RefCell<Option<AiUsage>> = const { std::cell::RefCell::new(None) };
    /// Son tray sensör okuması (`TOPIC_SENSORS`, ~2 s); 1 Hz grafik örneğine eklenir.
    static LAST_SENS: std::cell::Cell<Option<Sensors>> = const { std::cell::Cell::new(None) };
    static FILL_TIMER: slint::Timer = slint::Timer::default();
    /// Son metrik: (çekirdek sayısı, toplam RAM MB).
    static LAST_M: std::cell::Cell<(usize, u32)> = const { std::cell::Cell::new((0, 0)) };
    static MINIMIZED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PROCS: std::cell::RefCell<ProcUi> = std::cell::RefCell::new(ProcUi::default());
    static HQ: std::cell::RefCell<HistRx> = std::cell::RefCell::new(HistRx::default());
    /// Grafik yuvaları (Canlı 0–5) + tema renkleri (ADR-0054).
    /// Olay günlüğü (son 24 sa + canlı), Olaylar sekmesi bundan kurulur.
    static EVLOG: std::cell::RefCell<events::Log> = std::cell::RefCell::new(events::Log::default());
    static CHARTS: std::cell::RefCell<(Vec<chart::Slot>, chart::Style)> = std::cell::RefCell::new((
        (0..SLOTS).map(|_| chart::Slot::default()).collect(),
        chart::Style::default(),
    ));
    static QUERY: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
    /// Canlı grafik geçmişi + path buffer'ı (yalnız event loop thread'i).
    /// Ayarlar formunun dosyadan son yüklenen hâli (fark bununla alınır).
    static ST_BASE: std::cell::RefCell<SettingsForm> = std::cell::RefCell::new(SettingsForm::default());
    static SVC_BASE: std::cell::RefCell<Option<SvcForm>> = const { std::cell::RefCell::new(None) };
    static HIST: std::cell::RefCell<(History, String)> = std::cell::RefCell::new((History::default(), String::new()));
}

/// `--live` / `--ai` / `--processes` / `--settings` → açılacak sekme.
fn page_arg(mut args: impl Iterator<Item = String>) -> Option<i32> {
    args.find_map(|a| match a.as_str() {
        "--live" => Some(0),
        "--ai" => Some(3),
        "--processes" => Some(2),
        "--settings" => Some(4),
        _ => None,
    })
}

/// (port, token): argümanlar, yoksa `deck.toml` (`bind` LAN adresi; arayüz loopback'e bağlanır).
fn target() -> Option<(u16, String)> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<String> = a.into_iter().filter(|x| !x.starts_with("--")).collect();
    if let [port, token] = a.as_slice() {
        return Some((port.parse().ok()?, token.clone()));
    }
    let c = lowmon_deck::load(&lowmon_deck::config_path()).ok()?;
    Some((c.port, c.token))
}

/// Bağlantı değişti: bekleyen sorguların yanıtı gelmeyecek.
fn replies_lost() {
    HQ.with_borrow_mut(|h| {
        h.pending.clear();
        h.fill.clear();
        h.rx.2.clear();
    });
}

/// Kopuk bağlantının denetimi (`link_down`).
#[derive(Default)]
struct Link {
    /// Son kopma nedeni (istemciden).
    reason: String,
    /// Son denetimde arka plan uygulaması açık mıydı.
    up: bool,
    /// Geçerli istemcinin (port, anahtar)'ı.
    target: Option<(u16, String)>,
}

impl Link {
    /// İstemci hemen yeniden kurulsun mu: arka plan uygulaması yeni açıldı ya da port / anahtar değişti.
    fn step(&mut self, up: bool, now: &Option<(u16, String)>) -> bool {
        let was = std::mem::replace(&mut self.up, up);
        (up && !was) || *now != self.target
    }
}

/// Başlıktaki uyarı ve "Başlat" gösterilsin mi. `up` = arka plan uygulaması (tray) açık.
fn link_note(reason: &str, up: bool) -> (&'static str, bool) {
    if !up {
        let s = tr(
            "LowMonitor arka planda çalışmıyor",
            "LowMonitor is not running in the background",
        );
        (s, true)
    } else if reason.contains("BadVersion") || reason.contains("protokol") {
        let s = tr(
            "Sürümler farklı: bu pencereyi kapatıp yeniden açın",
            "Versions differ: close and reopen this window",
        );
        (s, false)
    } else {
        let s = tr("Bağlantı yok, yeniden deneniyor", "Not connected, retrying");
        (s, false)
    }
}

/// Bağlantı yok: uyarı + 2 s'de bir denetim. İstemcinin kendi beklemesi 30 s'ye çıkar ve reddedilen anahtarı
/// yeniden denemez; uygulama açılınca ya da port / anahtar değişince istemci hemen yeniden kurulur (ADR-0103).
fn link_down(ui: &MainWindow, reason: &str, offset: i64) {
    LINK.with_borrow_mut(|l| l.reason = reason.into());
    link_check(ui, offset);
    let w = ui.as_weak();
    LINK_TIMER.with(|t| {
        t.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(2),
            move || {
                w.upgrade().inspect(|ui| link_check(ui, offset));
            },
        )
    });
}

fn link_check(ui: &MainWindow, offset: i64) {
    let (up, now) = (tray_running(), target());
    let (note, start, again) = LINK.with_borrow_mut(|l| {
        let (note, start) = link_note(&l.reason, up);
        (note, start, l.step(up, &now))
    });
    ui.set_status(note.into());
    // Yükseltilmiş pencere uygulamayı yönetici haklarıyla başlatmasın
    ui.set_can_start(start && !ui.get_admin());
    if again && let Some((port, token)) = now {
        start_client(ui, port, token, offset);
    }
}

fn tray_running() -> bool {
    #[cfg(windows)]
    return win::tray_running();
    #[cfg(not(windows))]
    true
}

fn apply(ui: &MainWindow, ev: Event, offset: i64) {
    match ev {
        // İlk bağlantıda iskelet, sonrakilerde uyarı zaten duruyor
        Event::Connecting => {}
        Event::Connected { .. } => {
            LINK_TIMER.with(|t| t.stop());
            ui.set_connected(true);
            ui.set_status("".into());
            QUERY.with(|q| q.borrow().as_ref().map(|f| f()));
            live_refill(ui, offset);
            if ui.get_tab() == 1 {
                hist_query(ui, offset);
            }
            tray_refresh(ui, 0, false); // menüde kurulu olmayan bölüm gri (ADR-0058)
        }
        Event::Disconnected { reason } => {
            ui.set_connected(false);
            link_down(ui, &reason, offset);
            ui.set_lm_state(0);
            LAST_SENS.set(None);
            ui.set_ai_state(0);
            ui.set_alarms("".into());
            events_rebuild(ui, offset);
            live_stale(ui, offset);
            replies_lost();
            hist_failed(ui, offset);
        }
        Event::Msg(S2C::Metrics(None)) => {
            ui.set_lm_state(2);
            live_stale(ui, offset);
        }
        Event::Msg(S2C::Metrics(Some(m))) => {
            show_metrics(ui, &m, offset);
            LAST_AI.with_borrow(|a| show_ai(ui, a.as_ref(), unix_now()));
            // Canlı AI kartları: kotalar + token tüketimi (2 dk'da bir rapor)
            if ui.get_tab() == 0 && ui.get_ai_state() != 0 {
                aitab::poll_live(ui, |ui| {
                    LAST_AI.with_borrow(|a| show_ai(ui, a.as_ref(), unix_now()));
                });
            }
        }
        Event::Msg(S2C::Sensors(v)) => {
            LAST_SENS.set(Some(v)); // kart metni + çizgi 1 Hz `graphs` ile
        }
        Event::Msg(S2C::Ai(a)) => {
            show_ai(ui, a.as_ref(), unix_now());
            LAST_AI.set(a);
            aitab::refresh_quotas(ui);
        }
        // Top-5 Canlı'dan kalktı (ADR-0054); süreçler kendi sekmesinde
        Event::Msg(S2C::Top(_)) => {}
        Event::Msg(S2C::Alarms(a)) => {
            ui.set_alarms(a.join(", ").into());
            events_rebuild(ui, offset);
        }
        Event::Msg(S2C::Event(e)) => {
            // Aktif liste deck'te de tutulur; burada yalnız gösterim için güncellenir.
            let mut a: Vec<String> = ui
                .get_alarms()
                .split(", ")
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
            match e.kind {
                0 if !a.contains(&e.name) => a.push(e.name.clone()),
                1 => a.retain(|x| *x != e.name),
                _ => {}
            }
            ui.set_alarms(a.join(", ").into());
            EVLOG.with_borrow_mut(|l| l.add(&e));
            events_rebuild(ui, offset);
        }
        Event::Msg(S2C::Events(v)) => {
            EVLOG.with_borrow_mut(|l| v.iter().for_each(|e| l.add(e)));
            events_rebuild(ui, offset);
            if ui.get_tab() == 1 {
                hist_draw(ui, offset); // olay bantları
            }
        }
        Event::Msg(S2C::History {
            from_ms,
            step_ms,
            points,
        }) => {
            let done = HQ.with_borrow_mut(|h| {
                let live = *h.pending.front()?;
                if points.is_empty() {
                    h.pending.pop_front();
                    return (live || !h.pending.contains(&false)).then_some(live);
                }
                if live {
                    let (n, total) = (h.fill.len() as u64, h.ram_total_mb.max(1) as f32);
                    // Boş kova da yer tutar (ts 0), dolguda atlanır
                    h.fill.extend(points.iter().enumerate().map(|(i, p)| {
                        p.as_ref().map_or_else(Sample::default, |p| Sample {
                            ts_s: (from_ms + step_ms * (n + i as u64)) / 1000,
                            cpu: p.cpu_avg,
                            ram: p.ram_mb as f32 / total,
                            dr: p.disk_r_kbps,
                            dw: p.disk_w_kbps,
                            rx: p.net_rx_kbps,
                            tx: p.net_tx_kbps,
                            ..Default::default()
                        })
                    }));
                } else if h.pending.iter().filter(|l| !**l).count() == 1 {
                    (h.rx.0, h.rx.1) = (from_ms, step_ms);
                    h.rx.2.extend(points);
                }
                None
            });
            match done {
                Some(true) => live_filled(ui, offset),
                Some(false) => hist_finish(ui, offset),
                None => {}
            }
        }
        Event::Msg(_) => {}
    }
}

/// Geçmiş görünümü (ADR-0054): yuva 5–9, aralık `histview::View`.
const HIST_SLOT0: usize = LIVE_SLOTS;
const HIST_END: usize = HIST_SLOT0 + 5;
/// Süreç ayrıntısı CPU grafiği.
const PROC_SLOT: usize = HIST_END;
/// AI limit grafiği.
const AI_SLOT: usize = PROC_SLOT + 1;
const SLOTS: usize = AI_SLOT + 1;

fn unix_now() -> i64 {
    (now_ms() / 1000) as i64
}

/// Canlı kartları: 0 CPU, 1 GPU, 2 RAM, 3 disk, 4 ağ (Geçmiş'in ilk 5 kartıyla aynı sıra).
const LIVE_SLOTS: usize = 5;

/// Taskbar ile aynı biçim ("22.6 KB/s").
fn rate(kbps: u32) -> String {
    lowmon_core::fmt::rate(kbps as u64 * 1024)
}

fn set_vec<T: Clone + 'static>(cur: ModelRc<T>, v: Vec<T>, set: impl FnOnce(ModelRc<T>)) {
    match cur.as_any().downcast_ref::<VecModel<T>>() {
        Some(m) => m.set_vec(v),
        None => set(ModelRc::new(VecModel::from(v))),
    }
}

// shortcut: yerel saat farkı açılışta bir kez alınır; yaz saatine geçişte uygulama yeniden açılana kadar 1 saat kayar
fn local_offset_s() -> i64 {
    #[cfg(windows)]
    return win::utc_offset_s();
    #[cfg(not(windows))]
    0
}

/// `YYYY-MM-DD HH:MM:SS` (yerel). Gün → takvim: H. Hinnant `civil_from_days`.
fn fmt_time(ts_ms: u64, offset_s: i64) -> String {
    let s = ts_ms as i64 / 1000 + offset_s;
    let (days, sod) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    let (y, m, d) = lowmon_core::time::civil(days.max(0) as u64);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        sod / 3600,
        sod % 3600 / 60,
        sod % 60
    )
}

#[cfg(test)]
mod tests;
