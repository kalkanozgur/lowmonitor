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
mod procs;
mod settings;
mod uistate;
#[cfg(windows)]
mod win;

use history::{History, Sample, nice_scale, temp_buckets};
use lowdeck_client::{Client, Config, Event};
use lowdeck_proto::{
    AiUsage, AiWindow, C2S, EventItem, HIST_POINTS_MAX, HistPoint, Metrics, S2C, Sensors, TOPIC_AI,
    TOPIC_EVENTS, TOPIC_METRICS, TOPIC_SENSORS,
};
use lowmon_ai::text::tr;
use lowmon_core::time::now_ms;
use slint::{Model, ModelRc, VecModel};
use std::rc::Rc;

const HISTORY_MS: u64 = 24 * 3_600_000;

fn main() -> Result<(), slint::PlatformError> {
    // Tek örnek kontrolünden önce: yükseltilmiş kopya mutex'i görüp çıkmasın.
    if let Some(code) = kill_mode() {
        std::process::exit(code);
    }
    let ai = std::env::args().any(|a| a == "--ai");
    // Yükseltilmiş servis ayarı kopyası tek örnek kuralının dışında (ADR-0030 eki).
    let admin = std::env::args().any(|a| a == "--service-settings");
    #[cfg(windows)]
    if !admin && !win::single_instance(ai) {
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
    charts_init(&ui);
    events_init(&ui, offset);
    hist_init(&ui, offset);
    procs_init(&ui, offset);
    settings_init(&ui);
    if admin {
        ui.set_admin(true);
        ui.set_settings_cat(5);
        ui.set_tab(5);
        svc_init(&ui);
    }
    window_events(&ui);
    aitab::init(&ui, offset);
    #[cfg(windows)]
    {
        let w = ui.as_weak();
        win::on_show_ai(move || {
            let _ = w.upgrade_in_event_loop(|ui| ui.set_tab(4));
        });
    }
    if !admin {
        uistate::restore(&ui);
        let w = ui.as_weak();
        ui.window().on_close_requested(move || {
            w.upgrade().inspect(uistate::save);
            slint::CloseRequestResponse::HideWindow
        });
    }
    if ai {
        ui.set_tab(4);
    }

    match target() {
        Some((port, token)) => start_client(&ui, port, token, offset),
        // deck.toml'u tray ilk açılışta yazar; arayüz oluşturmaz (token tray'inkiyle aynı olmalı).
        None => ui.set_status(
            tr(
                "deck.toml yok: LowMonitor tray'ini bir kez çalıştırın",
                "deck.toml missing: run the LowMonitor tray once",
            )
            .into(),
        ),
    }
    ui.run()
}

/// İstemciyi başlatır; `Rc<Client>` kancaların (küçültme, Yenile, bağlanınca geçmiş) closure'larında yaşar.
fn start_client(ui: &MainWindow, port: u16, token: String, offset: i64) {
    let weak = ui.as_weak();
    let client = Rc::new(Client::start(
        Config {
            host: "127.0.0.1".into(),
            port,
            token,
            name: tr("LowMonitor arayüzü", "LowMonitor interface").into(),
        },
        move |ev| {
            let _ = weak.upgrade_in_event_loop(move |ui| apply(&ui, ev, offset));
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
fn window_events(ui: &MainWindow) {
    use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};
    let weak = ui.as_weak();
    let mods = std::cell::Cell::new(slint::winit_030::winit::keyboard::ModifiersState::empty());
    ui.window().on_winit_window_event(move |_, ev| {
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
        // Kutu / UAC / Notepad'den dönüş: tray durumu değişmiş olabilir
        if let WindowEvent::Focused(true) = ev
            && let Some(ui) = weak.upgrade()
            && ui.get_tab() == 5
        {
            tray_refresh(&ui, 0, false);
        }
        // Windows'ta küçültme = 0×0 Resized; yalnız durum değişince işlem
        if let WindowEvent::Resized(s) = ev {
            let minimized = s.width == 0 && s.height == 0;
            if MINIMIZED.with(|m| m.replace(minimized)) != minimized {
                CLIENT.with(|c| c.borrow().as_ref().map(|c| c.subscribe(topics(minimized))));
                FILL_DUE.set(!minimized);
                if let Some(ui) = weak.upgrade() {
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
                    if tab == 1 || tab == 3 {
                        k.set_find(k.get_find() + 1);
                    } else {
                        k.set_find_on_open(true);
                        ui.set_tab(3);
                    }
                }
                _ => return false,
            }
            true
        }
        Key::Named(NamedKey::Escape) => match tab {
            1 if !ui.global::<Events>().get_query().is_empty() => {
                let g = ui.global::<Events>();
                g.set_query("".into());
                g.invoke_filter_changed();
                true
            }
            2 if ui.global::<Hist>().get_focus() >= 0 => {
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

// ---------------- Süreçler (LM spek §9.4, §10) ----------------

/// Sonlandırma hedefi: ilk tıkta sabitlenir, onayda yalnız bu liste sonlandırılır.
struct Ending {
    name: String,
    /// Grup başlığından (aynı adlı hepsi).
    group: bool,
    procs: Vec<(u32, i64)>,
}

struct ProcUi {
    tracker: procs::Tracker,
    rows: Vec<procs::Row>,
    /// Tarama buffer'ı (Windows), yeniden kullanılır.
    buf: Vec<u64>,
    selected: Option<(u32, i64)>,
    /// Arama: ad (büyük/küçük harf duyarsız) ya da PID içerir.
    filter: String,
    sort: procs::SortBy,
    /// İlk tık yapıldı, onay bekleyen sonlandırma.
    ending: Option<Ending>,
    /// Yükseltilmiş kopya bekleniyor.
    busy: bool,
    open: bool,
    status: String,
    timer: slint::Timer,
    /// Açık gruplar (ad).
    expanded: std::collections::HashSet<String>,
    /// Seçili sürecin CPU geçmişi (0..1) + bir kez okunan ayrıntılar.
    cpu_hist: std::collections::VecDeque<f32>,
    detail: ProcDetail,
}

impl Default for ProcUi {
    fn default() -> Self {
        Self {
            tracker: Default::default(),
            rows: Vec::new(),
            buf: Vec::new(),
            selected: None,
            filter: String::new(),
            sort: procs::SortBy::Cpu,
            ending: None,
            busy: false,
            open: false,
            status: String::new(),
            timer: slint::Timer::default(),
            expanded: Default::default(),
            cpu_hist: Default::default(),
            detail: ProcDetail::default(),
        }
    }
}

/// `--kill <pid> <ctime> [<pid> <ctime> …]` ise sonuç kodu (yükseltilmiş kopya).
fn kill_mode() -> Option<i32> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first()? != "--kill" {
        return None;
    }
    let Some(list) = procs::parse_targets(&a[1..]) else {
        return Some(procs::exit::FAILED);
    };
    let codes: Vec<i32> = list.iter().map(|&(p, c)| kill_now(p, c)).collect();
    Some(procs::exit::combine(&codes))
}

fn kill_now(pid: u32, ctime: i64) -> i32 {
    #[cfg(windows)]
    return win::kill(pid, ctime);
    #[cfg(not(windows))]
    {
        let _ = (pid, ctime);
        procs::exit::FAILED
    }
}

fn procs_init(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Procs>();
    g.set_rows(ModelRc::new(VecModel::<ProcRow>::default()));
    let w = ui.as_weak();
    ui.on_tab_changed(move |t| {
        let Some(ui) = w.upgrade() else { return };
        PROCS.with(|p| {
            let mut p = p.borrow_mut();
            p.open = t == 3;
            p.ending = None;
        });
        procs_sync(&ui);
        drop_hidden(&ui, t);
        if t == 0 {
            // Canlı gizliyken yalnız örnek biriktirilir
            live_lines(now_ms() / 1000);
            live_cards(&ui, offset);
            render_range(&ui, 0..LIVE_SLOTS);
        }
        if t == 2 {
            hist_query(&ui, offset); // her açılışta güncel veri (hazır aralıkta bitiş = şimdi)
        }
        if t == 4 {
            tray_refresh(&ui, 0, false); // kurulu değil bilgisi (ADR-0058)
            aitab::refresh(&ui, offset);
        }
        if t == 5 {
            if settings_clean(&ui) {
                settings_load(&ui, None); // kaydedilmemiş değişiklik sekme değişince kaybolmaz
            }
            tray_refresh(&ui, 0, false);
        }
    });
    let w = ui.as_weak();
    g.on_sort_changed(move || {
        w.upgrade().inspect(procs_render);
    });
    let w = ui.as_weak();
    g.on_filter_changed(move |f| {
        let Some(ui) = w.upgrade() else { return };
        PROCS.with_borrow_mut(|p| p.filter = f.to_lowercase());
        procs_render(&ui);
    });
    let w = ui.as_weak();
    g.on_toggle(move |name| {
        let Some(ui) = w.upgrade() else { return };
        PROCS.with_borrow_mut(|p| {
            if !p.expanded.remove(name.as_str()) {
                p.expanded.insert(name.into());
            }
        });
        procs_render(&ui);
    });
    let w = ui.as_weak();
    // Liste süzülüp gruplanabildiği için satır indeksi değil PID gelir.
    g.on_select(move |pid| {
        let Some(ui) = w.upgrade() else { return };
        PROCS.with_borrow_mut(|p| {
            let Some(r) = p.rows.iter().find(|r| r.pid as i32 == pid).cloned() else {
                return;
            };
            p.selected = Some((r.pid, r.ctime));
            p.ending = None;
            p.status.clear();
            p.cpu_hist.clear();
            p.cpu_hist.push_back(r.cpu as f32 / 10_000.0);
            #[cfg(windows)]
            let (path, cmd) = win::proc_details(r.pid);
            #[cfg(not(windows))]
            let (path, cmd): (Option<String>, Option<String>) = (None, None);
            // FILETIME (100 ns, 1601) → Unix ms
            let started = (r.ctime / 10_000 - 11_644_473_600_000).max(0) as u64;
            p.detail = ProcDetail {
                name: r.name.as_str().into(),
                pid: r.pid.to_string().into(),
                path: path.unwrap_or_default().into(),
                cmd: cmd.unwrap_or_default().into(),
                started: if r.ctime > 0 {
                    fmt_time(started, offset)[..16].into()
                } else {
                    "".into()
                },
                ..Default::default()
            };
        });
        procs_render(&ui);
    });
    let w = ui.as_weak();
    g.on_close(move || {
        let Some(ui) = w.upgrade() else { return };
        PROCS.with_borrow_mut(|p| {
            p.selected = None;
            p.ending = None;
        });
        procs_render(&ui);
    });
    let w = ui.as_weak();
    g.on_end(move |name, pid| {
        w.upgrade().inspect(|ui| proc_end(ui, &name, pid));
    });
    let w = ui.as_weak();
    g.on_cancel(move || {
        let Some(ui) = w.upgrade() else { return };
        PROCS.with_borrow_mut(|p| {
            p.ending = None;
            p.status.clear();
        });
        procs_render(&ui);
    });
}

/// Tarama yalnız sekme açık ve pencere küçültülmemişken (tek periyodik iş, 2 s); kapanınca timer durur.
fn procs_sync(ui: &MainWindow) {
    let active = PROCS.with(|p| p.borrow().open) && !MINIMIZED.with(|m| m.get());
    let running = PROCS.with(|p| p.borrow().timer.running());
    if active && !running {
        procs_refresh(ui);
        let w = ui.as_weak();
        PROCS.with(|p| {
            p.borrow().timer.start(
                slint::TimerMode::Repeated,
                std::time::Duration::from_millis(procs::SCAN_MS),
                move || {
                    if let Some(ui) = w.upgrade() {
                        procs_refresh(&ui);
                    }
                },
            )
        });
    } else if !active && running {
        PROCS.with(|p| {
            let mut p = p.borrow_mut();
            p.timer.stop();
            p.tracker.reset();
        });
    }
}

fn procs_refresh(ui: &MainWindow) {
    // Fare liste üzerindeyken ya da onay beklerken liste dondurulur: seçilecek satır kaymasın.
    // Tarama da atlanır; sonraki taramada CPU deltası daha uzun aralıktan hesaplanır (doğru).
    if ui.global::<Procs>().get_hover() || PROCS.with(|p| p.borrow().ending.is_some()) {
        return;
    }
    let ncpu = std::thread::available_parallelism().map_or(1, |n| n.get() as u64);
    PROCS.with(|p| {
        let mut p = p.borrow_mut();
        let raw = scan(&mut p.buf);
        let sort = p.sort;
        p.rows = p.tracker.update(now_ms(), ncpu, raw, sort);
        // Seçili süreç öldüyse seçim düşer; yaşıyorsa CPU geçmişine eklenir
        if let Some(sel) = p.selected {
            match p
                .rows
                .iter()
                .find(|r| (r.pid, r.ctime) == sel)
                .map(|r| r.cpu)
            {
                Some(cpu) => {
                    p.cpu_hist.push_back(cpu as f32 / 10_000.0);
                    if p.cpu_hist.len() > PROC_HIST {
                        p.cpu_hist.pop_front();
                    }
                }
                None => {
                    p.selected = None;
                }
            }
        }
    });
    procs_render(ui);
}

fn procs_render(ui: &MainWindow) {
    let g = ui.global::<Procs>();
    let (key, desc) = (g.get_sort_key(), g.get_sort_desc());
    PROCS.with_borrow(|p| {
        let groups = procs::group(&p.rows, &p.filter, key, desc);
        // Çubuklar listedeki en büyük grup/sürece göre
        let max_cpu = groups.iter().map(|g| g.cpu).max().unwrap_or(0).max(1) as f32;
        let max_ws = groups.iter().map(|g| g.ws_mb).max().unwrap_or(0).max(1) as f32;
        let row = |r: &procs::Row, count| ProcRow {
            pid: r.pid as i32,
            name: r.name.as_str().into(),
            count,
            expanded: false,
            cpu: procs::fmt_cpu(r.cpu).into(),
            cpu_frac: r.cpu as f32 / max_cpu,
            ws: format!("{} MB", r.ws_mb).into(),
            ws_frac: r.ws_mb as f32 / max_ws,
            protected: procs::protected(r.pid, &r.name),
            selected: p.selected == Some((r.pid, r.ctime)),
            confirm: p
                .ending
                .as_ref()
                .is_some_and(|e| !e.group && e.procs == [(r.pid, r.ctime)]),
        };
        let mut rows = Vec::new();
        let mut shown = 0;
        for grp in &groups {
            shown += grp.rows.len();
            if let [only] = grp.rows[..] {
                rows.push(row(only, 1));
                continue;
            }
            let open = p.expanded.contains(grp.name) || !p.filter.is_empty();
            rows.push(ProcRow {
                name: grp.name.into(),
                count: grp.rows.len() as i32,
                expanded: open,
                cpu: procs::fmt_cpu(grp.cpu.min(u16::MAX as u32) as u16).into(),
                cpu_frac: grp.cpu as f32 / max_cpu,
                ws: format!("{} MB", grp.ws_mb).into(),
                ws_frac: grp.ws_mb as f32 / max_ws,
                protected: !procs::group_endable(grp.name)
                    || grp.rows.iter().all(|r| procs::protected(r.pid, &r.name)),
                confirm: p
                    .ending
                    .as_ref()
                    .is_some_and(|e| e.group && e.name == grp.name),
                // Kapalı grupta seçili üye varsa başlık vurgulanır
                selected: !open
                    && grp
                        .rows
                        .iter()
                        .any(|r| p.selected == Some((r.pid, r.ctime))),
                ..Default::default()
            });
            if open {
                rows.extend(grp.rows.iter().map(|r| row(r, 0)));
            }
        }
        sync_model(&g.get_rows(), rows);
        let sel = p
            .selected
            .and_then(|s| p.rows.iter().find(|r| (r.pid, r.ctime) == s));
        g.set_has_detail(sel.is_some());
        if let Some(r) = sel {
            let peak = p.cpu_hist.iter().copied().fold(0.0, f32::max);
            // Ölçek: %1, 2, 5, 10, 20, 50, 100 (düşük CPU'lu süreç de okunur)
            let scale = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0]
                .into_iter()
                .find(|s| peak <= *s)
                .unwrap_or(1.0);
            g.set_detail(ProcDetail {
                cpu: procs::fmt_cpu(r.cpu).into(),
                ws: format!("{} MB", r.ws_mb).into(),
                scale: format!("{:.0} %", scale * 100.0).into(),
                ..p.detail.clone()
            });
            let n = p.cpu_hist.len();
            let pts = p
                .cpu_hist
                .iter()
                .enumerate()
                .map(|(i, v)| Some((1.0 - (n - 1 - i) as f32 / (PROC_HIST - 1) as f32, v / scale)))
                .collect();
            CHARTS.with_borrow_mut(|(slots, _)| {
                slots[PROC_SLOT].lines = vec![chart::Line {
                    pts,
                    color: 0,
                    fill: true,
                }];
            });
            render_slot(ui, PROC_SLOT);
        }
        g.set_can_kill(!p.busy && sel.is_some_and(|r| !procs::protected(r.pid, &r.name)));
        g.set_confirm(p.ending.is_some());
        g.set_detail_confirm(
            p.ending
                .as_ref()
                .is_some_and(|e| !e.group && e.procs.first().copied() == p.selected),
        );
        g.set_busy(p.busy);
        let total = p.rows.len();
        let status = match (p.status.is_empty(), p.filter.is_empty()) {
            (false, _) => p.status.clone(),
            (true, true) => format!(
                "{total} {}  ·  {} {}",
                tr("süreç", "processes"),
                groups.len(),
                tr("uygulama", "apps")
            ),
            (true, false) => format!("{shown} / {total} {}", tr("süreç", "processes")),
        };
        g.set_status(status.into());
    });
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

/// İki aşama: ilk tık onay ister, ikincisi sonlandırır. `pid` 0 → `name` grubunun süzgeçte görünen, korumasız
/// üyeleri. Erişim reddinde yükseltilmiş kopya (tek UAC) ayrı thread'de beklenir.
fn proc_end(ui: &MainWindow, name: &str, pid: i32) {
    let target = PROCS.with_borrow_mut(|p| {
        if p.busy {
            return None;
        }
        let group = pid == 0;
        if group && !procs::group_endable(name) {
            return None;
        }
        let procs: Vec<(u32, i64)> = p
            .rows
            .iter()
            .filter(|r| {
                if group {
                    r.name == name && procs::matches(r, &p.filter)
                } else {
                    r.pid as i32 == pid
                }
            })
            .filter(|r| !procs::protected(r.pid, &r.name))
            .map(|r| (r.pid, r.ctime))
            .collect();
        if procs.is_empty() {
            return None;
        }
        // İkinci tık: ilk tıkta sabitlenen liste (bu arada açılanlar dahil edilmez)
        if let Some(e) = p
            .ending
            .take_if(|e| e.group == group && e.name == name && (group || e.procs == procs))
        {
            return Some(e);
        }
        let what = if group {
            format!("{name} ({} {})", procs.len(), tr("süreç", "processes"))
        } else {
            format!("{name} (PID {pid})")
        };
        p.status = format!(
            "{what} {}",
            tr(
                "sonlandırılsın mı? Kaydedilmemiş veriler kaybolabilir.",
                ": end? Unsaved data may be lost."
            )
        );
        p.ending = Some(Ending {
            name: name.into(),
            group,
            procs,
        });
        None
    });
    let Some(e) = target else {
        return procs_render(ui);
    };
    let mut codes: Vec<((u32, i64), i32)> = e
        .procs
        .iter()
        .map(|&(p, c)| ((p, c), kill_now(p, c)))
        .collect();
    // Grupta ana süreçle birlikte kapanmakta olan çocuk "erişim reddedildi" döner: boşuna UAC istenmesin
    if e.group && codes.iter().any(|(_, c)| *c == procs::exit::DENIED) {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let live: std::collections::HashSet<(u32, i64)> = scan(&mut Vec::new())
            .iter()
            .map(|r| (r.pid, r.ctime))
            .collect();
        for (t, c) in &mut codes {
            if *c == procs::exit::DENIED && !live.contains(t) {
                *c = procs::exit::GONE;
            }
        }
    }
    #[cfg(windows)]
    {
        let denied: Vec<(u32, i64)> = codes
            .iter()
            .filter(|(_, c)| *c == procs::exit::DENIED)
            .map(|(t, _)| *t)
            .collect();
        if !denied.is_empty() {
            PROCS.with_borrow_mut(|p| {
                p.busy = true;
                p.status = format!(
                    "{}: {}",
                    e.name,
                    tr(
                        "yönetici onayı isteniyor…",
                        "asking for administrator approval…"
                    )
                );
            });
            procs_render(ui);
            let w = ui.as_weak();
            std::thread::spawn(move || {
                let code = win::kill_elevated(&denied);
                let _ = w.upgrade_in_event_loop(move |ui| {
                    PROCS.with_borrow_mut(|p| p.busy = false);
                    for (_, c) in &mut codes {
                        if *c == procs::exit::DENIED {
                            *c = code;
                        }
                    }
                    proc_ended(&ui, &e, &codes);
                });
            });
            return;
        }
    }
    proc_ended(ui, &e, &codes);
}

/// Sonuç metni; kapananlar listeden hemen düşer (fare listedeyken tarama durur).
fn proc_ended(ui: &MainWindow, e: &Ending, codes: &[((u32, i64), i32)]) {
    use procs::exit;
    let gone = |c: i32| c == exit::OK || c == exit::GONE;
    let only: Vec<i32> = codes.iter().map(|(_, c)| *c).collect();
    let code = exit::combine(&only);
    PROCS.with_borrow_mut(|p| {
        p.rows.retain(|r| {
            !codes
                .iter()
                .any(|(t, c)| *t == (r.pid, r.ctime) && gone(*c))
        });
        p.status = if e.group {
            let n = only.iter().filter(|c| gone(**c)).count();
            let done = format!(
                "{}: {n} / {} {}",
                e.name,
                only.len(),
                tr("süreç sonlandırıldı", "processes ended")
            );
            if gone(code) {
                done
            } else {
                format!("{done}  ·  {}", exit::text(code, &e.name))
            }
        } else {
            exit::text(code, &e.name)
        };
    });
    procs_render(ui);
    procs_refresh(ui);
}

#[cfg(windows)]
fn scan(buf: &mut Vec<u64>) -> Vec<procs::RawProc> {
    win::scan(buf)
}

/// Geliştirme (Linux + mock): sabit sahte süreçler, CPU zamanı saatle artar.
#[cfg(not(windows))]
fn scan(_: &mut Vec<u64>) -> Vec<procs::RawProc> {
    let t = now_ms() * 10_000; // 100 ns
    [
        ("System", 4, 1),
        ("explorer.exe", 1200, 5),
        ("firefox.exe", 3400, 160),
        ("Code.exe", 5100, 70),
        ("lowmon-tray.exe", 880, 1),
        ("lsass.exe", 700, 2),
    ]
    .iter()
    .enumerate()
    .map(|(i, &(name, pid, w))| procs::RawProc {
        pid,
        ctime: 1,
        cpu_100ns: t / 100 * w,
        ws_bytes: ((i as u64 + 1) * 90) << 20,
        name: name.into(),
    })
    .collect()
}

/// Geçmiş yanıt tamponu. `pending` = yanıtı bitmemiş sorgu sayısı: yalnız sonuncusunun parçaları tutulur
/// (öncekilerin parçaları `pending > 1` iken gelir, atılır).
#[derive(Default)]
struct HistRx {
    /// Yanıtı beklenen sorgular, gönderim sırasıyla: `true` = Canlı'nın açılış dolgusu, `false` = Geçmiş.
    pending: std::collections::VecDeque<bool>,
    /// Canlı dolgusunun gelen kovaları.
    fill: Vec<Sample>,
    from_ms: u64,
    step_ms: u64,
    pts: Vec<Option<HistPoint>>,
    /// `pts` kovalarıyla hizalı sıcaklık/GPU (tray'in dakikalık dosyası, ADR-0035).
    temps: Vec<Option<lowmon_sensors::log::Rec>>,
    /// Son `Metrics`'ten; RAM grafiği ölçeği (yoksa geçmişteki max).
    ram_total_mb: u32,
}

thread_local! {
    static CLIENT: std::cell::RefCell<Option<Rc<Client>>> = const { std::cell::RefCell::new(None) };
    /// Son AI durumu: geri sayım her metrik örneğinde yenilenir (ek timer yok).
    static LAST_AI: std::cell::RefCell<Option<AiUsage>> = const { std::cell::RefCell::new(None) };
    /// Son tray sensör okuması (`TOPIC_SENSORS`, ~2 s); 1 Hz grafik örneğine eklenir.
    static LAST_SENS: std::cell::Cell<Option<Sensors>> = const { std::cell::Cell::new(None) };
    /// Canlı grafiği kayıttan doldurulacak (bağlanınca, küçültmeden dönünce); ilk metrikte yapılır.
    static FILL_DUE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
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

/// (port, token): argümanlar, yoksa `deck.toml` (`bind` LAN adresi; arayüz loopback'e bağlanır).
fn target() -> Option<(u16, String)> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<String> = a
        .into_iter()
        .filter(|x| x != "--ai" && x != "--service-settings")
        .collect();
    if let [port, token] = a.as_slice() {
        return Some((port.parse().ok()?, token.clone()));
    }
    let c = lowmon_deck::load(&lowmon_deck::config_path()).ok()?;
    Some((c.port, c.token))
}

fn apply(ui: &MainWindow, ev: Event, offset: i64) {
    match ev {
        Event::Connecting => {
            ui.set_connected(false);
            ui.set_status(tr("Bağlanıyor…", "Connecting…").into());
        }
        Event::Connected { server } => {
            ui.set_connected(true);
            ui.set_status(format!("{}: {server}", tr("Bağlı", "Connected")).into());
            QUERY.with(|q| q.borrow().as_ref().map(|f| f()));
            FILL_DUE.set(true);
            tray_refresh(ui, 0, false); // menüde kurulu olmayan bölüm gri (ADR-0058)
        }
        Event::Disconnected { reason } => {
            ui.set_connected(false);
            ui.set_status(
                format!(
                    "{}: {reason}",
                    tr("Tray'e bağlı değil", "Not connected to tray")
                )
                .into(),
            );
            ui.set_lm_state(0);
            LAST_SENS.set(None);
            ui.set_ai_state(0);
            ui.set_alarms("".into());
            events_rebuild(ui, offset);
            clear_graphs(ui);
            // yanıtlar kayboldu
            HQ.with_borrow_mut(|h| {
                h.pending.clear();
                h.fill.clear();
            });
        }
        Event::Msg(S2C::Metrics(None)) => {
            ui.set_lm_state(2);
            clear_graphs(ui);
        }
        Event::Msg(S2C::Metrics(Some(m))) => {
            show_metrics(ui, &m, offset);
            LAST_AI.with_borrow(|a| show_ai(ui, a.as_ref(), unix_now()));
            // Canlı AI bandı: token tüketimi + limite kalan süre (2 dk'da bir rapor)
            if ui.get_tab() == 0 && ui.get_ai_state() == 1 {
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
            if ui.get_tab() == 2 {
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
                    (h.from_ms, h.step_ms) = (from_ms, step_ms);
                    h.pts.extend(points);
                }
                None
            });
            match done {
                Some(true) => live_filled(),
                Some(false) => hist_finish(ui, offset),
                None => {}
            }
        }
        Event::Msg(_) => {}
    }
}

/// Olaylar sekmesi kancaları (filtre, arama, yenile).
fn events_init(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Events>();
    g.set_rows(ModelRc::new(VecModel::<EventRow>::default()));
    g.set_active(ModelRc::new(VecModel::<ActiveAlarm>::default()));
    let w = ui.as_weak();
    g.on_filter_changed(move || {
        if let Some(ui) = w.upgrade() {
            events_rebuild(&ui, offset);
        }
    });
    let w = ui.as_weak();
    g.on_dismiss(move || {
        let id = lowmon_core::tray::cmd::ALARM_DISMISS as i32;
        w.upgrade().inspect(|ui| ui.invoke_tray_cmd(id));
    });
    g.on_refresh(|| {
        QUERY
            .with(|q| q.borrow().as_ref().map(|f| f()))
            .unwrap_or_default()
    });
}

/// Satırları ve aktif alarm kartlarını günlükten yeniden kurar (yalnız olay gelince / filtre değişince).
fn events_rebuild(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Events>();
    let (filter, query) = (g.get_filter(), g.get_query());
    let now = now_ms();
    let today = &fmt_time(now, offset)[..10];
    // Bugünse "14:32", değilse "12-11 14:32"
    let hm = |ms: u64| {
        let t = fmt_time(ms, offset);
        if &t[..10] == today {
            t[11..16].to_string()
        } else {
            t[5..16].to_string()
        }
    };
    let dur = |ms: u64| events::duration(ms, tr);
    // Günlükte Geçmiş sorgusundan eski olaylar da var; sekme son 24 sa + süren alarmlar
    let since = now.saturating_sub(24 * 3_600_000);
    let entries: Vec<events::Entry> = EVLOG
        .with_borrow(events::Log::entries)
        .into_iter()
        .filter(|e| e.kind == 0 || e.end_ms.or(e.start_ms).unwrap_or(0) >= since)
        .collect();
    let rows: Vec<EventRow> = entries
        .iter()
        .filter_map(|e| {
            let desc = event_desc(&e.item);
            if !events::matches(e, filter, &desc, &query) {
                return None;
            }
            let (time, span) = match (e.kind, e.start_ms, e.end_ms) {
                (0, Some(st), _) => (
                    hm(st),
                    format!(
                        "{} · {}",
                        tr("sürüyor", "ongoing"),
                        dur(now.saturating_sub(st))
                    ),
                ),
                (1, Some(st), Some(en)) => (
                    hm(st),
                    format!("→ {} · {}", hm(en), dur(en.saturating_sub(st))),
                ),
                (1, None, Some(en)) => (hm(en), tr("temizlendi", "cleared").into()),
                (_, st, en) => (hm(st.or(en).unwrap_or(0)), String::new()),
            };
            Some(EventRow {
                time: time.into(),
                span: span.into(),
                kind: e.kind as i32,
                name: e.item.name.as_str().into(),
                desc: desc.into(),
                value: fmt_event_value(&e.item).into(),
            })
        })
        .collect();
    // Aktif liste deck'ten (`alarms`); açılışı günlükteyse değer + başlangıç oradan
    let active: Vec<ActiveAlarm> = ui
        .get_alarms()
        .split(", ")
        .filter(|n| !n.is_empty())
        .map(|n| {
            let open = entries.iter().find(|e| e.kind == 0 && e.item.name == n);
            let fallback = EventItem {
                kind: events::RAISE,
                name: n.into(),
                ..Default::default()
            };
            let item = open.map_or(&fallback, |e| &e.item);
            ActiveAlarm {
                name: n.into(),
                desc: event_desc(item).into(),
                value: open
                    .map(|e| fmt_event_value(&e.item))
                    .unwrap_or_default()
                    .into(),
                since: open
                    .and_then(|e| e.start_ms)
                    .map(|st| {
                        format!(
                            "{} {} · {}",
                            tr("Başlangıç", "Since"),
                            hm(st),
                            dur(now.saturating_sub(st))
                        )
                    })
                    .unwrap_or_default()
                    .into(),
            }
        })
        .collect();
    set_vec(g.get_rows(), rows, |v| g.set_rows(v));
    set_vec(g.get_active(), active, |v| g.set_active(v));
}

/// Olayın okunur açıklaması. Sistem adları `lowmon-svc` `main.rs` (`sys.push` / `start_events`) ile aynı.
fn event_desc(e: &EventItem) -> String {
    let t = |a: &'static str, b: &'static str| tr(a, b).to_string();
    match (e.kind, e.name.as_str()) {
        (2, "service_start") => t("Servis başladı", "Service started"),
        (2, "config_invalid") => t(
            "config.toml hatalı; varsayılan ayarlar kullanılıyor",
            "config.toml invalid; using defaults",
        ),
        (2, "pipe_unavailable") => t(
            "Pipe açılamadı; tray ve arayüz servise bağlanamaz",
            "Pipe unavailable; tray and UI cannot connect",
        ),
        (2, "integrity") => t(
            "Kayıt dosyasında bozuk bölüm bulundu, atlandı (önceki kapanış temiz değil)",
            "Corrupt log section found and skipped (unclean shutdown)",
        ),
        (2, "retention_ok") => format!(
            "{} ({})",
            tr("Eski kayıtlar temizlendi", "Old logs pruned"),
            e.value
        ),
        (2, "retention_error") => t("Eski kayıtlar temizlenemedi", "Pruning old logs failed"),
        (2, "control_pause") => t("Kayıt duraklatıldı", "Recording paused"),
        (2, "control_resume") => t("Kayıt sürdürüldü", "Recording resumed"),
        (2, "control_reload") if e.value != 0 => t("Ayarlar yeniden yüklendi", "Settings reloaded"),
        (2, "control_reload") => t(
            "Ayarlar yeniden yüklenemedi (config.toml hatalı)",
            "Settings reload failed (config.toml invalid)",
        ),
        (2, "write_error") => t("Kayıt dosyasına yazılamadı", "Log write failed"),
        (2, _) => String::new(),
        (k, name) => {
            // shortcut: metrik kural adından tahmin (kural tanımı config.toml'da, kullanıcıya kapalı); alarm tanımı UI'a gelirse oradan
            let what = match name.split(['_', '.']).next().unwrap_or("") {
                "cpu" => tr("CPU kullanımı", "CPU usage"),
                "ram" | "mem" => tr("Bellek kullanımı", "Memory usage"),
                "disk" => tr("Disk", "Disk"),
                "net" => tr("Ağ", "Network"),
                _ => tr("Ölçüm", "Metric"),
            };
            let state = if k == 0 {
                tr("eşiği aştı", "crossed threshold")
            } else {
                tr("normale döndü", "back to normal")
            };
            format!("{what} {state}")
        }
    }
}

/// Alarm değeri × 100 gelir (LM); sistem olayının değeri kod → gösterilmez.
// shortcut: birim addan tahmin (cpu_/ram_ → %); LM yeni alarm türü eklerse birim buraya
fn fmt_event_value(e: &EventItem) -> String {
    if e.kind == 2 {
        return String::new();
    }
    let unit = if e.name.starts_with("cpu") || e.name.starts_with("ram") {
        "%"
    } else {
        ""
    };
    format!("{:.1}{unit}", e.value as f64 / 100.0)
}

/// Geçmiş görünümü (ADR-0054): yuva 5–9, aralık `histview::View`.
const HIST_SLOT0: usize = LIVE_SLOTS;
const HIST_END: usize = HIST_SLOT0 + 5;
/// Süreç ayrıntısı CPU grafiği.
const PROC_SLOT: usize = HIST_END;
/// AI limit grafiği.
const AI_SLOT: usize = PROC_SLOT + 1;
const SLOTS: usize = AI_SLOT + 1;
/// Ayrıntı grafiği: son 60 tarama (2 dk).
const PROC_HIST: usize = 60;

thread_local! {
    static HVIEW: std::cell::Cell<Option<histview::View>> = const { std::cell::Cell::new(None) };
    /// Tekerlek sonrası sorgu gecikmesi (art arda tekerlekte tek sorgu).
    static HTIMER: slint::Timer = slint::Timer::default();
}

fn hist_init(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Hist>();
    g.set_cards(ModelRc::new(VecModel::from(vec![MetricData::default(); 5])));
    let w = ui.as_weak();
    g.on_choose(move |i| {
        HVIEW.set(Some(histview::View::preset(i, now_ms(), offset)));
        w.upgrade().inspect(|ui| hist_query(ui, offset));
    });
    let w = ui.as_weak();
    g.on_pan(move |d| {
        let now = now_ms();
        HVIEW.set(HVIEW.get().map(|v| v.pan(d, now)));
        w.upgrade().inspect(|ui| hist_query(ui, offset));
    });
    let w = ui.as_weak();
    g.on_now(move || {
        let now = now_ms();
        HVIEW.set(HVIEW.get().map(|v| v.to_now(now)));
        w.upgrade().inspect(|ui| hist_query(ui, offset));
    });
    let w = ui.as_weak();
    ui.global::<Charts>().on_cursor_moved(move |slot, f| {
        let Some(ui) = w.upgrade() else { return };
        if (slot as usize) < HIST_SLOT0 {
            ui.global::<Live>().set_cursor(f);
            return live_cards(&ui, offset);
        }
        let g = ui.global::<Hist>();
        g.set_cursor(f);
        hist_cards(&ui, (f >= 0.0).then_some(f), offset);
    });
    let w = ui.as_weak();
    ui.global::<Charts>().on_wheel(move |slot, f, dy| {
        let Some(ui) = w.upgrade() else { return };
        if (slot as usize) < HIST_SLOT0 {
            return;
        }
        let Some(v) = HVIEW.get() else { return };
        // Tekerlek adımı ≈ 120 birim (Windows); dokunmatik yüzeyde küçük adımlar birikir
        let v = v.zoom(f, dy / 120.0, now_ms());
        HVIEW.set(Some(v));
        hist_labels(&ui, v, offset);
        let w = ui.as_weak();
        HTIMER.with(|t| {
            t.start(
                slint::TimerMode::SingleShot,
                std::time::Duration::from_millis(300),
                move || {
                    w.upgrade().inspect(|ui| hist_query(ui, offset));
                },
            )
        });
    });
}

/// Aralık etiketi + çip / Şimdi durumu.
fn hist_labels(ui: &MainWindow, v: histview::View, offset: i64) {
    let now = now_ms();
    let g = ui.global::<Hist>();
    g.set_preset(v.preset);
    g.set_at_now(v.at_now(now));
    let t = |ms: u64| fmt_time(ms, offset)[5..16].to_string();
    let end = if v.at_now(now) {
        tr("şimdi", "now").to_string()
    } else if fmt_time(v.from_ms, offset)[..10] == fmt_time(v.to_ms, offset)[..10] {
        fmt_time(v.to_ms, offset)[11..16].to_string()
    } else {
        t(v.to_ms)
    };
    let span = histview::span_text(v.span());
    g.set_range(format!("{} – {end}  ({span})", t(v.from_ms)).into());
    g.set_axis_from(t(v.from_ms).into());
    g.set_axis_span(span.into());
    g.set_axis_to(end.into());
}

/// Görünüm aralığını sorgular (geçmiş + olaylar; olaylar bant için).
fn hist_query(ui: &MainWindow, offset: i64) {
    let now = now_ms();
    // Hazır aralıkta bitiş şimdiye kayar (sekmeye dönüşte güncel); özel aralık yerinde kalır
    let v = match HVIEW.get() {
        Some(v) if v.preset < 0 => v,
        Some(v) => histview::View::preset(v.preset, now, offset),
        None => histview::View::preset(0, now, offset),
    };
    HVIEW.set(Some(v));
    hist_labels(ui, v, offset);
    let g = ui.global::<Hist>();
    let sent = CLIENT.with_borrow(|c| {
        c.as_ref().is_some_and(|c| {
            c.send(&C2S::QueryHistory {
                from_ms: v.from_ms,
                to_ms: v.to_ms,
                points: histview::points(v.from_ms, v.to_ms, now, HIST_POINTS_MAX),
            }) && c.send(&C2S::QueryEvents {
                from_ms: v.from_ms,
                to_ms: v.to_ms,
            })
        })
    });
    if sent {
        HQ.with_borrow_mut(|h| {
            h.pending.push_back(false);
            h.pts.clear();
        });
        g.set_status(tr("Yükleniyor…", "Loading…").into());
    } else {
        g.set_status(tr("Tray'e bağlı değil", "Not connected to tray").into());
    }
}

/// Yanıt tamam: sıcaklık kovaları (tray'in dakikalık dosyası, ADR-0035) + çizim.
fn hist_finish(ui: &MainWindow, offset: i64) {
    HQ.with_borrow_mut(|h| {
        let to_ms = h.from_ms + h.step_ms * h.pts.len() as u64;
        let recs = lowmon_sensors::log::read(
            &lowmon_sensors::log::path(),
            (h.from_ms / 60_000) as u32,
            to_ms.div_ceil(60_000) as u32,
        )
        .unwrap_or_default();
        h.temps = temp_buckets(&recs, h.from_ms, h.step_ms, h.pts.len());
    });
    let empty = HQ.with_borrow(|h| h.pts.iter().all(Option::is_none));
    ui.global::<Hist>().set_status(
        if empty {
            tr("Bu aralıkta veri yok", "No data in this range")
        } else {
            ""
        }
        .into(),
    );
    hist_draw(ui, offset);
}

/// Ölçekler: (RAM MB, disk KB/s, ağ KB/s).
fn hist_scales(h: &HistRx) -> (f32, f32, f32) {
    let max = |f: &dyn Fn(&HistPoint) -> u32| h.pts.iter().flatten().map(f).max().unwrap_or(0);
    let ram = if h.ram_total_mb > 0 {
        h.ram_total_mb
    } else {
        max(&|p| p.ram_mb).max(1)
    };
    (
        ram as f32,
        nice_scale(max(&|p| p.disk_r_kbps.max(p.disk_w_kbps))) as f32,
        nice_scale(max(&|p| p.net_rx_kbps.max(p.net_tx_kbps))) as f32,
    )
}

/// 5 grafik (yuva 5–9) + alarm bantları + kart metinleri.
fn hist_draw(ui: &MainWindow, offset: i64) {
    let bands = HVIEW.get().map(hist_bands).unwrap_or_default();
    HQ.with_borrow(|h| {
        let n = h.pts.len();
        let (ram, disk, net) = hist_scales(h);
        let x = |i: usize| (i as f32 + 0.5) / n.max(1) as f32;
        let pt = |i: usize, v: Option<f32>| v.map(|v| (x(i), v));
        let p = |f: &dyn Fn(&HistPoint) -> f32| -> Vec<chart::Pt> {
            h.pts
                .iter()
                .enumerate()
                .map(|(i, q)| pt(i, q.as_ref().map(f)))
                .collect()
        };
        let t = |f: &dyn Fn(&lowmon_sensors::log::Rec) -> Option<f32>| -> Vec<chart::Pt> {
            h.temps
                .iter()
                .enumerate()
                .map(|(i, r)| pt(i, r.as_ref().and_then(f)))
                .collect()
        };
        // (yuva sırası, renk, dolgu, noktalar)
        let lines: Vec<(usize, usize, bool, Vec<chart::Pt>)> = vec![
            (0, 0, true, p(&|q| q.cpu_avg as f32 / 10_000.0)),
            (0, 1, false, p(&|q| q.cpu_max as f32 / 10_000.0)),
            (1, 0, true, t(&|r| r.gpu_pct.avg.map(|v| v / 100.0))),
            (1, 1, false, t(&|r| r.gpu_pct.max.map(|v| v / 100.0))),
            (2, 0, true, p(&|q| q.ram_mb as f32 / ram)),
            (3, 0, true, p(&|q| q.disk_r_kbps as f32 / disk)),
            (3, 1, false, p(&|q| q.disk_w_kbps as f32 / disk)),
            (4, 0, true, p(&|q| q.net_rx_kbps as f32 / net)),
            (4, 1, false, p(&|q| q.net_tx_kbps as f32 / net)),
            (0, 2, false, t(&|r| r.cpu.avg.map(|v| v / 100.0))), // °C, eksen 0..100
            (1, 2, false, t(&|r| r.gpu_c.avg.map(|v| v / 100.0))), // °C, eksen 0..100
            (3, 2, false, t(&|r| r.disk.avg.map(|v| v / 100.0))), // °C, eksen 0..100
        ];
        CHARTS.with_borrow_mut(|(slots, _)| {
            for s in &mut slots[HIST_SLOT0..HIST_END] {
                s.lines.clear();
                s.bands.clone_from(&bands);
            }
            for (k, color, fill, pts) in lines {
                if pts.iter().any(Option::is_some) {
                    slots[HIST_SLOT0 + k]
                        .lines
                        .push(chart::Line { pts, color, fill });
                }
            }
        });
    });
    let cursor = ui.global::<Hist>().get_cursor();
    hist_cards(ui, (cursor >= 0.0).then_some(cursor), offset);
    render_range(ui, HIST_SLOT0..HIST_END);
}

/// Alarm aralıkları (olay günlüğünden) görünüm içinde x0..x1.
fn hist_bands(v: histview::View) -> Vec<(f32, f32)> {
    let span = v.span().max(1) as f32;
    let now = now_ms();
    EVLOG.with_borrow(|l| {
        l.entries()
            .iter()
            .filter(|e| e.kind != 2)
            .filter_map(|e| {
                let st = e.start_ms.unwrap_or(v.from_ms);
                let en = e.end_ms.unwrap_or(now);
                (en > v.from_ms && st < v.to_ms).then(|| {
                    (
                        st.saturating_sub(v.from_ms) as f32 / span,
                        en.saturating_sub(v.from_ms) as f32 / span,
                    )
                })
            })
            .collect()
    })
}

/// Kart metinleri: imleç yoksa tüm aralık (ortalama / en yüksek), varsa imleçteki kova.
fn hist_cards(ui: &MainWindow, cursor: Option<f32>, offset: i64) {
    let g = ui.global::<Hist>();
    let cards = HQ.with_borrow(|h| {
        let n = h.pts.len();
        if n == 0 {
            return None;
        }
        let range = match cursor {
            Some(f) => {
                let i = ((f * n as f32) as usize).min(n - 1);
                let from = h.from_ms + h.step_ms * i as u64;
                let end = if h.step_ms < 60_000 { 19 } else { 16 };
                g.set_cursor_label(
                    format!(
                        "{}–{}",
                        &fmt_time(from, offset)[5..end],
                        &fmt_time(from + h.step_ms, offset)[11..end]
                    )
                    .into(),
                );
                i..i + 1
            }
            None => 0..n,
        };
        let pts = || h.pts[range.clone()].iter().flatten();
        let recs = || h.temps.get(range.clone()).into_iter().flatten().flatten();
        let avg = |it: &mut dyn Iterator<Item = f32>| {
            let (s, c) = it.fold((0.0, 0u32), |(s, c), v| (s + v, c + 1));
            (c > 0).then(|| s / c as f32)
        };
        let mx = |it: &mut dyn Iterator<Item = f32>| it.reduce(f32::max);
        let pct = |v: Option<f32>| v.map(|v| format!("{v:.0} %")).unwrap_or_default();
        let c = |v: Option<f32>| v.map(|v| format!("{v:.0} °C"));
        let (avg_s, max_s) = (tr("Ort.", "Avg"), tr("En yüksek", "Max"));
        let ln = |a: &str, v: String| if v.is_empty() { v } else { format!("{a} {v}") };
        let cpu_avg = avg(&mut pts().map(|p| p.cpu_avg as f32 / 100.0));
        let cpu_max = mx(&mut pts().map(|p| p.cpu_max as f32 / 100.0));
        let gpu_avg = avg(&mut recs().filter_map(|r| r.gpu_pct.avg));
        let gpu_max = mx(&mut recs().filter_map(|r| r.gpu_pct.max));
        let ram_avg = avg(&mut pts().map(|p| p.ram_mb as f32 / 1024.0));
        let ram_max = mx(&mut pts().map(|p| p.ram_mb as f32 / 1024.0));
        let rk = |v: Option<f32>| v.map(|v| rate(v as u32)).unwrap_or_default();
        let dr = avg(&mut pts().map(|p| p.disk_r_kbps as f32));
        let dw = avg(&mut pts().map(|p| p.disk_w_kbps as f32));
        let rx = avg(&mut pts().map(|p| p.net_rx_kbps as f32));
        let tx = avg(&mut pts().map(|p| p.net_tx_kbps as f32));
        let sum = |a: Option<f32>, b: Option<f32>| a.zip(b).map(|(a, b)| a + b);
        let cpu_c = avg(&mut recs().filter_map(|r| r.cpu.avg));
        let gpu_c = avg(&mut recs().filter_map(|r| r.gpu_c.avg));
        let disk_c = avg(&mut recs().filter_map(|r| r.disk.avg));
        let (_, disk, net) = hist_scales(h);
        let gb = |v: Option<f32>| v.map(|v| format!("{v:.1} GB")).unwrap_or_default();
        Some([
            MetricData {
                label: "CPU".into(),
                value: pct(cpu_avg).into(),
                temp: c(cpu_c).unwrap_or_default().into(),
                l0: ln(avg_s, pct(cpu_avg)).into(),
                l1: ln(max_s, pct(cpu_max)).into(),
                ..Default::default()
            },
            MetricData {
                label: "GPU".into(),
                value: pct(gpu_avg).into(),
                temp: c(gpu_c).unwrap_or_default().into(),
                l0: ln(avg_s, pct(gpu_avg)).into(),
                l1: ln(max_s, pct(gpu_max)).into(),
                ..Default::default()
            },
            MetricData {
                label: tr("Bellek", "Memory").into(),
                value: gb(ram_avg).into(),
                l0: ln(max_s, gb(ram_max)).into(),
                scale: format!("{:.0} GB", hist_scales(h).0 / 1024.0).into(),
                ..Default::default()
            },
            MetricData {
                label: tr("Disk", "Disk").into(),
                value: rk(sum(dr, dw)).into(),
                temp: c(disk_c).unwrap_or_default().into(),
                l0: ln(tr("Okuma", "Read"), rk(dr)).into(),
                l1: ln(tr("Yazma", "Write"), rk(dw)).into(),
                scale: rate(disk as u32).into(),
                ..Default::default()
            },
            MetricData {
                label: tr("Ağ", "Network").into(),
                value: rk(sum(rx, tx)).into(),
                l0: ln("↓", rk(rx)).into(),
                l1: ln("↑", rk(tx)).into(),
                scale: rate(net as u32).into(),
                ..Default::default()
            },
        ])
    });
    let model = g.get_cards();
    for (i, mut card) in cards.into_iter().flatten().enumerate() {
        if cursor.is_some() {
            let join = |v: &[&slint::SharedString], sep| {
                let v: Vec<&str> = v
                    .iter()
                    .map(|s| s.as_str())
                    .filter(|s| !s.is_empty())
                    .collect();
                v.join(sep)
            };
            let series: slint::SharedString = join(&[&card.l0, &card.l1, &card.l2], "  ").into();
            card.tip = join(&[&g.get_cursor_label(), &series, &card.temp], "\n").into();
        }
        if model.row_data(i).as_ref() != Some(&card) {
            model.set_row_data(i, card);
        }
    }
}

fn unix_now() -> i64 {
    (now_ms() / 1000) as i64
}

/// AI bandı (ADR-0032); `None` = tray'de veri yok → band gizli.
fn show_ai(ui: &MainWindow, a: Option<&AiUsage>, now: i64) {
    let Some(a) = a else {
        ui.set_ai_state(2);
        return;
    };
    ui.set_ai_state(1);
    // 3 = soluk (eski veri), aksi halde tray'in seviyesi
    let level = |w: &Option<AiWindow>| {
        if a.stale {
            3
        } else {
            w.map_or(0, |w| w.level.min(2) as i32)
        }
    };
    let eta = |session: bool, w: &Option<AiWindow>| match w {
        Some(w) if !a.stale => {
            aitab::eta_text(session, w.pct as f64 / 10.0, w.resets_at as i64, now)
        }
        _ => String::new(),
    };
    ui.set_ai_session(
        (ai_line(tr("Oturum", "Session"), &a.session, now) + &eta(true, &a.session)).into(),
    );
    ui.set_ai_week((ai_line(tr("Hafta", "Week"), &a.week, now) + &eta(false, &a.week)).into());
    ui.set_ai_rate(aitab::live_rate(now, local_offset_s()).into());
    ui.set_ai_session_level(level(&a.session));
    ui.set_ai_week_level(level(&a.week));
    let note = if !a.error.is_empty() {
        a.error.clone()
    } else if a.stale {
        format!(
            "{} · {} {}",
            tr("eski", "stale"),
            (now - a.fetched_at as i64).max(0) / 60,
            tr("dk önce", "min ago")
        )
    } else {
        a.source.clone()
    };
    ui.set_ai_note(note.into());
}

/// "Oturum %33 · 4s16dk" (taskbar ile aynı biçim).
fn ai_line(label: &str, w: &Option<AiWindow>, now: i64) -> String {
    use lowmon_ai::text::{lang, pct, remaining};
    match w {
        None => format!("{label} —"),
        Some(w) => {
            let left = if w.resets_at == 0 {
                "—".into()
            } else {
                remaining(lang(), w.resets_at as i64 - now)
            };
            format!("{label} {} · {left}", pct(lang(), w.pct as f64 / 10.0))
        }
    }
}

fn show_metrics(ui: &MainWindow, m: &Metrics, offset: i64) {
    ui.set_lm_state(1);
    HQ.with(|h| h.borrow_mut().ram_total_mb = m.ram_total_mb);
    LAST_M.set((m.cores.len(), m.ram_total_mb));
    if FILL_DUE.replace(false) {
        live_fill();
        // Servis son ≤ 60 örneği henüz diske yazmamıştır: kalan boşluk bir dakika sonra dolar
        FILL_TIMER.with(|t| {
            t.start(
                slint::TimerMode::SingleShot,
                std::time::Duration::from_secs(65),
                live_fill,
            )
        });
    }
    graphs(ui, m, now_ms() / 1000);
    if ui.get_tab() == 0 {
        live_cards(ui, offset);
    }
}

/// Canlı'nın 5 dakikasını servis kaydından ister (tek sorgu, 1 s'lik kovalar).
fn live_fill() {
    let to_ms = now_ms();
    let sent = CLIENT.with_borrow(|c| {
        c.as_ref().is_some_and(|c| {
            c.send(&C2S::QueryHistory {
                from_ms: to_ms - history::WINDOW_S * 1000,
                to_ms,
                points: history::WINDOW_S as u16,
            })
        })
    });
    if sent {
        HQ.with_borrow_mut(|h| h.pending.push_back(true));
    }
}

/// Dolgu yanıtı tamam: sıcaklık / GPU tray'in dakikalık dosyasından eklenir; çizim sonraki metrikte (≤ 1 s).
fn live_filled() {
    let mut v = HQ.with_borrow_mut(|h| std::mem::take(&mut h.fill));
    v.retain(|s| s.ts_s != 0);
    let (Some(a), Some(b)) = (v.first(), v.last()) else {
        return;
    };
    let recs = lowmon_sensors::log::read(
        &lowmon_sensors::log::path(),
        (a.ts_s / 60) as u32,
        (b.ts_s / 60) as u32 + 1,
    )
    .unwrap_or_default();
    for s in &mut v {
        let min = (s.ts_s / 60) as u32;
        if let Ok(i) = recs.binary_search_by_key(&min, |r| r.ts_min) {
            let r = &recs[i];
            let t = |a: lowmon_sensors::log::Agg| a.avg.map(|v| v.round() as i16);
            (s.cpu_c, s.gpu_c, s.disk_c) = (t(r.cpu), t(r.gpu_c), t(r.disk));
            s.gpu_pct = r.gpu_pct.avg.map(|v| v.round() as u8);
        }
    }
    HIST.with(|h| h.borrow_mut().0.merge(v));
}

/// Canlı kartları: 0 CPU, 1 GPU, 2 RAM, 3 disk, 4 ağ (Geçmiş'in ilk 5 kartıyla aynı sıra).
const LIVE_SLOTS: usize = 5;

/// Örneği geçmişe ekler, Canlı görünürse 5 grafiği günceller (Metrics başına bir kez, ≈ 1 Hz).
fn graphs(ui: &MainWindow, m: &Metrics, now_s: u64) {
    let sens = LAST_SENS.get().unwrap_or_default();
    HIST.with_borrow_mut(|(h, _)| {
        h.push(Sample {
            ts_s: now_s,
            cpu: m.cpu,
            ram: m.ram_used_mb as f32 / m.ram_total_mb.max(1) as f32,
            dr: m.disk_r_kbps,
            dw: m.disk_w_kbps,
            rx: m.net_rx_kbps,
            tx: m.net_tx_kbps,
            cpu_c: sens.cpu_c,
            gpu_pct: sens.gpu_pct,
            gpu_c: sens.gpu_c,
            disk_c: sens.disk_c,
        })
    });
    if ui.get_tab() == 0 {
        live_lines(now_s);
        render_range(ui, 0..LIVE_SLOTS);
    }
    bump_hover(ui);
}

/// Geçmişten 5 Canlı grafiğinin çizgileri.
fn live_lines(now_s: u64) {
    HIST.with_borrow(|(h, _)| {
        let (disk, net) = live_scales(h);
        type F = fn(&Sample, f32) -> Option<f32>;
        // (yuva, seri rengi, dolgu, değer); `f32` = yuvanın ölçeği. Renk 2 = sıcaklık, ekseni 0..100 °C
        let lines: [(usize, usize, bool, F, f32); 10] = [
            (0, 0, true, |s, _| Some(s.cpu as f32 / 10_000.0), 1.0),
            (0, 2, false, |s, _| s.cpu_c.map(|t| t as f32 / 100.0), 1.0),
            (1, 0, true, |s, _| s.gpu_pct.map(|p| p as f32 / 100.0), 1.0),
            (1, 2, false, |s, _| s.gpu_c.map(|t| t as f32 / 100.0), 1.0),
            (2, 0, true, |s, _| Some(s.ram), 1.0),
            (3, 0, true, |s, k| Some(s.dr as f32 / k), disk),
            (3, 1, false, |s, k| Some(s.dw as f32 / k), disk),
            (3, 2, false, |s, _| s.disk_c.map(|t| t as f32 / 100.0), 1.0),
            (4, 0, true, |s, k| Some(s.rx as f32 / k), net),
            (4, 1, false, |s, k| Some(s.tx as f32 / k), net),
        ];
        CHARTS.with_borrow_mut(|(slots, _)| {
            for s in &mut slots[..LIVE_SLOTS] {
                s.lines.clear();
            }
            for (slot, color, fill, f, k) in lines {
                let mut pts = Vec::new();
                h.points(now_s, |s| f(s, k), &mut pts);
                if pts.iter().any(Option::is_some) {
                    slots[slot].lines.push(chart::Line { pts, color, fill });
                }
            }
        });
    });
}

/// Disk ve ağ ölçeği (KB/s): iki çizgi ortak ölçekte, penceredeki en büyük, 1-2-5 yuvarlama.
fn live_scales(h: &History) -> (f32, f32) {
    let now_s = h.iter().last().map_or(0, |s| s.ts_s);
    (
        nice_scale(h.max(now_s, |s| s.dr.max(s.dw))) as f32,
        nice_scale(h.max(now_s, |s| s.rx.max(s.tx))) as f32,
    )
}

/// Canlı kart metinleri: imleç yoksa son örnek, varsa tüm kartlarda imleçteki an (boşlukta "—").
fn live_cards(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Live>();
    let cursor = g.get_cursor();
    let (s, disk, net) = HIST.with_borrow(|(h, _)| {
        let s = if cursor >= 0.0 {
            h.at(cursor)
        } else {
            h.iter().last()
        };
        let (disk, net) = live_scales(h);
        (s.copied(), disk, net)
    });
    let (cores, ram_mb) = LAST_M.get();
    let pct = |v: f32| format!("{:.0} %", v * 100.0);
    let c = |t: Option<i16>| t.map(|t| format!("{t} °C")).unwrap_or_default();
    let gb = |mb: f32| format!("{:.1}", mb / 1024.0);
    let card = |label: &str, value: String| MetricData {
        label: label.into(),
        value: value.into(),
        ..Default::default()
    };
    let (mem, dsk, nt) = (
        tr("Bellek", "Memory"),
        tr("Disk", "Disk"),
        tr("Ağ", "Network"),
    );
    let mut cards = match s {
        None => ["CPU", "GPU", mem, dsk, nt].map(|l| card(l, String::new())),
        Some(s) => [
            MetricData {
                temp: c(s.cpu_c).into(),
                l0: format!("{cores} {}", tr("çekirdek", "cores")).into(),
                ..card("CPU", pct(s.cpu as f32 / 10_000.0))
            },
            MetricData {
                temp: c(s.gpu_c).into(),
                ..card(
                    "GPU",
                    s.gpu_pct.map(|p| format!("{p} %")).unwrap_or_default(),
                )
            },
            MetricData {
                l0: format!("{} / {} GB", gb(s.ram * ram_mb as f32), gb(ram_mb as f32)).into(),
                ..card(mem, pct(s.ram))
            },
            MetricData {
                temp: c(s.disk_c).into(),
                l0: format!("{} {}", tr("Okuma", "Read"), rate(s.dr)).into(),
                l1: format!("{} {}", tr("Yazma", "Write"), rate(s.dw)).into(),
                ..card(dsk, rate(s.dr.saturating_add(s.dw)))
            },
            MetricData {
                l0: format!("↓ {}", rate(s.rx)).into(),
                l1: format!("↑ {}", rate(s.tx)).into(),
                ..card(nt, rate(s.rx.saturating_add(s.tx)))
            },
        ],
    };
    cards[3].scale = rate(disk as u32).into();
    cards[4].scale = rate(net as u32).into();
    if cursor >= 0.0
        && let Some(s) = s
    {
        let time = fmt_time(s.ts_s * 1000, offset);
        for k in &mut cards {
            // İki serili kartta (disk, ağ) ayrı değerler, diğerlerinde ana değer
            let v = if k.l1.is_empty() {
                k.value.to_string()
            } else {
                format!("{}  {}", k.l0, k.l1)
            };
            k.tip = [&time[11..], &v, &k.temp]
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
                .into();
        }
    }
    let model = g.get_cards();
    for (i, card) in cards.into_iter().enumerate() {
        // Yerinde güncelleme: satır değişmediyse yeniden çizim yok (ADR-0054 §4)
        if model.row_data(i).as_ref() != Some(&card) {
            model.set_row_data(i, card);
        }
    }
}

/// Grafik yuvalarını kurar: görüntü modeli, kart modeli, boyut / tema kancaları.
fn charts_init(ui: &MainWindow) {
    let img = Rc::new(VecModel::from(vec![slint::Image::default(); SLOTS]));
    ui.global::<Charts>().set_img(ModelRc::from(img));
    let cards = Rc::new(VecModel::from(vec![MetricData::default(); LIVE_SLOTS]));
    ui.global::<Live>().set_cards(ModelRc::from(cards));
    let w = ui.as_weak();
    ui.global::<Charts>().on_resize(move |slot, width, height| {
        let Some(ui) = w.upgrade() else { return };
        let size = (width.max(0) as u32, height.max(0) as u32);
        let changed = CHARTS.with_borrow_mut(|(slots, _)| {
            slots
                .get_mut(slot as usize)
                .is_some_and(|s| std::mem::replace(&mut s.size, size) != size)
        });
        if changed {
            render_slot(&ui, slot as usize);
        }
    });
    let w = ui.as_weak();
    ui.global::<Charts>().on_restyle(move || {
        if let Some(ui) = w.upgrade() {
            restyle(&ui);
            render_range(&ui, 0..SLOTS);
        }
    });
    restyle(ui);
}

/// Seri renkleri temadan (lejantla aynı renk).
fn restyle(ui: &MainWindow) {
    let t = ui.global::<Theme>();
    let rgba = |c: slint::Color| [c.red(), c.green(), c.blue(), c.alpha()];
    let style = chart::Style {
        grid: if t.get_dark() {
            [255, 255, 255, 22]
        } else {
            [0, 0, 0, 20]
        },
        band: rgba(t.get_warn().with_alpha(0.15)),
        series: [
            rgba(t.get_series0().color()),
            rgba(t.get_series1()),
            rgba(t.get_series2()),
        ],
    };
    CHARTS.with_borrow_mut(|(_, s)| *s = style);
}

fn render_slot(ui: &MainWindow, i: usize) {
    let img = CHARTS.with_borrow(|(slots, style)| slots.get(i).map(|s| chart::render(s, style)));
    if let Some(img) = img {
        ui.global::<Charts>().get_img().set_row_data(i, img);
    }
}

/// Görünmeyen sekmelerin grafik tamponlarını bırakır (bellek); dönüşte yeniden çizilir.
fn drop_hidden(ui: &MainWindow, tab: i32) {
    let keep = match tab {
        0 => 0..LIVE_SLOTS,
        2 => HIST_SLOT0..HIST_END,
        3 => PROC_SLOT..AI_SLOT,
        4 => AI_SLOT..SLOTS,
        _ => 0..0,
    };
    let img = ui.global::<Charts>().get_img();
    for i in (0..SLOTS).filter(|i| !keep.contains(i)) {
        img.set_row_data(i, slint::Image::default());
    }
}

fn render_range(ui: &MainWindow, r: std::ops::Range<usize>) {
    for i in r {
        render_slot(ui, i);
    }
}

/// Formu dosyalardan doldurur; `note` başarı iletisi (okuma hatası varsa o gösterilir).
fn settings_load(ui: &MainWindow, note: Option<String>) {
    let (f, errs) = settings::load();
    ST_BASE.with(|b| *b.borrow_mut() = f.clone());
    ui.set_st(f);
    ui.set_st_dirty(false);
    ui.set_st_invalid("".into());
    ui.set_st_error(!errs.is_empty());
    ui.set_st_status(
        if errs.is_empty() {
            note.unwrap_or_default()
        } else {
            errs.join(" · ")
        }
        .into(),
    );
}

/// Formda kaydedilmemiş değişiklik yok.
fn settings_clean(ui: &MainWindow) -> bool {
    ST_BASE.with_borrow(|b| *b == ui.get_st())
}

/// Form değişti: kaydedilmemiş / geçersiz göstergesi.
fn settings_edited(ui: &MainWindow) {
    let dirty = !settings_clean(ui);
    let invalid = if dirty {
        ui.set_st_error(false); // önceki kayıt hatası eskidi
        ST_BASE
            .with_borrow(|b| settings::diff(b, &ui.get_st()).err())
            .unwrap_or_default()
    } else {
        String::new()
    };
    ui.set_st_dirty(dirty);
    ui.set_st_invalid(invalid.into());
}

/// Tray durumu → form (ADR-0055). `None` = tray kapalı.
fn tray_state(m: Option<&std::collections::HashMap<String, String>>) -> TrayState {
    let Some(m) = m else {
        return TrayState {
            vol_enabled: -1,
            ..Default::default()
        };
    };
    let s = |k: &str| -> slint::SharedString { m.get(k).map_or("", |v| v).into() };
    let b = |k: &str| m.get(k).is_some_and(|v| v == "1");
    let list = |k: &str| -> ModelRc<bool> {
        let v: Vec<bool> = m
            .get(k)
            .map(|v| v.split(',').map(|x| x == "1").collect())
            .unwrap_or_default();
        ModelRc::new(VecModel::from(v))
    };
    let names: Vec<slint::SharedString> = lowmon_taskbar::Provider::ALL
        .iter()
        .map(|p| p.name().into())
        .collect();
    TrayState {
        running: true,
        autostart: b("autostart"),
        balloons: b("balloons"),
        mute: b("mute"),
        update: s("update"),
        update_busy: b("update_busy"),
        update_avail: b("update_avail"),
        update_check: b("update_check"),
        no_phone: b("no_phone"),
        no_ai: b("no_ai"),
        phone: s("phone"),
        phone_listening: b("phone_listening"),
        lan: b("lan"),
        ai_status: s("ai_status"),
        ag_status: s("ag_status"),
        ai_hint: s("ai_hint"),
        ai_side: b("ai_view_side"),
        prov_names: ModelRc::new(VecModel::from(names)),
        providers: list("ai_providers"),
        ai_key: b("ai_key"),
        ai_hooks: b("ai_hooks"),
        ag_hooks: b("ag_hooks"),
        vol_status: s("vol_status"),
        vol_enabled: m
            .get("vol_enabled")
            .and_then(|v| v.parse().ok())
            .unwrap_or(-1),
        cells: list("cells"),
    }
}

/// Tray durumunu arka planda ister; güncelleme sürerken saniyede bir yineler (yeni istek eskisini bitirir).
/// `reload`: komut ayar dosyasını değiştirmiş olabilir (LAN → `bind`); form temizse yeniden okunur.
fn tray_refresh(ui: &MainWindow, delay_ms: u64, reload: bool) {
    #[cfg(windows)]
    {
        use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
        static GEN: AtomicU32 = AtomicU32::new(0);
        let mine = GEN.fetch_add(1, Relaxed) + 1;
        let w = ui.as_weak();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            let mut reload = reload;
            loop {
                let m = win::tray_status();
                let busy = m
                    .as_ref()
                    .is_some_and(|m| m.get("update_busy").is_some_and(|v| v == "1"));
                let first = std::mem::take(&mut reload);
                let r = w.upgrade_in_event_loop(move |ui| {
                    ui.set_tray(tray_state(m.as_ref()));
                    if first && settings_clean(&ui) {
                        settings_load(&ui, None);
                    }
                });
                if r.is_err() || !busy {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
                if GEN.load(Relaxed) != mine {
                    return;
                }
            }
        });
    }
    #[cfg(not(windows))]
    let _ = (ui, delay_ms, reload);
}

/// Servis config.toml → form. Okunamazsa kayıt kapalı (`SVC_BASE = None`).
fn svc_load(ui: &MainWindow, note: Option<String>) {
    match settings::svc_load(&settings::svc_config_path()) {
        Ok(f) => {
            SVC_BASE.with(|b| *b.borrow_mut() = Some(f.clone()));
            ui.set_svc(f);
            ui.set_svc_error(false);
            ui.set_svc_status(note.unwrap_or_default().into());
        }
        Err(e) => {
            SVC_BASE.with(|b| *b.borrow_mut() = None);
            ui.set_svc_error(true);
            ui.set_svc_status(format!("config.toml: {e}").into());
        }
    }
}

fn svc_init(ui: &MainWindow) {
    let w = ui.as_weak();
    ui.on_svc_load(move || {
        if let Some(ui) = w.upgrade() {
            svc_load(&ui, None);
        }
    });
    let w = ui.as_weak();
    ui.on_svc_save(move || {
        let Some(ui) = w.upgrade() else { return };
        let Some(old) = SVC_BASE.with(|b| b.borrow().clone()) else {
            return svc_load(&ui, None);
        };
        match settings::svc_save(&settings::svc_config_path(), &old, &ui.get_svc()) {
            Ok(false) => {
                ui.set_svc_error(false);
                ui.set_svc_status(tr("Değişiklik yok", "No changes").into());
            }
            Ok(true) => {
                svc_load(&ui, Some(tr("Kaydedildi; servis yeniden yükleniyor…", "Saved; reloading service…").into()));
                #[cfg(windows)]
                {
                    let w = ui.as_weak();
                    std::thread::spawn(move || {
                        let r = win::reload_service();
                        let _ = w.upgrade_in_event_loop(move |ui| {
                            ui.set_svc_error(r.is_err());
                            ui.set_svc_status(match r {
                                Ok(()) => tr("Kaydedildi, servis yeniden yükledi", "Saved, service reloaded").into(),
                                Err(e) => format!(
                                    "{} ({e})",
                                    tr("Kaydedildi ama servis yeniden yüklemedi; servis yeniden başlayınca okunur", "Saved but service did not reload; read on service restart")
                                )
                                .into(),
                            });
                        });
                    });
                }
            }
            Err(e) => {
                ui.set_svc_error(true);
                ui.set_svc_status(e.into());
            }
        }
    });
    svc_load(ui, None);
}

fn settings_init(ui: &MainWindow) {
    ui.set_tray(tray_state(None));
    let w = ui.as_weak();
    ui.on_st_edited(move || {
        w.upgrade().inspect(settings_edited);
    });
    let w = ui.as_weak();
    ui.on_tray_cmd(move |id| {
        let Some(ui) = w.upgrade() else { return };
        #[cfg(windows)]
        win::tray_cmd(id as usize);
        #[cfg(not(windows))]
        let _ = id;
        tray_refresh(&ui, 500, true); // komut kuyrukta: tray işledikten sonra sor
    });
    let w = ui.as_weak();
    ui.on_service_elevate(move || {
        #[cfg(windows)]
        {
            let w = w.clone();
            std::thread::spawn(move || {
                let code = win::service_settings_elevated();
                if code == procs::exit::OK || code == procs::exit::CANCELLED {
                    return;
                }
                let _ = w.upgrade_in_event_loop(move |ui| {
                    ui.set_st_error(true);
                    ui.set_st_status(
                        format!(
                            "{} ({code})",
                            tr(
                                "Yükseltilmiş kopya açılamadı",
                                "Could not start elevated copy"
                            )
                        )
                        .into(),
                    );
                });
            });
        }
        #[cfg(not(windows))]
        let _ = &w;
    });
    let w = ui.as_weak();
    ui.on_settings_load(move || {
        if let Some(ui) = w.upgrade() {
            settings_load(&ui, None);
        }
    });
    let w = ui.as_weak();
    ui.on_settings_save(move || {
        let Some(ui) = w.upgrade() else { return };
        let old = ST_BASE.with(|b| b.borrow().clone());
        let new = ui.get_st();
        match settings::save(&old, &new) {
            Ok(written) if written == [false; 3] => {
                ui.set_st_error(false);
                ui.set_st_status(tr("Değişiklik yok", "No changes").into());
            }
            Ok(written) => {
                if written[0] && old.lang != new.lang {
                    let l = if new.lang == 1 {
                        lowmon_ai::text::Lang::En
                    } else {
                        lowmon_ai::text::Lang::Tr
                    };
                    lowmon_ai::text::set_lang(l);
                    ui.global::<Lang>().set_english(new.lang == 1);
                }
                let bits = (written[0] || written[1]) as usize | (written[2] as usize) << 1;
                #[cfg(windows)]
                let sent = bits == 0 || win::tray_reload(bits);
                #[cfg(not(windows))]
                let sent = bits == 0;
                let note = if sent {
                    tr("Kaydedildi, tray'e bildirildi", "Saved, tray notified")
                } else {
                    tr(
                        "Kaydedildi (tray kapalı: açılışta okunur)",
                        "Saved (tray not running: read on start)",
                    )
                };
                settings_load(&ui, Some(note.into()));
                tray_refresh(&ui, 500, false);
            }
            Err(e) => {
                ui.set_st_error(true);
                ui.set_st_status(e.into());
            }
        }
    });
}

fn bump_hover(ui: &MainWindow) {
    let g = ui.global::<Hover>();
    g.set_rev(g.get_rev().wrapping_add(1));
}

/// Grafik hover kutucuğu (`Chart.kind`): 20 AI limit grafiği. Canlı / Geçmiş kartları `MetricData.tip` kullanır.
fn hover_text(kind: i32, frac: f32, offset: i64) -> String {
    match kind {
        20 => aitab::hover_text(frac, offset),
        _ => String::new(),
    }
}

fn clear_graphs(ui: &MainWindow) {
    HIST.with(|h| h.borrow_mut().0.clear());
    CHARTS
        .with_borrow_mut(|(slots, _)| slots[..LIVE_SLOTS].iter_mut().for_each(|s| s.lines.clear()));
    render_range(ui, 0..LIVE_SLOTS);
}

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
mod tests {
    use super::*;

    /// Dil süreç genelinde: dile bağlı testler paralel koşarken birbirinin dilini değiştirmesin.
    fn with_lang(l: lowmon_ai::text::Lang) -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        lowmon_ai::text::set_lang(l);
        g
    }

    /// Penceresiz arayüz: yazılım çizici + gerçek fare olayları. `LOWMON_SHOTS=<klasör>` ise PPM yazar.
    #[cfg(windows)]
    struct Headless(Rc<slint::platform::software_renderer::MinimalSoftwareWindow>);

    #[cfg(windows)]
    impl Headless {
        const W: u32 = 1100;
        const H: u32 = 700;

        fn new() -> (Self, MainWindow) {
            use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
            struct P(Rc<MinimalSoftwareWindow>);
            impl slint::platform::Platform for P {
                fn create_window_adapter(
                    &self,
                ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError>
                {
                    Ok(self.0.clone())
                }
            }
            let win = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
            slint::platform::set_platform(Box::new(P(win.clone()))).unwrap();
            let ui = MainWindow::new().unwrap();
            charts_init(&ui);
            hist_init(&ui, 0);
            procs_init(&ui, 0);
            ui.show().unwrap();
            win.set_size(slint::PhysicalSize::new(Self::W, Self::H));
            (Self(win), ui)
        }

        fn draw(&self, name: &str) {
            let mut buf = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(Self::W, Self::H);
            // Yerleşim → grafik boyutu → yeniden çizim: birkaç tur
            for _ in 0..4 {
                std::thread::sleep(std::time::Duration::from_millis(60));
                slint::platform::update_timers_and_animations();
                self.0.request_redraw();
                self.0.draw_if_needed(|r| {
                    r.render(buf.make_mut_slice(), Self::W as usize);
                });
            }
            if let Some(d) = std::env::var_os("LOWMON_SHOTS") {
                let mut f = format!("P6 {} {} 255\n", Self::W, Self::H).into_bytes();
                f.extend(buf.as_slice().iter().flat_map(|p| [p.r, p.g, p.b]));
                std::fs::write(std::path::Path::new(&d).join(format!("{name}.ppm")), f).unwrap();
            }
        }

        fn mv(&self, x: f32, y: f32) {
            let position = slint::LogicalPosition::new(x, y);
            self.0
                .dispatch_event(slint::platform::WindowEvent::PointerMoved { position });
        }

        fn click(&self, x: f32, y: f32) {
            use slint::platform::{PointerEventButton::Left as button, WindowEvent as E};
            let position = slint::LogicalPosition::new(x, y);
            self.mv(x, y);
            self.0
                .dispatch_event(E::PointerPressed { position, button });
            // Kaydırılabilir listede basış kısa süre bekletilir
            std::thread::sleep(std::time::Duration::from_millis(150));
            slint::platform::update_timers_and_animations();
            self.0
                .dispatch_event(E::PointerReleased { position, button });
        }
    }

    /// Bir grafikte gezerken tüm kartların kutucuğunda o anın değeri, sıcaklıklı kartta sıcaklık da yazar.
    #[cfg(windows)]
    #[test]
    fn shared_cursor_tips() {
        use lowmon_sensors::log::{Agg, Rec};
        let (h, ui) = Headless::new();
        let now = now_ms();
        let wave = |i: u64, a: f32, b: f32| a + b * (i as f32 / 17.0).sin();
        let agg = |v: f32| Agg {
            avg: Some(v),
            max: Some(v),
        };
        LAST_M.set((16, 32_768));
        HIST.with_borrow_mut(|(hist, _)| {
            hist.merge((0..300).map(|i| Sample {
                ts_s: now / 1000 - 300 + i,
                cpu: wave(i, 3000.0, 1500.0) as u16,
                ram: 0.6,
                dr: 900,
                dw: 400,
                rx: 300,
                tx: 50,
                cpu_c: Some(wave(i, 60.0, 8.0) as i16),
                gpu_pct: Some(20),
                gpu_c: Some(48),
                disk_c: Some(41),
            }))
        });
        graphs(&ui, &Metrics::default(), now / 1000);
        live_cards(&ui, 0);
        h.draw("live-0");
        h.mv(300.0, 280.0);
        h.draw("live-1-cursor");
        let check = |cards: ModelRc<MetricData>| {
            let t: Vec<String> = cards.iter().map(|c| c.tip.to_string()).collect();
            assert_eq!(t.len(), 5);
            assert!(t.iter().all(|t| !t.is_empty()), "{t:?}");
            for i in [0, 1, 3] {
                assert!(t[i].contains("°C"), "{i}: {t:?}");
            }
        };
        check(ui.global::<Live>().get_cards());

        let v = histview::View {
            from_ms: now - 500 * 60_000,
            to_ms: now,
            preset: -1,
        };
        HVIEW.set(Some(v));
        HQ.with_borrow_mut(|q| {
            (q.from_ms, q.step_ms, q.ram_total_mb) = (v.from_ms, 60_000, 32_768);
            q.pts = (0..500)
                .map(|i| {
                    Some(HistPoint {
                        cpu_avg: wave(i, 3000.0, 1500.0) as u16,
                        cpu_max: 6000,
                        ram_mb: 18_000,
                        disk_r_kbps: 900,
                        disk_w_kbps: 400,
                        net_rx_kbps: 300,
                        net_tx_kbps: 50,
                    })
                })
                .collect();
            q.temps = (0..500)
                .map(|i| {
                    Some(Rec {
                        ts_min: (v.from_ms / 60_000 + i) as u32,
                        cpu: agg(wave(i, 60.0, 8.0)),
                        gpu_pct: agg(20.0),
                        gpu_c: agg(48.0),
                        disk: agg(41.0),
                    })
                })
                .collect();
        });
        h.mv(-1.0, -1.0);
        ui.set_tab(2);
        h.draw("hist-0");
        hist_labels(&ui, v, 0);
        hist_draw(&ui, 0);
        h.draw("hist-1");
        h.mv(300.0, 300.0);
        h.draw("hist-2-cursor");
        check(ui.global::<Hist>().get_cards());
        assert_ne!(ui.global::<Hist>().get_axis_span(), "");
    }

    /// Kurulmamış bölüm gri ve tıklanamaz; kuruluyken aynı tık komutu gönderir (ADR-0058).
    #[cfg(windows)]
    #[test]
    fn missing_section_is_passive() {
        let (h, ui) = Headless::new();
        let sent = Rc::new(std::cell::Cell::new(0));
        let n = sent.clone();
        ui.on_tray_cmd(move |id| {
            assert_eq!(id, 34);
            n.set(n.get() + 1);
        });
        let mut st = tray_state(Some(&Default::default()));
        ui.set_settings_cat(3);
        ui.set_tab(5);
        for (missing, y) in [(false, 187.0), (true, 235.0)] {
            (st.no_phone, st.no_ai) = (missing, missing);
            ui.set_tray(st.clone());
            h.mv(-1.0, -1.0);
            h.draw(&format!("phone-missing-{missing}"));
            h.click(1023.0, y);
            h.draw("phone-click");
            assert_eq!(sent.get(), 1, "missing={missing}");
        }
        ui.set_tab(4);
        h.draw("ai-missing");
    }

    /// Grup başlığındaki düğme fare üstündeyken kaybolmaz; iki tık gruptaki tüm süreçleri kapatır.
    #[cfg(windows)]
    #[test]
    fn group_end_by_mouse() {
        const NAME: &str = "lowmon-endtest.exe";
        let dir = std::env::temp_dir().join(format!("lowmon-endtest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(NAME);
        std::fs::copy(r"C:\Windows\System32\ping.exe", &exe).unwrap();
        let mut kids: Vec<_> = (0..3)
            .map(|_| {
                std::process::Command::new(&exe)
                    .args(["-n", "60", "127.0.0.1"])
                    .stdout(std::process::Stdio::null())
                    .spawn()
                    .unwrap()
            })
            .collect();
        let (h, ui) = Headless::new();
        ui.global::<Procs>().invoke_filter_changed(NAME.into());
        ui.set_tab(3);
        ui.invoke_tab_changed(3);
        h.draw("procs-0");
        let (x, y) = (1046.0, 172.0);
        h.mv(600.0, y);
        h.draw("procs-1-hover");
        h.mv(x, y);
        h.draw("procs-2-button");
        // Bilgi düğmesi (ilk üye): ayrıntı paneli açılır, yeniden kapanır
        h.click(x - 36.0, y + 36.0);
        h.draw("procs-2b-detail");
        let detail = ui.global::<Procs>().get_detail().name;
        ui.global::<Procs>().invoke_close();
        h.click(x, y);
        h.draw("procs-3-confirm");
        let armed = ui.global::<Procs>().get_confirm();
        h.click(x - 20.0, y);
        h.draw("procs-4-ended");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let left = kids
            .iter_mut()
            .map(|k| matches!(k.try_wait(), Ok(None)))
            .filter(|alive| *alive)
            .count();
        for k in &mut kids {
            let _ = k.kill();
            let _ = k.wait();
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(detail, NAME);
        assert!(armed, "ilk tık onay istemedi");
        assert_eq!(left, 0, "kapanmayan süreç");
    }

    #[test]
    fn event_desc_maps_system_and_alarm() {
        let ev = |kind, name: &str, value| EventItem {
            ts_ms: 0,
            kind,
            name: name.into(),
            value,
        };
        let _l = with_lang(lowmon_ai::text::Lang::En);
        assert_eq!(event_desc(&ev(2, "control_reload", 1)), "Settings reloaded");
        assert!(event_desc(&ev(2, "control_reload", 0)).contains("failed"));
        assert_eq!(event_desc(&ev(2, "bilinmeyen", 0)), "");
        assert_eq!(
            event_desc(&ev(0, "cpu_high", 9500)),
            "CPU usage crossed threshold"
        );
        assert_eq!(
            event_desc(&ev(1, "mem.used", 0)),
            "Memory usage back to normal"
        );
    }

    #[test]
    fn ai_line_format() {
        let _l = with_lang(lowmon_ai::text::Lang::Tr);
        let w = Some(AiWindow {
            pct: 334,
            resets_at: 1_000 + 4 * 3600 + 16 * 60,
            level: 1,
        });
        assert_eq!(ai_line("Oturum", &w, 1_000), "Oturum %33 · 4s16dk");
        assert_eq!(ai_line("Hafta", &None, 0), "Hafta —");
        let w = Some(AiWindow {
            pct: 1000,
            resets_at: 0,
            level: 2,
        });
        assert_eq!(ai_line("Hafta", &w, 0), "Hafta %100 · —");
    }

    #[test]
    fn time_format() {
        assert_eq!(fmt_time(0, 0), "1970-01-01 00:00:00");
        // 2025-11-15 13:40:05 UTC, TSİ +3
        assert_eq!(fmt_time(1_763_214_005_000, 3 * 3600), "2025-11-15 16:40:05");
        assert_eq!(fmt_time(951_782_400_000, 0), "2000-02-29 00:00:00");
    }

    #[test]
    fn event_value() {
        let ev = |kind, name: &str, value| {
            fmt_event_value(&EventItem {
                ts_ms: 0,
                kind,
                name: name.into(),
                value,
            })
        };
        assert_eq!(ev(0, "cpu_high", 5917), "59.2%");
        assert_eq!(ev(1, "ram_high", 10000), "100.0%");
        assert_eq!(ev(0, "disk_x", 250), "2.5");
        assert_eq!(ev(2, "service_start", 0), "");
    }

    #[test]
    fn tray_state_from_status() {
        use slint::Model;
        let off = tray_state(None);
        assert!(!off.running && off.vol_enabled == -1);
        let m = lowmon_core::tray::parse_status(
            "autostart\t1\nmute\t0\ncells\t1,0,1\nai_view_side\t1\nvol_enabled\t\nphone\tx\nag_hooks\t1\nag_status\tyerel RPC · 2 havuz · 0 dk önce\n",
        );
        let t = tray_state(Some(&m));
        assert!(t.running && t.autostart && !t.mute && t.ai_side && t.ag_hooks);
        assert_eq!(t.cells.iter().collect::<Vec<_>>(), [true, false, true]);
        assert_eq!((t.vol_enabled, t.phone.as_str()), (-1, "x"));
        assert_eq!(t.ag_status.as_str(), "yerel RPC · 2 havuz · 0 dk önce");
    }
}
