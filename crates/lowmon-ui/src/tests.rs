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
            ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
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

    fn draw(&self, name: &str) -> slint::SharedPixelBuffer<slint::Rgb8Pixel> {
        use slint::platform::WindowAdapter;
        let size = self.0.size();
        let (w, h) = (size.width, size.height);
        let mut buf = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(w, h);
        // Yerleşim → grafik boyutu → yeniden çizim: birkaç tur
        for _ in 0..4 {
            std::thread::sleep(std::time::Duration::from_millis(60));
            slint::platform::update_timers_and_animations();
            self.0.request_redraw();
            self.0.draw_if_needed(|r| {
                r.render(buf.make_mut_slice(), w as usize);
            });
        }
        if let Some(d) = std::env::var_os("LOWMON_SHOTS") {
            let mut f = format!("P6 {w} {h} 255\n").into_bytes();
            f.extend(buf.as_slice().iter().flat_map(|p| [p.r, p.g, p.b]));
            std::fs::write(std::path::Path::new(&d).join(format!("{name}.ppm")), f).unwrap();
        }
        buf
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

/// Izgarada tık / Boşluk hücreyi açıp kapatır, sürükleme / Shift+ok taşır; yalnız yedekten gelen hücre açılır (ADR-0106).
#[cfg(windows)]
#[test]
fn grid_click_toggles_and_drag_enables() {
    use slint::platform::{PointerEventButton::Left as button, WindowEvent as E};
    let _lang = with_lang(lowmon_ai::text::Lang::Tr);
    let (h, ui) = Headless::new();
    h.0.set_size(slint::PhysicalSize::new(Headless::W, 1300));
    let log = Rc::new(std::cell::RefCell::new(Vec::new()));
    let l = log.clone();
    ui.on_tray_cmd(move |id| l.borrow_mut().push(format!("cmd {id}")));
    let l = log.clone();
    ui.on_sys_swap(move |a, b| l.borrow_mut().push(format!("swap {a} {b}")));
    let mut st = tray_state(Some(&Default::default()));
    st.running = true;
    // CPU % (hücre 0) kapalı ve yedek yuvada
    st.cells = ModelRc::new(VecModel::from(vec![
        false, true, true, true, true, true, true, true, true,
    ]));
    let mut form = ui.get_st();
    form.sys_on = true;
    ui.set_st(form);
    ui.set_tray(st);
    ui.set_sys_order(ModelRc::new(VecModel::from(vec![
        1, 2, 3, 4, 5, 6, 7, 8, 0,
    ])));
    ui.set_settings_cat(TASKBAR_CAT);
    ui.set_tab(4);
    h.draw("grid");
    // yuva → hücre merkezi
    let at = |slot: i32| {
        (
            GRID.0 + GRID_STEP.0 * (slot / 2) as f32,
            GRID.1 + GRID_STEP.1 * (slot % 2) as f32,
        )
    };
    let (x, y) = at(1);
    h.click(x, y);
    assert_eq!(log.take(), ["cmd 62"]); // hücre 2 (GPU %)
    // yedek (yuva 8) tıklanınca hiçbir şey olmaz
    let (sx, sy) = at(8);
    h.click(sx, sy);
    assert_eq!(log.take(), Vec::<String>::new());
    // yedekten yuva 0'a sürükle: önce sıra, sonra açma komutu
    let (tx, ty) = at(0);
    h.mv(sx, sy);
    h.0.dispatch_event(E::PointerPressed {
        position: slint::LogicalPosition::new(sx, sy),
        button,
    });
    std::thread::sleep(std::time::Duration::from_millis(150));
    slint::platform::update_timers_and_animations();
    h.mv(tx, ty);
    h.0.dispatch_event(E::PointerReleased {
        position: slint::LogicalPosition::new(tx, ty),
        button,
    });
    assert_eq!(log.take(), ["swap 8 0", "cmd 60"]);
    // Klavye: imleç bırakılan yuvada (0)
    let key = |k: slint::SharedString, press: bool| {
        h.0.dispatch_event(if press {
            E::KeyPressed { text: k }
        } else {
            E::KeyReleased { text: k }
        })
    };
    let tap = |k: slint::SharedString| {
        key(k.clone(), true);
        key(k, false);
    };
    use slint::platform::Key;
    tap(" ".into());
    assert_eq!(log.take(), ["cmd 61"]);
    // Kapalı hücre (0) ızgara içinde taşınınca kapalı kalır
    ui.set_sys_order(ModelRc::new(VecModel::from(vec![
        0, 1, 2, 3, 4, 5, 6, 7, 8,
    ])));
    h.draw("grid-keys");
    key(Key::Shift.into(), true);
    tap(Key::RightArrow.into());
    key(Key::Shift.into(), false);
    assert_eq!(log.take(), ["swap 0 2"]);
    // İmleç 2'de; aşağı → 3 (hücre 3)
    tap(Key::DownArrow.into());
    tap(" ".into());
    assert_eq!(log.take(), ["cmd 63"]);
}

/// Sayı Enter'da, odak çıkınca ve kategori değişince kaydedilir (ADR-0106: Kaydet düğmesi yok).
#[cfg(windows)]
#[test]
fn numbers_save_without_a_button() {
    use slint::platform::{Key, WindowEvent as E};
    let (h, ui) = Headless::new();
    let saved = Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let (s, w) = (saved.clone(), ui.as_weak());
    ui.on_settings_save(move || s.borrow_mut().push(w.unwrap().get_st().font_pt.into()));
    ui.set_tray(tray_state(Some(&Default::default())));
    ui.set_settings_cat(TASKBAR_CAT);
    ui.set_tab(4);
    h.draw("number"); // sekme açılınca form kullanıcının dosyasından dolar
    let mut form = ui.get_st();
    form.font_pt = "".into();
    ui.set_st(form);
    h.draw("number");
    let tap = |k: slint::SharedString| {
        h.0.dispatch_event(E::KeyPressed { text: k.clone() });
        h.0.dispatch_event(E::KeyReleased { text: k });
    };
    saved.take();
    h.click(980.0, 86.0);
    tap("1".into());
    assert!(saved.take().is_empty(), "yazarken kaydedilmez");
    tap(Key::Return.into());
    assert_eq!(saved.take(), ["1"]);
    tap("2".into());
    ui.set_settings_cat(0);
    h.draw("number-left");
    assert_eq!(saved.take().last().map(String::as_str), Some("12"));
}

/// Geçmiş kartı başlığından sürüklenince hedefteki kartla yer değiştirir; tık büyütür (ADR-0093).
#[cfg(windows)]
#[test]
fn history_cards_reorder_by_drag() {
    use slint::platform::{PointerEventButton::Left as button, WindowEvent as E};
    let (h, ui) = Headless::new();
    ui.set_tab(1);
    h.draw("hist-order-0");
    let pos = || ui.global::<Hist>().get_pos().iter().collect::<Vec<i32>>();
    let drag = |from: (f32, f32), to: (f32, f32)| {
        h.mv(from.0, from.1);
        h.0.dispatch_event(E::PointerPressed {
            position: slint::LogicalPosition::new(from.0, from.1),
            button,
        });
        h.mv(to.0, to.1);
        h.draw("hist-order-drag");
        h.0.dispatch_event(E::PointerReleased {
            position: slint::LogicalPosition::new(to.0, to.1),
            button,
        });
    };
    assert_eq!(pos(), [0, 1, 2, 3, 4]);
    // ilk kartın başlığı → alt sıranın sağ kartı (konum 4)
    drag(HIST_TITLE, (800.0, 550.0));
    assert_eq!(pos(), [4, 1, 2, 3, 0]);
    h.draw("hist-order-1");
    // pencere dışına bırakılırsa değişmez
    drag(HIST_TITLE, (-20.0, -20.0));
    assert_eq!(pos(), [4, 1, 2, 3, 0]);
    // tık: o konumdaki kart (4) büyür
    h.click(HIST_TITLE.0, HIST_TITLE.1);
    assert_eq!(ui.global::<Hist>().get_focus(), 4);
}

/// İlk açılışta (rapor yokken) AI sekmesi iskelet gösterir; Canlı'da kota kartları görünür.
#[cfg(windows)]
#[test]
fn ai_skeleton_and_live_limits() {
    let (h, ui) = Headless::new();
    let card = |name: &str, color, s: f32| QuotaCard {
        name: name.into(),
        color,
        s_pct: s,
        s_text: "%42".into(),
        w_pct: 0.8,
        w_text: "%80".into(),
        w_level: 1,
        s_tick: 0.5,
        w_tick: 0.7,
        note: "sıfırlanma 3 sa 12 dk · 2 dk önce".into(),
        ..Default::default()
    };
    ui.global::<Ai>()
        .set_quotas(ModelRc::new(VecModel::from(vec![
            card("Claude", 0, 0.42),
            card("Codex", 1, 0.2),
            card("Gemini", 2, 0.6),
        ])));
    ui.set_tab(0);
    h.draw("live-limits");
    ui.set_tab(3);
    h.draw("ai-skeleton");
    assert!(!ui.global::<Ai>().get_ready());
}

/// Uyarılar başlık satırında durur: çıkınca, uzayınca, ikisi birden gelince sayfanın tek pikseli kaymaz.
#[cfg(windows)]
#[test]
fn notices_do_not_move_the_page() {
    let (h, ui) = Headless::new();
    LINK.with_borrow_mut(|l| (l.up, l.target) = (true, target())); // gerçek tray'e bağlanmasın
    live_cards(&ui, 0);
    for (w, ht, tab) in [(Headless::W, Headless::H, 0), (560, 360, 0), (560, 360, 4)] {
        h.0.set_size(slint::PhysicalSize::new(w, ht));
        ui.set_tab(tab);
        ui.set_status("".into());
        ui.set_alarms("".into());
        // Menünün sağı (oradaki bağlantı noktası renk değiştirir): başlık satırı, zil, sayfa
        let parts = |name: &str| {
            let buf = h.draw(&format!("{name}-{w}-{tab}"));
            let rows: Vec<_> = buf.as_slice().chunks(w as usize).collect();
            let cut = |r: std::ops::Range<usize>, x: std::ops::Range<usize>| {
                let rows = rows[r].iter();
                rows.flat_map(|p| p[x.clone()].to_vec()).collect::<Vec<_>>()
            };
            let w = w as usize;
            (
                cut(0..58, 150..w - 60),
                cut(0..58, w - 60..w),
                cut(58..ht as usize, 150..w),
            )
        };
        let before = parts("notice-none");
        ui.set_status("LowMonitor arka planda çalışmıyor".into());
        ui.set_can_start(true);
        let link = parts("notice-link");
        ui.set_can_start(false);
        ui.set_alarms("CPU yüksek, Bellek yüksek, Temp.CPU, Disk C: dolu, Claude.Input".into());
        let both = parts("notice-both");
        for (name, p) in [("bağlantı", &link), ("ikisi", &both)] {
            assert!(p.0 != before.0, "{w} {tab} {name}: uyarı çizilmedi");
            assert!(p.1 == before.1, "{w} {tab} {name}: zil kaydı");
            assert!(p.2 == before.2, "{w} {tab} {name}: sayfa kaydı");
        }
        assert!(link.0 != both.0, "{w} {tab}: alarm çizilmedi");
    }
    // AI satırı: bağlantı kopunca grafik boyu değişmez
    h.0.set_size(slint::PhysicalSize::new(Headless::W, Headless::H));
    ui.set_tab(0);
    let quota = vec![QuotaCard::default()];
    ui.global::<Ai>()
        .set_quotas(ModelRc::new(VecModel::from(quota)));
    ui.set_ai_state(1);
    ui.set_ai_rate("Tüketim 12,3 K/dk".into());
    let size = |name: &str| {
        h.draw(name);
        CHARTS.with_borrow(|(slots, _)| slots[0].size)
    };
    let before = size("notice-ai-on");
    let reason = "x".into();
    apply(&ui, Event::Disconnected { reason }, 0);
    assert_eq!(size("notice-ai-off"), before);
}

/// Uygulama kapanıp açılınca ve port / anahtar değişince istemci hemen yeniden kurulur; başka zaman kurulmaz.
#[test]
fn link_restarts_only_when_something_changed() {
    let t = Some((1, "a".to_string()));
    let mut l = Link {
        up: true,
        target: t.clone(),
        ..Default::default()
    };
    assert!(!l.step(true, &t));
    assert!(!l.step(false, &t), "kapandı");
    assert!(!l.step(false, &t));
    assert!(l.step(true, &t), "yeniden açıldı");
    assert!(!l.step(true, &t));
    assert!(l.step(true, &Some((2, "a".into()))), "port değişti");
}

/// İskelet yalnız yanıt beklenirken durur: veri, boş yanıt, servis yok, kopma; hepsi bitirir. Eski grafik
/// yeni yanıt gelene dek kendi ekseniyle kalır.
#[cfg(windows)]
#[test]
fn loading_ends_on_every_path() {
    let (h, ui) = Headless::new();
    // Gerçek tray'e bağlanmasın: hedef değişmemiş görünür
    LINK.with_borrow_mut(|l| (l.up, l.target) = (true, target()));
    // Grafik ya da değer iskeleti duruyor mu
    let live = || {
        let g = ui.global::<Live>();
        g.get_loading() || g.get_waiting()
    };
    let hist = || {
        let g = ui.global::<Hist>();
        (g.get_loading(), g.get_stale(), !g.get_status().is_empty())
    };
    let ask = |l: bool| HQ.with_borrow_mut(|h| h.pending.push_back(l));
    let reply = |from_ms, points| {
        let m = S2C::History {
            from_ms,
            step_ms: 60_000,
            points,
        };
        apply(&ui, Event::Msg(m), 0);
    };
    let server = String::new;
    live_cards(&ui, 0);
    live_wait(&ui, 0);
    h.draw("load-live");
    assert!(live());
    apply(&ui, Event::Connected { server: server() }, 0);
    assert!(live(), "bağlandı, kayıt bekleniyor");
    ask(true);
    reply(0, vec![]);
    assert!(!ui.global::<Live>().get_loading(), "boş kayıt");
    assert!(live(), "ilk örnek bekleniyor");
    apply(&ui, Event::Msg(S2C::Metrics(None)), 0);
    assert!(!live(), "servis yok");
    live_wait(&ui, 0);
    let gone = || Event::Disconnected { reason: "x".into() };
    apply(&ui, gone(), 0);
    assert!(!live() && !ui.get_status().is_empty(), "koptu");
    live_wait(&ui, 0);
    assert!(!live(), "bağlantı yokken iskelet açılmaz");
    ui.set_tab(1);
    h.draw("load-hist-off");
    assert_eq!(hist(), (false, false, true), "bağlantı yok");

    apply(&ui, Event::Connected { server: server() }, 0);
    assert_eq!(hist(), (true, false, false), "bağlanınca yeniden sorulur");
    h.draw("load-hist");
    ask(false);
    reply(0, vec![]);
    assert_eq!(hist(), (false, false, true), "iskelet açıkken boş yanıt");
    // Yanıt hiç gelmezse süre bitirir
    ui.global::<Hist>().invoke_now();
    live_wait(&ui, 0);
    assert!(hist().0 && live());
    std::thread::sleep(WAIT_MAX + std::time::Duration::from_millis(50));
    slint::platform::update_timers_and_animations();
    assert_eq!(
        (hist(), live()),
        ((false, false, true), false),
        "süre doldu"
    );
    ui.global::<Hist>().invoke_now();
    let now = now_ms();
    let point = |i: u16| HistPoint {
        cpu_avg: 2000 + 40 * i,
        cpu_max: 6000,
        ram_mb: 18_000,
        disk_r_kbps: 900,
        disk_w_kbps: 400,
        net_rx_kbps: 300,
        net_tx_kbps: 50,
    };
    // İki sorgu üst üste: ilkinin parçaları ve bitişi atılır
    ask(false);
    ask(false);
    HQ.with_borrow_mut(|h| h.asked = HVIEW.get());
    reply(0, vec![None; 3]);
    reply(0, vec![]);
    assert_eq!(hist(), (true, false, false), "ilk sorgunun yanıtı");
    reply(now - 3_600_000, (0..60).map(|i| Some(point(i))).collect());
    assert_eq!(hist(), (true, false, false), "son parça gelmedi");
    reply(now - 3_600_000, vec![]);
    assert_eq!(hist(), (false, false, false));
    let axis = ui.global::<Hist>().get_axis_span();
    h.draw("load-hist-done");
    // Yeni aralık: eski grafik soluk, ekseni aynı; yanıt çıkmazsa öyle kalır ve nedeni yazar
    ui.global::<Hist>().invoke_choose(2);
    assert_eq!(hist(), (false, true, false));
    assert_eq!(ui.global::<Hist>().get_axis_span(), axis);
    ask(false);
    h.draw("load-hist-stale-0");
    h.draw("load-hist-stale");
    reply(0, vec![]);
    assert_eq!(hist(), (false, true, true), "servis yanıt vermedi");
    assert_eq!(HQ.with_borrow(|h| h.pts.len()), 60);
    apply(&ui, gone(), 0);
    assert_eq!(hist(), (false, true, true));
}

/// Uyarı metni nedene göre; "Başlat" yalnız arka plan uygulaması kapalıyken.
#[test]
fn link_note_explains_the_reason() {
    assert!(link_note("os error 10061", false).1);
    let retry = link_note("os error 10061", true);
    let version = link_note("sunucu reddetti: BadVersion", true);
    assert!(!retry.1 && !version.1 && retry.0 != version.0);
}

/// Geçmiş'te ilk kartın başlığı.
const HIST_TITLE: (f32, f32) = (250.0, 172.0);

const TASKBAR_CAT: i32 = 1;
/// Izgaranın ilk yuvasının merkezi ve yuva aralığı
const GRID: (f32, f32) = (422.0, 373.0);
const GRID_STEP: (f32, f32) = (138.8, 46.0);

/// Bir grafikte gezerken tüm kartların kutucuğunda o anın değeri, sıcaklıklı kartta sıcaklık da yazar.
#[cfg(windows)]
#[test]
fn shared_cursor_tips() {
    use lowmon_sensors::log::{Agg, Rec};
    let _lang = with_lang(lowmon_ai::text::Lang::Tr); // kart adı dile bağlı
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
            gpu2_pct: Some(wave(i, 35.0, 10.0) as u8),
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
    // İki GPU: ikisi de kutucukta, büyük değer çalışan kartın
    let gpu = ui.global::<Live>().get_cards().row_data(1).unwrap();
    assert!(gpu.l0.ends_with(" 20 %") && !gpu.l1.is_empty(), "{gpu:?}");
    assert!(gpu.l1.ends_with(gpu.value.as_str()), "{gpu:?}");

    let v = histview::View {
        from_ms: now - 500 * 60_000,
        to_ms: now,
        preset: -1,
    };
    HVIEW.set(Some(v));
    HQ.with_borrow_mut(|q| {
        (q.from_ms, q.step_ms, q.ram_total_mb) = (v.from_ms, 60_000, 32_768);
        q.view = Some(v);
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
                    gpu_pct: agg(wave(i, 12.0, 10.0)),
                    gpu2_pct: agg(wave(i + 40, 35.0, 20.0)),
                    gpu_c: agg(48.0),
                    disk: agg(41.0),
                })
            })
            .collect();
    });
    h.mv(-1.0, -1.0);
    ui.set_tab(1);
    h.draw("hist-0");
    hist_labels(&ui, v, 0);
    hist_draw(&ui, 0);
    h.draw("hist-1");
    // İki GPU'lu sistem: kartta iki ayrı seri
    let gpu = ui.global::<Hist>().get_cards().row_data(1).unwrap();
    let (first, second) = gpu_names();
    assert!(
        gpu.l0.starts_with(first) && gpu.l1.starts_with(second),
        "{gpu:?}"
    );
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
    ui.set_tab(4);
    for (missing, y) in [(false, 90.0), (true, 138.0)] {
        (st.no_phone, st.no_ai) = (missing, missing);
        ui.set_tray(st.clone());
        h.mv(-1.0, -1.0);
        h.draw(&format!("phone-missing-{missing}"));
        h.click(1023.0, y);
        h.draw("phone-click");
        assert_eq!(sent.get(), 1, "missing={missing}");
    }
    ui.set_tab(3);
    h.draw("ai-missing");
}

