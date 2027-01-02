//! Süreçler sekmesi: tarama, tablo, ayrıntı, sonlandırma (LM spek §9.4, §10).
use super::*;

/// Sonlandırma hedefi: ilk tıkta sabitlenir, onayda yalnız bu liste sonlandırılır.
struct Ending {
    pub(super) name: String,
    /// Grup başlığından (aynı adlı hepsi).
    group: bool,
    pub(super) procs: Vec<(u32, i64)>,
}

pub(super) struct ProcUi {
    tracker: procs::Tracker,
    pub(super) rows: Vec<procs::Row>,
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
    pub(super) open: bool,
    /// Sekme açılalı yapılan tarama.
    pub(super) scans: u8,
    status: String,
    timer: slint::Timer,
    /// Açık gruplar (ad).
    expanded: std::collections::HashSet<String>,
    /// Seçili sürecin CPU geçmişi (0..1) + bir kez okunan ayrıntılar.
    cpu_hist: std::collections::VecDeque<f32>,
    detail: ProcDetail,
    /// GPU örnekleyicisi: yalnız sekme açıkken yaşar.
    gpu_worker: Option<GpuWorker>,
    /// Son GPU örneği; `None` = henüz yok (ya da GPU okunamıyor).
    gpu: Option<GpuNow>,
    /// Ağ okuyucuları: yalnız sekme açıkken yaşarlar (ADR-0094, ADR-0095).
    pub(super) day_worker: Option<netuse::Worker<netuse::Usage>>,
    pub(super) rate_worker: Option<netuse::Worker<netuse::Rates>>,
    pub(super) net: netuse::Data,
    /// İşlemci gücü (pil doluyken gösterilir): yalnız sekme açıkken.
    #[cfg(windows)]
    cpu_power: Option<lowmon_sensors::CpuPower>,
}

/// Bir GPU örneği: adaptör başına toplam % ve süreç başına 0.01 %.
struct GpuNow {
    totals: Vec<u32>,
    /// `None` = süreç açılamadı; listede olmayan = henüz örneklenmedi.
    procs: std::collections::HashMap<(u32, i64), Option<u16>>,
}

/// (süreç listesi, tray'in ana adaptör yüzdesi)
type GpuAsk = (Vec<(u32, i64)>, Option<u32>);

/// GPU örneklemesi ayrı thread'de: uyuyan ayrık GPU'nun sorgusu 50 ms'yi bulabilir (ADR-0089). Gönderici
/// düşünce thread çıkar, süreç tutamaçları kapanır.
struct GpuWorker {
    tx: std::sync::mpsc::SyncSender<GpuAsk>,
    rx: std::sync::mpsc::Receiver<GpuNow>,
}

impl GpuWorker {
    #[cfg(windows)]
    fn start() -> Option<Self> {
        use std::sync::mpsc::{channel, sync_channel};
        let (tx, list_rx) = sync_channel::<GpuAsk>(1);
        let (out_tx, rx) = channel();
        std::thread::Builder::new()
            .name("gpu".into())
            .spawn(move || {
                let Some(mut gpu) = lowmon_sensors::ProcGpu::open() else {
                    return;
                };
                let mut first = true;
                while let Ok((list, primary)) = list_rx.recv() {
                    // Değerler iki örnek farkı: ilk istekte kısa bir aralıkla iki kez
                    if std::mem::take(&mut first) {
                        gpu.sample(list.iter().copied(), primary);
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    }
                    let s = gpu.sample(list.into_iter(), primary);
                    let now = GpuNow {
                        totals: s.totals,
                        procs: s.procs,
                    };
                    if out_tx.send(now).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { tx, rx })
    }

    #[cfg(not(windows))]
    fn start() -> Option<Self> {
        None
    }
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
            scans: 0,
            status: String::new(),
            timer: slint::Timer::default(),
            expanded: Default::default(),
            cpu_hist: Default::default(),
            detail: ProcDetail::default(),
            gpu_worker: None,
            gpu: None,
            day_worker: None,
            rate_worker: None,
            net: Default::default(),
            #[cfg(windows)]
            cpu_power: None,
        }
    }
}

