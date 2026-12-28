//! Geçmiş sekmesi: sorgu, grafikler, kartlar, olay bantları.
use super::*;
use history::temp_buckets;
use lowdeck_proto::HIST_POINTS_MAX;

/// Geçmiş yanıt tamponu. `pending` = yanıtı bitmemiş sorgu sayısı: yalnız sonuncusunun parçaları tutulur
/// (öncekilerin parçaları `pending > 1` iken gelir, atılır). Yanıt bitene dek ekranda önceki grafik (`pts`) kalır.
#[derive(Default)]
pub(super) struct HistRx {
    /// Yanıtı beklenen sorgular, gönderim sırasıyla: `true` = Canlı'nın açılış dolgusu, `false` = Geçmiş.
    pub(super) pending: std::collections::VecDeque<bool>,
    /// Canlı dolgusunun gelen kovaları.
    pub(super) fill: Vec<Sample>,
    /// Gelen Geçmiş yanıtı: başlangıç, kova genişliği (ms), kovalar.
    pub(super) rx: (u64, u64, Vec<Option<HistPoint>>),
    /// Son sorgunun ve ekrandaki grafiğin aralığı.
    pub(super) asked: Option<histview::View>,
    pub(super) view: Option<histview::View>,
    pub(super) from_ms: u64,
    pub(super) step_ms: u64,
    pub(super) pts: Vec<Option<HistPoint>>,
    /// `pts` kovalarıyla hizalı sıcaklık/GPU (tray'in dakikalık dosyası, ADR-0035).
    pub(super) temps: Vec<Option<lowmon_sensors::log::Rec>>,
    /// Son `Metrics`'ten; RAM grafiği ölçeği (yoksa geçmişteki max).
    pub(super) ram_total_mb: u32,
}

thread_local! {
    pub(super) static HVIEW: std::cell::Cell<Option<histview::View>> = const { std::cell::Cell::new(None) };
    /// Tekerlek sonrası sorgu gecikmesi (art arda tekerlekte tek sorgu).
    static HTIMER: slint::Timer = slint::Timer::default();
    static WAIT_TIMER: slint::Timer = slint::Timer::default();
}

pub(super) fn hist_init(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Hist>();
    g.set_cards(ModelRc::new(VecModel::from(vec![MetricData::default(); 5])));
    g.set_pos(ModelRc::new(VecModel::from((0..5).collect::<Vec<i32>>())));
    hist_cards(ui, None, offset); // kart başlıkları baştan yerinde
    let w = ui.as_weak();
    g.on_move(move |card, to| {
        let Some(ui) = w.upgrade() else { return };
        let pos = ui.global::<Hist>().get_pos();
        let other = (0..pos.row_count()).find(|&i| pos.row_data(i) == Some(to));
        if let (Some(from), Some(other)) = (pos.row_data(card as usize), other) {
            pos.set_row_data(card as usize, to);
            pos.set_row_data(other, from);
        }
    });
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

/// Yanıt hiç gelmezse iskelet sonsuza dek kalmasın: süre dolunca `end`.
pub(super) fn wait_limit(
    timer: &'static std::thread::LocalKey<slint::Timer>,
    ui: &MainWindow,
    end: impl Fn(&MainWindow) + 'static,
) {
    let w = ui.as_weak();
    timer.with(|t| {
        t.start(slint::TimerMode::SingleShot, WAIT_MAX, move || {
            w.upgrade().inspect(&end);
        })
    });
}

pub(super) const WAIT_MAX: std::time::Duration =
    std::time::Duration::from_secs(if cfg!(test) { 1 } else { 10 });

/// Süren sorgudan yanıt çıkmadı: iskelet biter, varsa eski grafik soluk ve kendi ekseniyle kalır.
pub(super) fn hist_failed(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Hist>();
    if g.get_loading() || g.get_stale() {
        g.set_loading(false);
        g.set_status(tr("Veri alınamadı", "Could not load data").into());
    }
    // "şimdi" artık doğru olmayabilir
    if let Some(v) = HQ.with_borrow(|h| h.view) {
        hist_axis(ui, v, offset);
    }
}

/// Seçili aralığın metni + çip / Şimdi durumu.
pub(super) fn hist_labels(ui: &MainWindow, v: histview::View, offset: i64) {
    let g = ui.global::<Hist>();
    g.set_preset(v.preset);
    g.set_at_now(v.at_now(now_ms()));
    let [from, span, end] = view_text(v, offset);
    g.set_range(format!("{from} – {end}  ({span})").into());
}

/// Grafik altı: ekrandaki verinin aralığı (yeni sorgu sürerken seçilenden farklı olabilir).
fn hist_axis(ui: &MainWindow, v: histview::View, offset: i64) {
    let g = ui.global::<Hist>();
    let [from, span, end] = view_text(v, offset);
    g.set_axis_from(from.into());
    g.set_axis_span(span.into());
    g.set_axis_to(end.into());
}

/// Başlangıç, genişlik, bitiş.
fn view_text(v: histview::View, offset: i64) -> [String; 3] {
    let now = now_ms();
    let t = |ms: u64| fmt_time(ms, offset)[5..16].to_string();
    let end = if v.at_now(now) {
        tr("şimdi", "now").to_string()
    } else if fmt_time(v.from_ms, offset)[..10] == fmt_time(v.to_ms, offset)[..10] {
        fmt_time(v.to_ms, offset)[11..16].to_string()
    } else {
        t(v.to_ms)
    };
    [t(v.from_ms), histview::span_text(v.span()), end]
}

/// Görünüm aralığını sorgular (geçmiş + olaylar; olaylar bant için).
pub(super) fn hist_query(ui: &MainWindow, offset: i64) {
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
            let sent = c.send(&C2S::QueryHistory {
                from_ms: v.from_ms,
                to_ms: v.to_ms,
                points: histview::points(v.from_ms, v.to_ms, now, HIST_POINTS_MAX),
            });
            c.send(&C2S::QueryEvents {
                from_ms: v.from_ms,
                to_ms: v.to_ms,
            });
            sent
        })
    });
    let blank = HQ.with_borrow_mut(|h| {
        if sent {
            h.pending.push_back(false);
            h.rx.2.clear();
            h.asked = Some(v);
        }
        h.pts.iter().all(Option::is_none)
    });
    g.set_loading(blank);
    g.set_stale(!blank);
    g.set_status("".into());
    // Gönderilemediyse: ilk bağlantı sürüyorsa (uyarı yok) bekle, bağlanınca yeniden sorulur
    if sent || ui.get_status().is_empty() {
        wait_limit(&WAIT_TIMER, ui, move |ui| hist_failed(ui, offset));
    } else {
        hist_failed(ui, offset);
    }
}

