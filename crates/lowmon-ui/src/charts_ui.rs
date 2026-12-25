//! Grafik yuvaları: boyut, tema, çizim, imleç metni (ADR-0054).
use super::*;

/// Grafik yuvalarını kurar: görüntü modeli, kart modeli, boyut / tema kancaları.
pub(super) fn charts_init(ui: &MainWindow) {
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
        bars: [
            rgba(t.get_p0()),
            rgba(t.get_p1()),
            rgba(t.get_p2()),
            rgba(t.get_p3()),
        ],
    };
    CHARTS.with_borrow_mut(|(_, s)| *s = style);
}

pub(super) fn render_slot(ui: &MainWindow, i: usize) {
    let img = CHARTS.with_borrow(|(slots, style)| slots.get(i).map(|s| chart::render(s, style)));
    if let Some(img) = img {
        ui.global::<Charts>().get_img().set_row_data(i, img);
    }
}

/// Görünmeyen sekmelerin grafik tamponlarını bırakır (bellek); dönüşte yeniden çizilir.
pub(super) fn drop_hidden(ui: &MainWindow, tab: i32) {
    let keep = match tab {
        0 => 0..LIVE_SLOTS,
        1 => HIST_SLOT0..HIST_END,
        2 => PROC_SLOT..AI_SLOT,
        3 => AI_SLOT..SLOTS,
        _ => 0..0,
    };
    let img = ui.global::<Charts>().get_img();
    for i in (0..SLOTS).filter(|i| !keep.contains(i)) {
        img.set_row_data(i, slint::Image::default());
    }
}

pub(super) fn render_range(ui: &MainWindow, r: std::ops::Range<usize>) {
    for i in r {
        render_slot(ui, i);
    }
}

pub(super) fn bump_hover(ui: &MainWindow) {
    let g = ui.global::<Hover>();
    g.set_rev(g.get_rev().wrapping_add(1));
}

/// Grafik hover kutucuğu (`Chart.kind`): 20 AI limit grafiği. Canlı / Geçmiş kartları `MetricData.tip` kullanır.
pub(super) fn hover_text(kind: i32, frac: f32, offset: i64) -> String {
    match kind {
        20 => aitab::hover_text(frac, offset),
        _ => String::new(),
    }
}

pub(super) fn clear_graphs(ui: &MainWindow) {
    HIST.with(|h| h.borrow_mut().0.clear());
    CHARTS
        .with_borrow_mut(|(slots, _)| slots[..LIVE_SLOTS].iter_mut().for_each(|s| s.lines.clear()));
    render_range(ui, 0..LIVE_SLOTS);
}