/// `--kill <pid> <ctime> [<pid> <ctime> …]` ise sonuç kodu (yükseltilmiş kopya).
pub(super) fn kill_mode() -> Option<i32> {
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

pub(super) fn procs_init(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Procs>();
    g.set_rows(ModelRc::new(VecModel::<ProcRow>::default()));
    g.set_totals(ModelRc::new(VecModel::<ProcTotal>::default()));
    let w = ui.as_weak();
    ui.on_tab_changed(move |t| {
        let Some(ui) = w.upgrade() else { return };
        PROCS.with(|p| {
            let mut p = p.borrow_mut();
            p.open = t == 2;
            p.ending = None;
        });
        procs_sync(&ui);
        drop_hidden(&ui, t);
        if t == 0 {
            // Canlı gizliyken yalnız örnek biriktirilir
            live_show(&ui, offset);
        }
        if t == 1 {
            render_range(&ui, HIST_SLOT0..HIST_END); // önceki grafik, yanıt gelene kadar
            hist_query(&ui, offset); // her açılışta güncel veri (hazır aralıkta bitiş = şimdi)
        }
        if t == 3 {
            tray_refresh(&ui, 0, false); // kurulu değil bilgisi (ADR-0058)
            aitab::refresh(&ui, offset);
        }
        // Yazılırken sekmeden çıkılan sayı; geri çağrıyla: bağlı olmadığı testler gerçek dosyaya yazmaz
        ui.invoke_settings_save();
        if t == 4 {
            if settings_clean(&ui) {
                settings_load(&ui);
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
    g.on_reveal(move || {
        let Some(ui) = w.upgrade() else { return };
        let path = ui.global::<Procs>().get_detail().path;
        #[cfg(windows)]
        win::reveal(&path);
        #[cfg(not(windows))]
        let _ = path;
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
pub(super) fn procs_sync(ui: &MainWindow) {
    let active = PROCS.with(|p| p.borrow().open) && !MINIMIZED.with(|m| m.get());
    let running = PROCS.with(|p| p.borrow().timer.running());
    if active && !running {
        PROCS.with_borrow_mut(|p| {
            p.gpu_worker = GpuWorker::start();
            p.day_worker = netuse::day_worker();
            p.rate_worker = netuse::rate_worker();
            #[cfg(windows)]
            {
                p.cpu_power = lowmon_sensors::CpuPower::open();
            }
        });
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
            p.scans = 0;
            p.gpu_worker = None;
            p.gpu = None;
            p.day_worker = None;
            p.rate_worker = None;
            p.net.rates.clear(); // eski hız gösterilmesin
            #[cfg(windows)]
            {
                p.cpu_power = None;
            }
        });
    }
}

/// Üst şerit: canlı örnekten CPU / bellek / disk / ağ, GPU örnekleyicisinden adaptör toplamları.
/// Tray'in son canlı örneği; 5 s'den eskiyse yok.
fn live_sample() -> Option<history::Sample> {
    let now = now_ms() / 1000;
    HIST.with_borrow(|(h, _)| {
        h.iter()
            .last()
            .copied()
            .filter(|s| now.saturating_sub(s.ts_s) <= 5)
    })
}

fn procs_totals(ui: &MainWindow) {
    let sample = live_sample();
    let (_, ram_mb) = LAST_M.get();
    let gb = |mb: f32| format!("{:.1}", mb / 1024.0);
    let val = |v: Option<String>| v.unwrap_or_else(|| "—".into());
    // Sabit pay ve sabit hücre sayısı: metin uzayıp kısalınca hücreler kaymaz (ADR-0100)
    let cell = |label: &str, value: String, share: f32, room: f32| ProcTotal {
        label: label.into(),
        value: value.into(),
        share,
        room,
    };
    let (gpu_label, gpu) = PROCS.with_borrow(|p| {
        let t = p.gpu.as_ref().map_or(&[][..], |g| &g.totals);
        let label = match t.len() {
            2 => {
                let (a, b) = gpu_names();
                format!("GPU {a} · {b}")
            }
            _ => "GPU".into(),
        };
        let v: Vec<_> = t.iter().map(|t| format!("{t} %")).collect();
        (label, (!v.is_empty()).then(|| v.join(" · ")))
    });
    let mut out = vec![
        cell(
            "CPU",
            val(sample.map(|s| format!("{:.0} %", f32::from(s.cpu) / 100.0))),
            1.0,
            0.0,
        ),
        cell(&gpu_label, val(gpu), 2.6, 0.0),
        cell(
            tr("Bellek", "Memory"),
            val(sample.map(|s| format!("{} / {} GB", gb(s.ram * ram_mb as f32), gb(ram_mb as f32)))),
            2.1,
            0.0,
        ),
    ];
    #[cfg(windows)]
    out.push(cell(
        tr("Diske taşan bellek", "RAM moved to disk"),
        val(win::page_file().map(|b| format!("{} GB", gb((b >> 20) as f32)))),
        2.4,
        900.0,
    ));
    out.extend([
        cell(
            tr("Disk oku · yaz", "Disk read · write"),
            val(sample.map(|s| format!("{} · {}", rate(s.dr), rate(s.dw)))),
            3.1,
            0.0,
        ),
        cell(
            tr("Ağ", "Network"),
            val(sample.map(|s| format!("↓ {}  ↑ {}", rate(s.rx), rate(s.tx)))),
            3.3,
            0.0,
        ),
    ]);
    // En sağda; pilsiz makinede hücre yok
    #[cfg(windows)]
    if let Some((pct, mw)) = win::battery() {
        let watts = PROCS.with_borrow_mut(|p| p.cpu_power.as_mut().and_then(|c| c.read()));
        let (label, value) = procs::battery_cell(pct, mw, watts);
        out.push(cell(&label, value, 2.1, 740.0));
    }
    sync_model(&ui.global::<Procs>().get_totals(), out);
}

/// Biten GPU örneği alınır ve güncel liste için yenisi istenir (thread meşgulse atlanır).
fn gpu_exchange(p: &mut ProcUi) {
    if let Some(w) = &p.gpu_worker {
        if let Some(g) = w.rx.try_iter().last() {
            p.gpu = Some(g);
        }
        let primary = live_sample().and_then(|s| s.gpu_pct).map(u32::from);
        let list = p.rows.iter().map(|r| (r.pid, r.ctime)).collect();
        let _ = w.tx.try_send((list, primary));
    }
}

/// Sekme açılınca CPU, GPU ve ağ sütunlarının dolması için gereken tarama (≈ 4 s).
const FIRST_SCANS: u8 = 3;

pub(super) fn procs_refresh(ui: &MainWindow) {
    // Fare liste üzerindeyken ya da onay beklerken liste dondurulur: seçilecek satır kaymasın.
    // Tarama da atlanır; sonraki taramada CPU deltası daha uzun aralıktan hesaplanır (doğru).
    // İlk taramalarda donmaz: CPU iki tarama ister, imleç listedeyken açılan sekme boş sütunlarla kalıyordu.
    let hover = ui.global::<Procs>().get_hover();
    if PROCS.with_borrow(|p| p.ending.is_some() || hover && p.scans >= FIRST_SCANS) {
        // Üst şerit donmaz
        PROCS.with_borrow_mut(gpu_exchange);
        procs_totals(ui);
        return;
    }
    let ncpu = std::thread::available_parallelism().map_or(1, |n| n.get() as u64);
    PROCS.with(|p| {
        let mut p = p.borrow_mut();
        p.scans = p.scans.saturating_add(1);
        let raw = scan(&mut p.buf);
        let sort = p.sort;
        p.rows = p.tracker.update(now_ms(), ncpu, raw, sort);
        let p = &mut *p;
        gpu_exchange(p);
        if let Some(u) = p.day_worker.as_ref().and_then(netuse::Worker::latest) {
            p.net.day = u;
        }
        if let Some(r) = p.rate_worker.as_ref().and_then(netuse::Worker::latest) {
            p.net.rates = r;
        }
        if let Some(g) = &p.gpu {
            for r in &mut p.rows {
                // Yeni süreç bir sonraki örneğe kadar boş görünür ("—" yalnız erişilemeyen)
                r.gpu = g.procs.get(&(r.pid, r.ctime)).copied().unwrap_or(Some(0));
            }
        }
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
    procs_totals(ui);
    procs_render(ui);
}

fn procs_render(ui: &MainWindow) {
    let g = ui.global::<Procs>();
    let (key, desc) = (g.get_sort_key(), g.get_sort_desc());
    PROCS.with_borrow(|p| {
        let groups = procs::group(&p.rows, &p.filter, key, desc, &p.net);
        let max_net = groups
            .iter()
            .map(|g| g.net.0 + g.net.1)
            .max()
            .unwrap_or(0)
            .max(1) as f32;
        let fmt_size = |n: u64| match n {
            0..1024 => slint::SharedString::default(),
            n => lowmon_core::fmt::size(n).into(),
        };
        // 1 KB/s altı boş (G/Ç sütunu gibi)
        let fmt_rate = |n: u64| match n {
            0..1024 => slint::SharedString::default(),
            n => lowmon_core::fmt::rate(n).into(),
        };
        let both = |(rx, tx): (u64, u64), unit: fn(u64) -> String| match (rx, tx) {
            (0, 0) => slint::SharedString::default(),
            _ => format!("↓ {}  ↑ {}", unit(rx), unit(tx)).into(),
        };
        let pid_rate = |pid: u32| p.net.rates.get(&pid).copied().unwrap_or_default();
        // Çubuklar listedeki en büyük grup/sürece göre
        let max_cpu = groups.iter().map(|g| g.cpu).max().unwrap_or(0).max(1) as f32;
        let max_ws = groups.iter().map(|g| g.ws_mb).max().unwrap_or(0).max(1) as f32;
        let max_io = groups.iter().map(|g| g.io_kbps).max().unwrap_or(0).max(1) as f32;
        let max_gpu = groups
            .iter()
            .filter_map(|g| g.gpu)
            .max()
            .unwrap_or(0)
            .max(1) as f32;
        let sampled = p.gpu.is_some();
        let row = |r: &procs::Row, count| ProcRow {
            pid: r.pid as i32,
            name: r.name.as_str().into(),
            count,
            expanded: false,
            cpu: procs::fmt_cpu(r.cpu).into(),
            cpu_frac: r.cpu as f32 / max_cpu,
            ws: format!("{} MB", r.ws_mb).into(),
            ws_frac: r.ws_mb as f32 / max_ws,
            io: procs::fmt_io(r.io_kbps).into(),
            io_frac: r.io_kbps as f32 / max_io,
            gpu: procs::fmt_gpu(r.gpu.map(u32::from), sampled).into(),
            gpu_frac: f32::from(r.gpu.unwrap_or(0)) / max_gpu,
            written: fmt_size(r.written),
            net_rate: {
                let (rx, tx) = pid_rate(r.pid);
                fmt_rate(rx + tx)
            },
            // 24 saatlik kayıt uygulama başına: grup altı satırlarda yinelenmez
            net: if count == 0 {
                Default::default()
            } else {
                let (rx, tx) = p.net.day_of(&r.name);
                fmt_size(rx + tx)
            },
            net_frac: if count == 0 {
                0.0
            } else {
                let (rx, tx) = p.net.day_of(&r.name);
                (rx + tx) as f32 / max_net
            },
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
                io: procs::fmt_io(grp.io_kbps).into(),
                io_frac: grp.io_kbps as f32 / max_io,
                gpu: procs::fmt_gpu(grp.gpu, sampled).into(),
                gpu_frac: grp.gpu.unwrap_or(0) as f32 / max_gpu,
                written: fmt_size(grp.written),
                net_rate: fmt_rate(grp.rate),
                net: fmt_size(grp.net.0 + grp.net.1),
                net_frac: (grp.net.0 + grp.net.1) as f32 / max_net,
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
                io: procs::fmt_io(r.io_kbps).into(),
                gpu: procs::fmt_gpu(r.gpu.map(u32::from), sampled).into(),
                read: fmt_size(r.io_total.saturating_sub(r.written)),
                written: fmt_size(r.written),
                net: both(p.net.day_of(&r.name), lowmon_core::fmt::size),
                net_rate: both(pid_rate(r.pid), lowmon_core::fmt::rate),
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
pub(super) fn scan(buf: &mut Vec<u64>) -> Vec<procs::RawProc> {
    win::scan(buf)
}

/// Geliştirme (Linux + mock): sabit sahte süreçler, CPU zamanı saatle artar.
#[cfg(not(windows))]
pub(super) fn scan(_: &mut Vec<u64>) -> Vec<procs::RawProc> {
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
        io_bytes: t / 100 * w,
        write_bytes: t / 200 * w,
        name: name.into(),
    })
    .collect()
}

/// Ayrıntı grafiği: son 60 tarama (2 dk).
const PROC_HIST: usize = 60;