/// İmleç listedeyken açılan sekme önce dolar, sonra donar (CPU iki tarama ister).
#[cfg(windows)]
#[test]
fn process_list_fills_before_it_freezes() {
    let (_h, ui) = Headless::new();
    ui.global::<Procs>().set_hover(true);
    ui.set_tab(2);
    ui.invoke_tab_changed(2);
    let scans = || {
        procs_refresh(&ui);
        PROCS.with_borrow(|p| p.scans)
    };
    assert_eq!([scans(), scans(), scans()], [2, 3, 3]);
    ui.global::<Procs>().set_hover(false);
    assert_eq!(scans(), 4);
    ui.set_tab(4);
    ui.invoke_tab_changed(4);
    assert_eq!(PROCS.with_borrow(|p| p.scans), 0);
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
    ui.set_tab(2);
    ui.invoke_tab_changed(2);
    h.draw("procs-0");
    let (x, y) = (1046.0, 204.0); // toplam şeridinin altında ilk satır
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
        "autostart\t1\ncells\t1,0,1\nai_view_side\t1\nvol_enabled\t\nphone\tx\nag_hooks\t1\nag_status\tyerel RPC · 2 havuz · 0 dk önce\n",
    );
    let t = tray_state(Some(&m));
    assert!(t.running && t.autostart && t.ai_side && t.ag_hooks);
    assert_eq!(t.cells.iter().collect::<Vec<_>>(), [true, false, true]);
    assert_eq!((t.vol_enabled, t.phone.as_str()), (-1, "x"));
    assert_eq!(t.ag_status.as_str(), "yerel RPC · 2 havuz · 0 dk önce");
}

