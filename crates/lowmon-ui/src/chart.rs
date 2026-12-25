//! Grafik çizimi (ADR-0054): seriler tiny-skia ile fiziksel piksel boyutunda bir görüntüye çizilir.
//! Yeniden çizim yalnız yeni veride, boyut ya da tema değişince; hover çizgisi Slint katmanında.

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, PixmapMut, Stroke, Transform};

/// Nokta: x, y ∈ 0..1 (y yukarı); `None` çizgiyi koparır.
pub type Pt = Option<(f32, f32)>;

pub struct Line {
    pub pts: Vec<Pt>,
    /// `Style::series` indeksi.
    pub color: usize,
    /// Çizginin altı yarı saydam doldurulur.
    pub fill: bool,
}

/// Temadan gelen renkler (RGBA).
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Style {
    pub grid: [u8; 4],
    /// Olay bandı (alarm aralığı) zemini.
    pub band: [u8; 4],
    pub series: [[u8; 4]; 3],
    /// Sütun renkleri (AI panosu: sağlayıcı ya da token türü).
    pub bars: [[u8; 4]; 4],
}

/// Bir grafik yuvası: son seriler + boyut (boyut değişince aynı veriyle yeniden çizilir).
#[derive(Default)]
pub struct Slot {
    pub lines: Vec<Line>,
    /// Arka plan bantları: x0..x1 (0..1), çizgilerin altında.
    pub bands: Vec<(f32, f32)>,
    /// Sütunlar: (x0, x1, y0, y1) 0..1 (y yukarı), seri rengi; yığılmış sütun için y0 = alttakinin y1'i.
    pub bars: Vec<(f32, f32, f32, f32, usize)>,
    pub size: (u32, u32),
}

pub fn render(slot: &Slot, style: &Style) -> Image {
    let (w, h) = slot.size;
    if w < 2 || h < 2 {
        return Image::default();
    }
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    let Some(mut pm) = PixmapMut::from_bytes(buf.make_mut_bytes(), w, h) else {
        return Image::default();
    };
    let (wf, hf) = (w as f32, h as f32);
    for &(x0, x1) in &slot.bands {
        let (a, b) = (x0.clamp(0.0, 1.0) * wf, x1.clamp(0.0, 1.0) * wf);
        // En az 2 px: kısa alarm da görünsün
        if let Some(r) = tiny_skia::Rect::from_xywh(a, 0.0, (b - a).max(2.0), hf) {
            pm.fill_rect(r, &paint(style.band), Transform::identity(), None);
        }
    }
    for &(x0, x1, y0, y1, color) in &slot.bars {
        let (a, b) = (x0.clamp(0.0, 1.0) * wf, x1.clamp(0.0, 1.0) * wf);
        let (top, bot) = (
            (1.0 - y1.clamp(0.0, 1.0)) * hf,
            (1.0 - y0.clamp(0.0, 1.0)) * hf,
        );
        if let Some(r) = tiny_skia::Rect::from_xywh(a, top, (b - a).max(1.0), bot - top) {
            pm.fill_rect(
                r,
                &paint({
                    // 4 ve üstü = aynı rengin soluğu (seçili olmayan sütun)
                    let mut c = style.bars[color % 4];
                    if color >= 4 {
                        c[3] /= 4;
                    }
                    c
                }),
                Transform::identity(),
                None,
            );
        }
    }
    // Izgara: %25 adımlarla 3 yatay çizgi (piksel ortasına hizalı, keskin)
    let thin = Stroke {
        width: 1.0,
        ..Default::default()
    };
    let mut pb = PathBuilder::new();
    for k in 1..4 {
        let y = (hf * k as f32 / 4.0).floor() + 0.5;
        pb.move_to(0.0, y);
        pb.line_to(wf, y);
    }
    if let Some(p) = pb.finish() {
        pm.stroke_path(&p, &paint(style.grid), &thin, Transform::identity(), None);
    }
    // Çizgi kalınlığı DPI ile: 1,5 px @100 % ölçek ≈ yükseklikle orantılı değil, sabit oran
    let lw = (hf / 80.0).clamp(1.5, 2.5);
    let stroke = Stroke {
        width: lw,
        ..Default::default()
    };
    let map = |(x, y): (f32, f32)| (x * wf, lw / 2.0 + (1.0 - y.clamp(0.0, 1.0)) * (hf - lw));
    for line in &slot.lines {
        let c = style.series[line.color % 3];
        // Her kopuk parça ayrı alt yol; dolgu da parça başına tabana kapanır
        let (mut pb, mut fb) = (PathBuilder::new(), PathBuilder::new());
        let mut seg: Option<(f32, f32)> = None; // parça başı (x) ve son x
        for p in &line.pts {
            match (p, seg) {
                (Some(p), None) => {
                    let (x, y) = map(*p);
                    pb.move_to(x, y);
                    fb.move_to(x, hf);
                    fb.line_to(x, y);
                    seg = Some((x, x));
                }
                (Some(p), Some((x0, _))) => {
                    let (x, y) = map(*p);
                    pb.line_to(x, y);
                    fb.line_to(x, y);
                    seg = Some((x0, x));
                }
                (None, Some((_, x1))) => {
                    fb.line_to(x1, hf);
                    fb.close();
                    seg = None;
                }
                (None, None) => {}
            }
        }
        if let Some((_, x1)) = seg {
            fb.line_to(x1, hf);
            fb.close();
        }
        if line.fill
            && let Some(f) = fb.finish()
        {
            let a = [c[0], c[1], c[2], 40];
            pm.fill_path(
                &f,
                &paint(a),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        if let Some(p) = pb.finish() {
            pm.stroke_path(&p, &paint(c), &stroke, Transform::identity(), None);
        }
    }
    Image::from_rgba8_premultiplied(buf)
}

fn paint(c: [u8; 4]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(c[0], c[1], c[2], c[3]));
    p.anti_alias = true;
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_line_and_gap() {
        let style = Style {
            grid: [128, 128, 128, 40],
            band: [0, 0, 255, 255],
            series: [[255, 0, 0, 255]; 3],
            bars: [[255, 0, 0, 255]; 4],
        };
        let slot = Slot {
            lines: vec![Line {
                pts: vec![
                    Some((0.0, 0.5)),
                    Some((0.4, 0.5)),
                    None,
                    Some((0.6, 0.5)),
                    Some((1.0, 0.5)),
                ],
                color: 0,
                fill: true,
            }],
            bands: vec![(0.9, 1.0)],
            bars: vec![],
            size: (100, 40),
        };
        let img = render(&slot, &style);
        let px = img.to_rgba8_premultiplied().expect("buffer");
        let at = |x: usize, y: usize| px.as_slice()[y * 100 + x];
        // orta yükseklikte çizgi kırmızı, boşlukta (x = 50) yok
        assert!(at(20, 20).r > 200);
        assert!(at(50, 20).r < 50);
        // dolgu çizginin altında yarı saydam
        assert!(at(20, 35).a > 0 && at(20, 35).a < 100);
        // bant sağ uçta, çizgisiz satırda
        assert!(at(95, 5).b > 200 && at(95, 5).r < 50);
        // boş boyut → boş görüntü
        assert_eq!(render(&Slot::default(), &style).size().width, 0);
    }
}