/// Yanıt tamam: sıcaklık kovaları (tray'in dakikalık dosyası, ADR-0035) + çizim.
pub(super) fn hist_finish(ui: &MainWindow, offset: i64) {
    // Tek kova bile yok: servis yanıt vermedi (kayıtsız aralıkta boş kovalar gelir)
    if HQ.with_borrow(|h| h.rx.2.is_empty()) {
        return hist_failed(ui, offset);
    }
    HQ.with_borrow_mut(|h| {
        (h.from_ms, h.step_ms, h.pts) = std::mem::take(&mut h.rx);
        h.view = h.asked;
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
    let g = ui.global::<Hist>();
    g.set_loading(false);
    // Yanıt beklenirken tekerlekle başka aralığa geçildiyse çizilen artık seçili aralık değil
    g.set_stale(HQ.with_borrow(|h| h.view) != HVIEW.get());
    g.set_status(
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
pub(super) fn hist_draw(ui: &MainWindow, offset: i64) {
    let view = HQ.with_borrow(|h| h.view);
    if let Some(v) = view {
        hist_axis(ui, v, offset);
    }
    let bands = view.map(hist_bands).unwrap_or_default();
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
            // İki GPU'lu sistemde ikinci seri tümleşik adaptör, aksi halde en yüksek (ADR-0089)
            (
                1,
                1,
                false,
                if two_gpus(h) {
                    t(&|r| r.gpu2_pct.avg.map(|v| v / 100.0))
                } else {
                    t(&|r| r.gpu_pct.max.map(|v| v / 100.0))
                },
            ),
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

/// Görünümde ikinci adaptörün verisi var mı.
fn two_gpus(h: &HistRx) -> bool {
    h.temps.iter().flatten().any(|r| r.gpu2_pct.avg.is_some())
}

/// İki GPU serisinin adı.
pub(super) fn gpu_names() -> (&'static str, &'static str) {
    #[cfg(windows)]
    let hybrid = {
        static HYBRID: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *HYBRID.get_or_init(lowmon_sensors::hybrid)
    };
    #[cfg(not(windows))]
    let hybrid = false;
    if hybrid {
        (tr("Ayrık", "Discrete"), tr("Tümleşik", "Integrated"))
    } else {
        ("GPU 1", "GPU 2")
    }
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
        let range = match cursor.filter(|_| n > 0) {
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
        let gpu2_avg = avg(&mut recs().filter_map(|r| r.gpu2_pct.avg));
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
        [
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
                l0: if two_gpus(h) {
                    ln(gpu_names().0, pct(gpu_avg))
                } else {
                    ln(avg_s, pct(gpu_avg))
                }
                .into(),
                l1: if two_gpus(h) {
                    ln(gpu_names().1, pct(gpu2_avg))
                } else {
                    ln(max_s, pct(gpu_max))
                }
                .into(),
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
        ]
    });
    let model = g.get_cards();
    for (i, mut card) in cards.into_iter().enumerate() {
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