/// Süreçler sekmesi gerçek taramayla: toplam şeridi, G/Ç ve GPU sütunları (değerler makineye bağlı).
#[cfg(windows)]
#[test]
fn processes_page_with_totals() {
    let (h, ui) = Headless::new();
    procs_init(&ui, 0);
    LAST_M.set((16, 32_768));
    HIST.with_borrow_mut(|(hist, _)| {
        hist.merge(std::iter::once(Sample {
            ts_s: now_ms() / 1000,
            cpu: 1234,
            ram: 0.5,
            dr: 900,
            dw: 40,
            rx: 300,
            tx: 5,
            gpu_pct: Some(20),
            ..Default::default()
        }))
    });
    ui.set_tab(2);
    ui.invoke_tab_changed(2);
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(900));
        procs_refresh(&ui);
    }
    h.draw("procs-0");
    let g = ui.global::<Procs>();
    let totals: Vec<ProcTotal> = g.get_totals().iter().collect();
    assert!(totals.len() >= 4, "{totals:?}");
    assert_eq!(totals[0].value, "12 %");
    // Ana adaptörün toplamı tray'in örneğinden (GPU'suz makinede "—")
    assert!(totals[1].label.starts_with("GPU"), "{totals:?}");
    assert!(["20 %", "—"].iter().any(|v| totals[1].value.starts_with(v)));
    assert_eq!(totals[2].value, "16.0 / 32.0 GB");
    assert!(g.get_rows().row_count() > 5);
    // GPU'ya göre sıralama başlıktan
    g.set_sort_key(5);
    g.invoke_sort_changed();
    h.draw("procs-1-gpu");
    // Ağ sütunu (ADR-0094): test süreci en çok kullanan yapılır, ada göre eşlenir, başa gelir
    let me = std::env::current_exe().unwrap();
    let me = me.file_name().unwrap().to_string_lossy().to_lowercase();
    PROCS.with_borrow_mut(|p| {
        (p.day_worker, p.rate_worker) = (None, None); // gerçek veri üzerine yazmasın
        p.net.day = netuse::Usage::from([(me.clone(), (3_000_000_000, 5_000_000))]);
        p.net.rates = netuse::Rates::from([(std::process::id(), (2_500_000, 40_000))]);
    });
    g.set_sort_key(6);
    g.invoke_sort_changed();
    h.draw("procs-1-net");
    let top = g.get_rows().row_data(0).unwrap();
    assert_eq!((top.name.to_lowercase(), top.net.as_str()), (me, "2.80 GB"));
    assert_eq!(top.net_rate.as_str(), "2.42 MB/s");
    // Kendi sürecimizin ayrıntısı: toplam G/Ç ve anlık hız
    g.invoke_select(std::process::id() as i32);
    h.draw("procs-1-mine");
    let d = g.get_detail();
    assert!(d.net_rate.starts_with("↓ 2.38 MB/s"), "{}", d.net_rate);
    assert!(!d.read.is_empty(), "test süreci dosya okudu");
    g.invoke_close();
    // Ayrıntı açık: sütunlar daralır, G/Ç ve GPU panelde
    let pid = PROCS.with_borrow(|p| p.rows.iter().max_by_key(|r| r.io_kbps).map(|r| r.pid));
    g.invoke_select(pid.unwrap() as i32);
    h.draw("procs-2-detail");
    assert!(g.get_has_detail());
    ui.invoke_tab_changed(0);
}

