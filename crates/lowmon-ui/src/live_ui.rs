//! Canlı sekmesi: metrik kartları, grafikler, AI satırları.
use super::*;

thread_local! {
    static WAIT_TIMER: slint::Timer = slint::Timer::default();
}

/// AI bandı (ADR-0032); `None` = tray'de veri yok → band gizli.
pub(super) fn show_ai(ui: &MainWindow, a: Option<&AiUsage>, now: i64) {
    let Some(a) = a else {
        ui.set_ai_state(2);
        return;
    };
    ui.set_ai_state(1);
    ui.set_ai_rate(aitab::live_rate(now, local_offset_s()).into());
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

pub(super) fn show_metrics(ui: &MainWindow, m: &Metrics, offset: i64) {
    let back = ui.get_lm_state() == 2;
    ui.set_lm_state(1);
    let g = ui.global::<Live>();
    g.set_waiting(false);
    g.set_stale("".into());
    HQ.with(|h| h.borrow_mut().ram_total_mb = m.ram_total_mb);
    LAST_M.set((m.cores.len(), m.ram_total_mb));
    if back {
        // Servis yeniden açıldı: durduğu sıradaki sorgular boş dönmüştü
        live_refill(ui, offset);
        if ui.get_tab() == 1 {
            hist_query(ui, offset);
        }
    }
    graphs(ui, m, now_ms() / 1000);
    if ui.get_tab() == 0 {
        live_cards(ui, offset);
    }
}

/// Çizilecek örnek yoksa kayıt yanıtına kadar iskelet; bağlantı sorunu varken gösterilmez.
pub(super) fn live_wait(ui: &MainWindow, offset: i64) {
    if !ui.get_status().is_empty() || ui.get_lm_state() == 2 {
        return;
    }
    let old = now_ms() / 1000 - history::WINDOW_S;
    let empty = HIST.with_borrow(|(h, _)| h.iter().last().is_none_or(|s| s.ts_s < old));
    let g = ui.global::<Live>();
    g.set_waiting(ui.get_lm_state() == 0);
    g.set_loading(empty);
    wait_limit(&WAIT_TIMER, ui, move |ui| live_waited(ui, offset));
}

/// Beklenen veri gelmedi: iskelet biter, varsa eski grafik kalır.
fn live_waited(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Live>();
    if g.get_waiting() || g.get_loading() {
        live_stale(ui, offset);
    }
}

/// Grafiği kayıttan doldurur: bağlanınca, küçültmeden dönünce, servis yeniden açılınca.
pub(super) fn live_refill(ui: &MainWindow, offset: i64) {
    live_wait(ui, offset);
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

/// Canlı veri kesildi: çizgiler soluk kalır, sağ uçta "şimdi" yerine son örneğin saati yazar.
pub(super) fn live_stale(ui: &MainWindow, offset: i64) {
    let at = HIST.with_borrow(|(h, _)| h.iter().last().map(|s| s.ts_s * 1000));
    let text = at.map(|at| {
        let time = &fmt_time(at, offset)[11..16];
        format!("{} {time}", tr("son veri", "last data"))
    });
    let g = ui.global::<Live>();
    g.set_loading(false);
    g.set_waiting(false);
    g.set_stale(text.unwrap_or_default().into());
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

/// Dolgu yanıtı tamam: sıcaklık / GPU tray'in dakikalık dosyasından eklenir, grafik hemen çizilir.
pub(super) fn live_filled(ui: &MainWindow, offset: i64) {
    ui.global::<Live>().set_loading(false);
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
            s.gpu2_pct = r.gpu2_pct.avg.map(|v| v.round() as u8);
        }
    }
    HIST.with(|h| h.borrow_mut().0.merge(v));
    if ui.get_lm_state() == 2 {
        live_stale(ui, offset); // servis durmuş, kayıt yine de okundu
    } else {
        ui.global::<Live>().set_stale("".into());
    }
    if ui.get_tab() == 0 {
        live_show(ui, offset);
    }
}

/// Canlı'yı eldeki örneklerle çizer; veri kesikse sağ uç "şimdi" değil son örnektir.
pub(super) fn live_show(ui: &MainWindow, offset: i64) {
    let last = HIST.with_borrow(|(h, _)| h.iter().last().map(|s| s.ts_s));
    let stale = !ui.global::<Live>().get_stale().is_empty();
    live_lines(last.filter(|_| stale).unwrap_or(now_ms() / 1000));
    live_cards(ui, offset);
    render_range(ui, 0..LIVE_SLOTS);
}

/// İkinci adaptörün kullanımı; tray gibi ≈ 4 s'de bir sorgulanır (~2 ms), arada son değer kalır.
#[cfg(windows)]
fn second_gpu(now_s: u64) -> Option<u8> {
    use lowmon_sensors::SecondGpu;
    const EVERY_S: u64 = 4;
    thread_local! {
        static GPU2: std::cell::RefCell<Option<SecondGpu>> = std::cell::RefCell::new(SecondGpu::open());
        static LAST: std::cell::Cell<(u64, Option<u8>)> = const { std::cell::Cell::new((0, None)) };
    }
    let (at, last) = LAST.get();
    if now_s.abs_diff(at) < EVERY_S {
        return last;
    }
    let v = GPU2.with_borrow_mut(|g| g.as_mut()?.read().map(|v| v.min(100) as u8));
    LAST.set((now_s, v));
    v
}

#[cfg(not(windows))]
fn second_gpu(_: u64) -> Option<u8> {
    None
}

/// Örneği geçmişe ekler, Canlı görünürse 5 grafiği günceller (Metrics başına bir kez, ≈ 1 Hz).
pub(super) fn graphs(ui: &MainWindow, m: &Metrics, now_s: u64) {
    let sens = LAST_SENS.get().unwrap_or_default();
    let gpu2_pct = second_gpu(now_s);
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
            gpu2_pct,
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
pub(super) fn live_lines(now_s: u64) {
    HIST.with_borrow(|(h, _)| {
        let (disk, net) = live_scales(h);
        type F = fn(&Sample, f32) -> Option<f32>;
        // (yuva, seri rengi, dolgu, değer); `f32` = yuvanın ölçeği. Renk 2 = sıcaklık, ekseni 0..100 °C
        let lines: [(usize, usize, bool, F, f32); 11] = [
            (0, 0, true, |s, _| Some(s.cpu as f32 / 10_000.0), 1.0),
            (0, 2, false, |s, _| s.cpu_c.map(|t| t as f32 / 100.0), 1.0),
            (1, 0, true, |s, _| s.gpu_pct.map(|p| p as f32 / 100.0), 1.0),
            (
                1,
                1,
                false,
                |s, _| s.gpu2_pct.map(|p| p as f32 / 100.0),
                1.0,
            ),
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
pub(super) fn live_cards(ui: &MainWindow, offset: i64) {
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
    // İkinci kart yoksa alt satır da yok: aynı değer iki kez yazılmaz
    let two = s.is_some_and(|s| s.gpu2_pct.is_some());
    let gpu_line = |name: &str, p: Option<u8>| match p.filter(|_| two) {
        Some(p) => format!("{name} {p} %"),
        None => String::new(),
    };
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
                l0: match cores {
                    0 => String::new(), // ilk örnek gelmedi
                    n => format!("{n} {}", tr("çekirdek", "cores")),
                }
                .into(),
                ..card("CPU", pct(s.cpu as f32 / 10_000.0))
            },
            MetricData {
                temp: c(s.gpu_c).into(),
                l0: gpu_line(gpu_names().0, s.gpu_pct).into(),
                l1: gpu_line(gpu_names().1, s.gpu2_pct).into(),
                // İki kartta çalışan olan; `Option` sırasında None en küçük
                ..card(
                    "GPU",
                    s.gpu_pct
                        .max(s.gpu2_pct)
                        .map(|p| format!("{p} %"))
                        .unwrap_or_default(),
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