/// Üst şeritte değerler uzayıp kısalınca hücreler yerinde kalır (ADR-0100): etiket satırı aynı pikseller.
#[cfg(windows)]
#[test]
fn totals_strip_does_not_move() {
    let (h, ui) = Headless::new();
    procs_init(&ui, 0);
    ui.set_tab(2);
    h.draw("strip-0");
    ui.invoke_tab_changed(0); // tarama durur, sayfa açık kalır
    let g = ui.global::<Procs>();
    let labels = |values: [&str; 7], name: &str| {
        let cells = [
            ("CPU", 1.0),
            ("GPU Discrete · Integrated", 2.6),
            ("Memory", 2.1),
            ("RAM moved to disk", 2.4),
            ("Disk read · write", 3.1),
            ("Network", 3.3),
            ("Battery 100 %", 2.1),
        ];
        let rows = cells.iter().zip(values).map(|((l, share), v)| ProcTotal {
            label: (*l).into(),
            value: v.into(),
            share: *share,
            room: 0.0,
        });
        g.set_totals(ModelRc::new(VecModel::from_iter(rows)));
        let buf = h.draw(name);
        let w = Headless::W as usize;
        buf.as_slice()[70 * w..88 * w].to_vec()
    };
    let short = labels(["1 %", "—", "—", "—", "—", "—", "—"], "strip-1");
    let long = labels(
        [
            "100 %",
            "100 % · 100 %",
            "127.9 / 128.0 GB",
            "12.4 GB",
            "888.88 MB/s · 888.88 MB/s",
            "↓ 888.88 MB/s  ↑ 888.88 MB/s",
            "CPU 45 W",
        ],
        "strip-2",
    );
    assert!(short.iter().any(|p| *p != short[0]), "etiket satırı boş");
    assert!(short == long, "hücreler kaydı");
}

/// Tepsiden / `--processes` ile gelen sekme: yalnız `set_tab`, taramayı `changed tab` başlatır.
#[cfg(windows)]
#[test]
fn set_tab_alone_starts_the_scan() {
    let (h, ui) = Headless::new();
    procs_init(&ui, 0);
    h.draw("tab-0");
    ui.set_tab(2);
    h.draw("tab-1");
    assert!(PROCS.with_borrow(|p| p.open && !p.rows.is_empty()));
    ui.set_tab(0);
    h.draw("tab-2");
    assert!(!PROCS.with_borrow(|p| p.open));
}

/// Ayarlar'ın bütün kategorileri çizilir (`LOWMON_SHOTS` ile görüntü).
#[cfg(windows)]
#[test]
fn settings_pages_draw() {
    let _lang = with_lang(lowmon_ai::text::Lang::En);
    let (h, ui) = Headless::new();
    ui.global::<Lang>().set_english(true);
    let m: std::collections::HashMap<String, String> = [
        ("autostart", "1"),
        ("balloons", "1"),
        ("left_click", "1"),
        ("update", "Up to date (v1.8.0)"),
        ("update_check", "1"),
        ("phone", "127.0.0.1 · 47810 · Waiting"),
        ("phone_listening", "1"),
        (
            "ai_status",
            "OAuth · 1 min ago | personal · S 12% · W 30% | work · S 4% · W 61%",
        ),
        ("ag_status", "agy CLI · 2 pools · 3 min ago"),
        ("ai_view_side", "1"),
        ("ai_providers", "1,1,1"),
        ("ai_hooks", "1"),
        ("ag_hooks", "1"),
        ("codex_hooks", "1"),
        ("oc_hooks", "0"),
        ("vol_status", "Running"),
        ("vol_enabled", "1"),
        ("cells", "1,1,1,1,1,1,1,1,1"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .into();
    ui.set_tray(tray_state(Some(&m)));
    let mut st = ui.get_st();
    (st.lang, st.refresh, st.csv, st.all_accounts) = (1, "180".into(), true, true);
    (st.font_pt, st.ai_on, st.ai_mon, st.bubble) = ("9".into(), true, 1, true);
    (
        st.ag_gemini,
        st.rotate_sec,
        st.sys_on,
        st.sys_mon,
        st.cpu_temp,
        st.sys_cores,
    ) = (true, "8".into(), true, 2, true, true);
    (st.warn, st.crit, st.twarn, st.tcrit, st.dwarn, st.dcrit) = (
        "75".into(),
        "90".into(),
        "80".into(),
        "90".into(),
        "55".into(),
        "65".into(),
    );
    (st.bind, st.port) = ("127.0.0.1".into(), "47810".into());
    ui.set_st(st);
    ui.set_sys_order(ModelRc::new(VecModel::from((0..9).collect::<Vec<i32>>())));
    ui.set_tab(4);
    for (cat, ht) in [(0, 700), (1, 1560), (2, 820), (3, 700), (4, 700)] {
        h.0.set_size(slint::PhysicalSize::new(Headless::W, ht));
        ui.set_settings_cat(cat);
        h.draw(&format!("settings-{cat}"));
    }
    // Dar pencere: kategoriler üstte; Türkçe; tray kapalı
    h.0.set_size(slint::PhysicalSize::new(560, 900));
    ui.set_settings_cat(TASKBAR_CAT);
    h.draw("settings-narrow");
    ui.global::<Lang>().set_english(false);
    ui.set_settings_cat(2);
    h.draw("settings-narrow-tr");
    ui.set_tray(tray_state(None));
    ui.set_st_status("Kaydedilmedi: font_pt: 6–24".into());
    ui.set_settings_cat(0);
    h.draw("settings-off-tr");
    ui.set_st_status("".into());
    ui.set_admin(true);
    h.0.set_size(slint::PhysicalSize::new(Headless::W, 700));
    h.draw("settings-admin-tr");
}
