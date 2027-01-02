//! GDI+ çizimi: blok ve balon resimleri, pencereye basma.
use super::*;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, SelectObject,
};

/// PixelFormat32bppPARGB (gdipluspixelformats.h; windows-sys'te yok)
const PARGB: i32 = 0x000E_200B;

/// GDI+ ile çizilmiş PARGB DIB, bellek DC'sine seçili.
pub(super) struct Image {
    pub(super) dc: HDC,
    bmp: *mut core::ffi::c_void,
    old: *mut core::ffi::c_void,
    pub(super) w: i32,
    pub(super) h: i32,
}

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: render'da oluşturulan nesneler, bir kez.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

/// `w`×`h` PARGB tampon ve bellek adresi; `dc`'nin sahipliğini alır (başarısızsa siler).
unsafe fn dib(dc: HDC, w: i32, h: i32) -> Option<(Image, *mut core::ffi::c_void)> {
    // SAFETY: çağıran geçerli bir bellek DC'si verir; yapılar yerel.
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // üstten aşağı
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bmp);
        Some((Image { dc, bmp, old, w, h }, bits))
    }
}

/// GDI+ nesnelerini Drop'ta siler (Status hataları sessiz: çizim olmaz, gösterge boş kalır).
struct Gp<T>(*mut T, unsafe extern "system" fn(*mut T) -> Status);

impl<T> Drop for Gp<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Gdip*Create ile alınmış, bir kez silinir.
            unsafe { (self.1)(self.0) };
        }
    }
}

/// `name` ailesi; yoksa genel sans serif. Çağıran `GdipDeleteFontFamily` ile bırakır.
pub(super) fn font_family(name: &str) -> *mut GpFontFamily {
    let mut fam = null_mut();
    // SAFETY: ad NUL sonlu, çıktı yerel.
    unsafe {
        if GdipCreateFontFamilyFromName(wide(name).as_ptr(), null_mut(), &mut fam) != Ok {
            GdipGetGenericFontFamilySansSerif(&mut fam);
        }
    }
    fam
}

/// Bir bloğu çizer. `fam`: `font_family`. `cols`: önceki sütun genişlikleri; ölçülenle büyütülüp geri yazılır (`columns`).
pub(super) fn draw(
    grid: &Grid,
    h: i32,
    dpi: u32,
    cfg: &Config,
    fam: *mut GpFontFamily,
    cols: &mut Vec<i32>,
) -> Option<Image> {
    let text: [Vec<Vec<u16>>; 2] = grid
        .rows
        .each_ref()
        .map(|r| r.iter().map(|c| c.text.encode_utf16().collect()).collect());
    // SAFETY: tüm GDI+/GDI nesneleri bu fonksiyonda (Gp/Image ile) sahiplenilir; tampon DIB'in.
    unsafe {
        let mut font = null_mut();
        let px = cfg.font_pt * dpi as f32 / 72.0;
        GdipCreateFont(fam, px, FontStyleRegular, UnitPixel, &mut font);
        let font = Gp(font, GdipDeleteFont);
        let mut fmt = null_mut();
        GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut fmt);
        let fmt = Gp(fmt, GdipDeleteStringFormat);
        if grid.right {
            GdipSetStringFormatAlign(fmt.0, StringAlignmentFar);
        }
        if font.0.is_null() || fmt.0.is_null() {
            return None;
        }

        // Ölçüm: ekran uyumlu DC üzerinde
        let dc = CreateCompatibleDC(null_mut());
        let mut g = null_mut();
        GdipCreateFromHDC(dc, &mut g);
        let g = Gp(g, GdipDeleteGraphics);
        GdipSetTextRenderingHint(g.0, TextRenderingHintAntiAliasGridFit);
        let big = RectF {
            X: 0.0,
            Y: 0.0,
            Width: 10_000.0,
            Height: 1_000.0,
        };
        let mut lh = 0f32;
        let measured = text.each_ref().map(|row| {
            row.iter()
                .map(|t| {
                    let mut b = RectF::default();
                    GdipMeasureString(
                        g.0,
                        t.as_ptr(),
                        t.len() as i32,
                        font.0,
                        &big,
                        fmt.0,
                        &mut b,
                        null_mut(),
                        null_mut(),
                    );
                    lh = lh.max(b.Height);
                    b.Width.ceil() as i32
                })
                .collect::<Vec<i32>>()
        });
        // Metinsiz blok (yalnız simge, ADR-0081): boş dizge 0 yükseklik ölçer, simge de 0 kalırdı
        if lh == 0.0 {
            lh = px * 4.0 / 3.0;
        }
        drop(g);
        *cols = columns([&measured[0], &measured[1]], cols);
        let pad = scale(3, dpi);
        let (bar_w, bar_gap) = (scale(2, dpi), scale(1, dpi));
        let n = grid.bars.len() as i32;
        let bars_w = if n > 0 {
            n * bar_w + (n - 1) * bar_gap + scale(4, dpi)
        } else {
            0
        };
        let col_gap = scale(cfg.col_gap_px, dpi);
        // simge: bir satır yüksekliğinin ~%110'u kare, metnin solunda
        let (isz, igap) = match grid.icon {
            Some(_) => (((1.1 * lh).round() as i32).min(h.max(1)), scale(5, dpi)),
            None => (0, 0),
        };
        // Sağa yaslı blokta sütunlar yalnız büyür (blok zıplamasın); simge metnin hemen soluna kayar
        // ("S —" gibi kısa metinde boşluk kalmasın). Blok genişliği değişmez.
        let slack = if grid.right {
            cols.first().map_or(0, |&c0| {
                let widest = measured.iter().filter_map(|m| m.first()).max();
                (c0 - widest.copied().unwrap_or(c0)).max(0)
            })
        } else {
            0
        };
        let ix = pad + slack;
        let w = cols.iter().sum::<i32>()
            + col_gap * (cols.len() as i32 - 1).max(0)
            + 2 * pad
            + isz
            + igap
            + bars_w;
        let h = h.max(1);

        let (img, bits) = dib(dc, w, h)?;

        let mut bitmap: *mut GpBitmap = null_mut();
        GdipCreateBitmapFromScan0(w, h, w * 4, PARGB, bits.cast(), &mut bitmap);
        let bitmap = Gp(bitmap.cast::<GpImage>(), GdipDisposeImage);
        let mut g = null_mut();
        GdipGetImageGraphicsContext(bitmap.0, &mut g);
        let g = Gp(g, GdipDeleteGraphics);
        GdipSetTextRenderingHint(g.0, TextRenderingHintAntiAliasGridFit);
        // Alfa 1: saydam görünür ama tıklanabilir (alfa 0 tıkları taskbar'a geçirir)
        GdipGraphicsClear(g.0, 0x0100_0000);
        let y0 = ((h as f32 - 2.0 * lh) / 2.0).max(0.0);
        for (r, (row, cells)) in text.iter().zip(&grid.rows).enumerate() {
            let mut x = pad + isz + igap + bars_w;
            for (c, (t, cell)) in row.iter().zip(cells).enumerate() {
                let mut brush: *mut GpSolidFill = null_mut();
                GdipCreateSolidFill(0xFF00_0000 | cell.rgb, &mut brush);
                let brush = Gp(brush.cast::<GpBrush>(), GdipDeleteBrush);
                let rect = RectF {
                    X: x as f32,
                    Y: y0 + r as f32 * lh,
                    Width: cols[c] as f32,
                    Height: lh,
                };
                GdipDrawString(
                    g.0,
                    t.as_ptr(),
                    t.len() as i32,
                    font.0,
                    &rect,
                    fmt.0,
                    brush.0,
                );
                x += cols[c] + col_gap;
            }
        }
        // Çekirdek çubukları en solda, iki satır boyunca; yük yoksa 1 px taban kalır
        let mut x = pad + isz + igap;
        let (top, bottom) = (y0 as i32 + pad, (y0 + 2.0 * lh) as i32 - pad);
        for &(level, rgb) in &grid.bars {
            let high = ((bottom - top) * i32::from(level.min(10)) / 10).max(bar_gap);
            let mut brush: *mut GpSolidFill = null_mut();
            GdipCreateSolidFill(0xFF00_0000 | rgb, &mut brush);
            let brush = Gp(brush.cast::<GpBrush>(), GdipDeleteBrush);
            GdipFillRectangleI(g.0, brush.0, x, bottom - high, bar_w, high);
            x += bar_w + bar_gap;
        }
        // Maskesi olmayan sağlayıcı: simge yerine baş harf
        if let Some(ic) = grid.icon.filter(|i| i.provider.mask().is_none()) {
            let letter: Vec<u16> = ic.provider.name()[..1].encode_utf16().collect();
            let mut brush: *mut GpSolidFill = null_mut();
            GdipCreateSolidFill(0xFF00_0000 | ic.rgb, &mut brush);
            let brush = Gp(brush.cast::<GpBrush>(), GdipDeleteBrush);
            GdipSetStringFormatAlign(fmt.0, StringAlignmentCenter);
            let rect = RectF {
                X: ix as f32,
                Y: y0 + lh * 0.5,
                Width: isz as f32,
                Height: lh,
            };
            GdipDrawString(
                g.0,
                letter.as_ptr(),
                letter.len() as i32,
                font.0,
                &rect,
                fmt.0,
                brush.0,
            );
        }
        drop(g); // flush → bits
        drop(bitmap);
        if let Some((mask, rgb, wave)) = grid
            .icon
            .and_then(|i| Some((i.provider.mask()?, i.rgb, i.wave)))
        {
            /// Antigravity orijinal logo renkleri (icon.ico): mavi → yeşil → sarı → mercan-kırmızı → mor → mavi.
            const AG_WAVE: [u32; 16] = [
                0x3988FC, 0x3D9AE8, 0x45B0C6, 0x52C088, 0x7DC064, 0xC5BB3D, 0xE6B132, 0xF5A72B,
                0xF38136, 0xF05540, 0xDF5B5C, 0xB86A8E, 0x8F75C2, 0x6A7FE0, 0x4E85F2, 0x3C88FA,
            ];
            // Sağlayıcı simgesi: 64×64 alfa maskesi, alan ortalamasıyla isz×isz'e indirilir ve
            // PARGB (önceden çarpılmış) olarak doğrudan DIB'e yazılır.
            let px = bits.cast::<u32>();
            let (y0, span) = ((h - isz) / 2, (isz.max(1) as usize) * 8);
            for dy in 0..isz {
                for dx in 0..isz {
                    let (sx0, sy0) = (dx * 64 / isz, dy * 64 / isz);
                    let (sx1, sy1) = (
                        (((dx + 1) * 64 / isz).max(sx0 + 1)),
                        ((dy + 1) * 64 / isz).max(sy0 + 1),
                    );
                    let (mut sum, mut n) = (0u32, 0u32);
                    for sy in sy0..sy1.min(64) {
                        for sx in sx0..sx1.min(64) {
                            sum += mask[(sy * 64 + sx) as usize] as u32;
                            n += 1;
                        }
                    }
                    let px_rgb = match wave {
                        Some(phase) => {
                            let idx = (((dx * 5 + (isz - 1 - dy) * 3) as usize * 8) / span
                                + (phase as usize * 2))
                                & 15;
                            AG_WAVE[idx]
                        }
                        None => rgb,
                    };
                    let ch = |sh: u32| (px_rgb >> sh & 0xFF) as f32;
                    let a = sum as f32 / (255.0 * n.max(1) as f32);
                    let q = |c: f32| (c * a).round() as u32;
                    let v = q(255.0) << 24 | q(ch(16)) << 16 | q(ch(8)) << 8 | q(ch(0));
                    // (ix+dx, y0+dy) bitmap sınırları içinde (slack ≤ cols[0] → w ≥ ix + isz, h ≥ isz); üstteki SAFETY geçerli
                    *px.add(((y0 + dy) * w + ix + dx) as usize) = v;
                }
            }
        }
        // Sayaçlar (ADR-0082): simgenin üstünde üç sabit yuva, blok genişlemez
        if let Some(ic) = grid.icon.filter(|i| i.counts.iter().any(|&(n, _)| n > 0)) {
            let mut bitmap: *mut GpBitmap = null_mut();
            GdipCreateBitmapFromScan0(w, h, w * 4, PARGB, bits.cast(), &mut bitmap);
            let bitmap = Gp(bitmap.cast::<GpImage>(), GdipDisposeImage);
            let mut g = null_mut();
            GdipGetImageGraphicsContext(bitmap.0, &mut g);
            let g = Gp(g, GdipDeleteGraphics);
            GdipSetTextRenderingHint(g.0, TextRenderingHintAntiAliasGridFit);
            let mut small = null_mut();
            GdipCreateFont(fam, px * 0.75, FontStyleBold, UnitPixel, &mut small);
            let small = Gp(small, GdipDeleteFont);
            GdipSetStringFormatAlign(fmt.0, StringAlignmentCenter);
            let slot = (isz + igap) as f32 / 3.0;
            let high = px;
            let y = ((h - isz) as f32 / 2.0 - high + 2.0).max(0.0);
            for (k, &(n, rgb)) in ic.counts.iter().enumerate().filter(|(_, c)| c.0 > 0) {
                let mut brush: *mut GpSolidFill = null_mut();
                GdipCreateSolidFill(0xFF00_0000 | rgb, &mut brush);
                let brush = Gp(brush.cast::<GpBrush>(), GdipDeleteBrush);
                let t = [u16::from(b'0' + n.min(9))];
                let rect = RectF {
                    X: ix as f32 + slot * k as f32 - slot,
                    Y: y,
                    Width: slot * 3.0,
                    Height: high,
                };
                GdipDrawString(g.0, t.as_ptr(), 1, small.0, &rect, fmt.0, brush.0);
            }
        }
        // Hesap rozeti (ADR-0059): maske DIB'e doğrudan yazıldığından üstüne ayrı GDI+ geçişiyle
        if let Some((badge, rgb)) = grid.icon.and_then(|i| Some((i.badge?, i.rgb))) {
            let mut bitmap: *mut GpBitmap = null_mut();
            GdipCreateBitmapFromScan0(w, h, w * 4, PARGB, bits.cast(), &mut bitmap);
            let bitmap = Gp(bitmap.cast::<GpImage>(), GdipDisposeImage);
            let mut g = null_mut();
            GdipGetImageGraphicsContext(bitmap.0, &mut g);
            let g = Gp(g, GdipDeleteGraphics);
            GdipSetTextRenderingHint(g.0, TextRenderingHintAntiAliasGridFit);
            let mut small = null_mut();
            GdipCreateFont(fam, px * 0.85, FontStyleBold, UnitPixel, &mut small);
            let small = Gp(small, GdipDeleteFont);
            let mut brush: *mut GpSolidFill = null_mut();
            GdipCreateSolidFill(0xFF00_0000 | rgb, &mut brush);
            let brush = Gp(brush.cast::<GpBrush>(), GdipDeleteBrush);
            GdipSetStringFormatAlign(fmt.0, StringAlignmentFar);
            let t: Vec<u16> = badge.to_string().encode_utf16().collect();
            // Simge karesinin sağ alt köşesi, biraz dışa taşar (kıvılcımın üstünü örtmesin)
            let rect = RectF {
                X: (ix + isz / 2) as f32,
                Y: (h - isz) as f32 / 2.0 + isz as f32 * 0.45,
                Width: (isz / 2 + igap) as f32,
                Height: isz as f32 * 0.7,
            };
            GdipDrawString(
                g.0,
                t.as_ptr(),
                t.len() as i32,
                small.0,
                &rect,
                fmt.0,
                brush.0,
            );
        }
        Some(img)
    }
}

/// Konuşma balonu (ADR-0034, ADR-0056, ADR-0069): yarı saydam yuvarlatılmış kutu + sağ altta bloğa bakan kuyruk, `\n` ile çok satır.
/// `edge`: kenar rengi 0xRRGGBB (durum vurgusu, ADR-0051); yoksa temanın ince kenarı. `min_w`: en az genişlik (px, ADR-0067).
/// `badge`: sağ üst köşede hesap harfi (ADR-0071).
/// `bg_alpha`: zemin alfası.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_bubble(
    line: &Line,
    edge: Option<u32>,
    dpi: u32,
    cfg: &Config,
    fam: *mut GpFontFamily,
    min_w: i32,
    bg_alpha: u8,
    badge: Option<char>,
) -> Option<Image> {
    let text: Vec<u16> = line.text.encode_utf16().collect();
    // SAFETY: tüm GDI+/GDI nesneleri bu fonksiyonda (Gp/Image ile) sahiplenilir; tampon DIB'in.
    unsafe {
        let mut font = null_mut();
        GdipCreateFont(
            fam,
            cfg.ai.bubble_pt.unwrap_or(cfg.font_pt) * dpi as f32 / 72.0,
            FontStyleRegular,
            UnitPixel,
            &mut font,
        );
        let font = Gp(font, GdipDeleteFont);
        let mut fmt = null_mut();
        GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut fmt);
        let fmt = Gp(fmt, GdipDeleteStringFormat);
        if font.0.is_null() || fmt.0.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(null_mut());
        let mut g = null_mut();
        GdipCreateFromHDC(dc, &mut g);
        let g = Gp(g, GdipDeleteGraphics);
        GdipSetTextRenderingHint(g.0, TextRenderingHintAntiAliasGridFit);
        let big = RectF {
            X: 0.0,
            Y: 0.0,
            Width: 10_000.0,
            Height: 1_000.0,
        };
        let mut b = RectF::default();
        GdipMeasureString(
            g.0,
            text.as_ptr(),
            text.len() as i32,
            font.0,
            &big,
            fmt.0,
            &mut b,
            null_mut(),
            null_mut(),
        );
        drop(g);
        let (pad_x, pad_y) = (scale(8, dpi), scale(3, dpi));
        let (tail, d) = (scale(6, dpi), scale(12, dpi) as f32); // kuyruk yüksekliği, köşe çapı
        let (tw, th) = (b.Width.ceil() as i32, b.Height.ceil() as i32);
        let mark = scale(16, dpi); // hesap harfinin dairesi
        let side = badge.map_or(0, |_| mark); // sağda ona ayrılan yer
        let (w, body) = ((tw + 2 * pad_x + side).max(min_w), th + 2 * pad_y);
        let h = body + tail;

        let (img, bits) = dib(dc, w, h)?;
        let mut bitmap: *mut GpBitmap = null_mut();
        GdipCreateBitmapFromScan0(w, h, w * 4, PARGB, bits.cast(), &mut bitmap);
        let bitmap = Gp(bitmap.cast::<GpImage>(), GdipDisposeImage);
        let mut g = null_mut();
        GdipGetImageGraphicsContext(bitmap.0, &mut g);
        let g = Gp(g, GdipDeleteGraphics);
        GdipSetSmoothingMode(g.0, SmoothingModeAntiAlias);
        GdipSetTextRenderingHint(g.0, TextRenderingHintAntiAliasGridFit);
        GdipGraphicsClear(g.0, 0); // tam saydam; pencere zaten tıklamayı geçirir

        // Gövde: saat yönünde dört köşe yayı; alt kenarda sağ köşeden sonra kuyruk üçgeni.
        let mut path = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let path = Gp(path, GdipDeletePath);
        let (r, bt) = (w as f32 - 1.0, body as f32 - 1.0);
        GdipAddPathArc(path.0, 0.0, 0.0, d, d, 180.0, 90.0);
        GdipAddPathArc(path.0, r - d, 0.0, d, d, 270.0, 90.0);
        GdipAddPathArc(path.0, r - d, bt - d, d, d, 0.0, 90.0);
        let tx = r - d / 2.0 - tail as f32; // kuyruğun sağ ucu
        GdipAddPathLine(path.0, tx, bt, tx - tail as f32 / 2.0, bt + tail as f32);
        GdipAddPathLine(
            path.0,
            tx - tail as f32 / 2.0,
            bt + tail as f32,
            tx - tail as f32,
            bt,
        );
        GdipAddPathArc(path.0, 0.0, bt - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path.0);
        // yarı saydam (arkası görünsün); koyu temada koyu, açık temada açık zemin
        let (bg, thin) = body_colors();
        let mut fill: *mut GpSolidFill = null_mut();
        GdipCreateSolidFill(u32::from(bg_alpha) << 24 | bg, &mut fill);
        let fill = Gp(fill.cast::<GpBrush>(), GdipDeleteBrush);
        GdipFillPath(g.0, fill.0, path.0);
        // ince kenar: koyu masaüstünde / koyu pencere üstünde balon seçilsin; durum vurgusu 2 px
        let (edge, width) = match edge {
            Some(rgb) => (0xFF00_0000 | rgb, scale(2, dpi) as f32),
            None => (thin, 1.0),
        };
        let mut pen = null_mut();
        GdipCreatePen1(edge, width, UnitPixel, &mut pen);
        let pen = Gp(pen, GdipDeletePen);
        GdipDrawPath(g.0, pen.0, path.0);

        let mut brush: *mut GpSolidFill = null_mut();
        GdipCreateSolidFill(0xFF00_0000 | line.rgb, &mut brush);
        let brush = Gp(brush.cast::<GpBrush>(), GdipDeleteBrush);
        let rect = RectF {
            X: pad_x as f32,
            Y: pad_y as f32,
            Width: tw as f32,
            Height: th as f32,
        };
        GdipDrawString(
            g.0,
            text.as_ptr(),
            text.len() as i32,
            font.0,
            &rect,
            fmt.0,
            brush.0,
        );
        if let Some(c) = badge {
            let m = mark as f32;
            let gap = scale(4, dpi) as f32;
            let rect = RectF {
                X: w as f32 - m - gap,
                Y: gap,
                Width: m,
                Height: m,
            };
            let mut disc: *mut GpSolidFill = null_mut();
            GdipCreateSolidFill(thin, &mut disc);
            let disc = Gp(disc.cast::<GpBrush>(), GdipDeleteBrush);
            GdipFillEllipse(g.0, disc.0, rect.X, rect.Y, m, m);
            let mut small = null_mut();
            GdipCreateFont(fam, m * 0.7, FontStyleBold, UnitPixel, &mut small);
            let small = Gp(small, GdipDeleteFont);
            GdipSetStringFormatAlign(fmt.0, StringAlignmentCenter);
            GdipSetStringFormatLineAlign(fmt.0, StringAlignmentCenter);
            let t: Vec<u16> = c.to_string().encode_utf16().collect();
            GdipDrawString(
                g.0,
                t.as_ptr(),
                t.len() as i32,
                small.0,
                &rect,
                fmt.0,
                brush.0,
            );
        }
        drop(g); // flush → bits
        drop(bitmap);
        Some(img)
    }
}

/// Balon ve panelin temaya göre zemini (0xRRGGBB) ve ince kenarı (ARGB).
fn body_colors() -> (u32, u32) {
    if light_theme() {
        (0x00F3_F3F3, 0x4000_0000)
    } else {
        (0x002B_2B2B, 0x50FF_FFFF)
    }
}

/// Oturum paneli (ADR-0068): satırlar sütun hizalı; `hover` numaralı oturumun satırları vurgulu. Zemin opak:
/// balonun şeffaflığında arkadaki yazı satırlara karışıyordu.
pub(super) fn draw_rows(
    rows: &[PanelRow],
    hover: Option<usize>,
    dpi: u32,
    cfg: &Config,
    fam: *mut GpFontFamily,
) -> Option<(Image, Hit)> {
    let px = |v| scale(v, dpi);
    let utf16 = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    // SAFETY: tüm GDI+/GDI nesneleri bu fonksiyonda (Gp/Image ile) sahiplenilir; tampon DIB'in.
    unsafe {
        let size = cfg.ai.bubble_pt.unwrap_or(cfg.font_pt) * dpi as f32 / 72.0;
        let font = |style| {
            let mut f = null_mut();
            GdipCreateFont(fam, size, style, UnitPixel, &mut f);
            Gp(f, GdipDeleteFont)
        };
        let (regular, bold) = (font(FontStyleRegular), font(FontStyleBold));
        let mut fmt = null_mut();
        GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut fmt);
        let fmt = Gp(fmt, GdipDeleteStringFormat);
        if regular.0.is_null() || bold.0.is_null() || fmt.0.is_null() {
            return None;
        }
        GdipSetStringFormatLineAlign(fmt.0, StringAlignmentCenter);
        // simge ve yalnız dikkat isteyen satırın başlığı kalın
        let font_of = |r: &PanelRow, k| {
            if k == 0 || k == 1 && r.accent.is_some() {
                bold.0
            } else {
                regular.0
            }
        };

        let dc = CreateCompatibleDC(null_mut());
        let mut g = null_mut();
        GdipCreateFromHDC(dc, &mut g);
        let g = Gp(g, GdipDeleteGraphics);
        GdipSetTextRenderingHint(g.0, TextRenderingHintAntiAliasGridFit);
        let big = RectF {
            X: 0.0,
            Y: 0.0,
            Width: 10_000.0,
            Height: 1_000.0,
        };
        let (mut cols, mut lh) = ([0i32; 5], 0);
        let mut wide = 0; // en uzun alt ajan metni
        for r in rows {
            // ipucu da ölçülür: fare gelince panel genişlemesin
            let hint = (3, r.hint.as_str());
            let cells = r.cells.iter().map(|c| c.text.as_str()).enumerate();
            for (k, t) in cells.chain([hint]).filter(|(_, t)| !t.is_empty()) {
                let (t, mut b) = (utf16(t), RectF::default());
                GdipMeasureString(
                    g.0,
                    t.as_ptr(),
                    t.len() as i32,
                    font_of(r, k),
                    &big,
                    fmt.0,
                    &mut b,
                    null_mut(),
                    null_mut(),
                );
                let w = b.Width.ceil() as i32;
                let col = if r.agent && k == 1 {
                    &mut wide
                } else {
                    &mut cols[k]
                };
                *col = (*col).max(w);
                lh = lh.max(b.Height.ceil() as i32);
            }
        }
        drop(g);
        let (pad_x, pad_y, gap) = (px(12), px(6), px(8));
        cols[2] = cols[2].max(wide - cols[1] - gap);
        let height = |r: &PanelRow| {
            let (min, air) = if r.agent { (22, 4) } else { (28, 8) };
            px(min).max(lh + px(air)) // büyük yazı boyunda satır da büyür
        };
        let used = cols.iter().filter(|&&c| c > 0).count() as i32;
        let w = cols.iter().sum::<i32>() + gap * (used - 1).max(0) + 2 * pad_x;
        let h = rows.iter().map(height).sum::<i32>() + 2 * pad_y;
        let (img, bits) = dib(dc, w, h)?;
        let mut bitmap: *mut GpBitmap = null_mut();
        GdipCreateBitmapFromScan0(w, h, w * 4, PARGB, bits.cast(), &mut bitmap);
        let bitmap = Gp(bitmap.cast::<GpImage>(), GdipDisposeImage);
        let mut g = null_mut();
        GdipGetImageGraphicsContext(bitmap.0, &mut g);
        let g = Gp(g, GdipDeleteGraphics);
        GdipSetSmoothingMode(g.0, SmoothingModeAntiAlias);
        GdipSetTextRenderingHint(g.0, TextRenderingHintAntiAliasGridFit);
        GdipGraphicsClear(g.0, 0);

        let brush = |argb: u32| {
            let mut b: *mut GpSolidFill = null_mut();
            GdipCreateSolidFill(argb, &mut b);
            Gp(b.cast::<GpBrush>(), GdipDeleteBrush)
        };
        // yuvarlatılmış dikdörtgen; `d`: köşe çapı
        let rounded = |x: i32, y: i32, w: i32, h: i32, d: i32| {
            let mut p = null_mut();
            GdipCreatePath(FillModeAlternate, &mut p);
            let p = Gp(p, GdipDeletePath);
            let [x, y, w, h, d] = [x, y, w - 1, h - 1, d].map(|v| v as f32);
            let (r, b) = (x + w - d, y + h - d);
            GdipAddPathArc(p.0, x, y, d, d, 180.0, 90.0);
            GdipAddPathArc(p.0, r, y, d, d, 270.0, 90.0);
            GdipAddPathArc(p.0, r, b, d, d, 0.0, 90.0);
            GdipAddPathArc(p.0, x, b, d, d, 90.0, 90.0);
            GdipClosePathFigure(p.0);
            p
        };
        let (bg, thin) = body_colors();
        let soft = thin & 0x00FF_FFFF | 0x1800_0000;
        let body = rounded(0, 0, w, h, px(16));
        GdipFillPath(g.0, brush(0xFF00_0000 | bg).0, body.0);
        let mut pen = null_mut();
        GdipCreatePen1(thin, 1.0, UnitPixel, &mut pen);
        let pen = Gp(pen, GdipDeletePen);
        GdipDrawPath(g.0, pen.0, body.0);

        // vurgu: oturum ve alt ajanları tek parça
        let inset = px(4);
        let mut y = pad_y;
        let (mut from, mut to) = (None, 0);
        for r in rows {
            let next = y + height(r);
            if r.key != 0 && hover == Some(r.key) {
                from.get_or_insert(y);
                to = next;
            }
            y = next;
        }
        if let Some(y) = from {
            let pill = rounded(inset, y, w - 2 * inset, to - y, px(8));
            GdipFillPath(g.0, brush(soft).0, pill.0);
        }

        let mut hit = Vec::with_capacity(rows.len());
        let mut y = pad_y;
        for r in rows {
            let row_h = height(r);
            if r.rule {
                GdipFillRectangleI(g.0, brush(soft).0, pad_x, y, w - 2 * pad_x, px(1));
            }
            if let Some(rgb) = r.accent {
                let bar = brush(0xFF00_0000 | rgb);
                GdipFillRectangleI(g.0, bar.0, inset, y + inset, px(3), row_h - 2 * inset);
            }
            let mut x = pad_x;
            for (k, cell) in r.cells.iter().enumerate().filter(|(k, _)| cols[*k] > 0) {
                let hinted = k == 3 && r.key != 0 && hover == Some(r.key) && !r.hint.is_empty();
                let t = utf16(if hinted { &r.hint } else { &cell.text });
                let align = match k {
                    0 => StringAlignmentCenter,
                    3 => StringAlignmentFar,
                    _ => StringAlignmentNear,
                };
                GdipSetStringFormatAlign(fmt.0, align);
                let over = if r.agent && k == 1 { gap + cols[2] } else { 0 };
                let rect = RectF {
                    X: x as f32,
                    Y: y as f32,
                    Width: (cols[k] + over) as f32,
                    Height: row_h as f32,
                };
                GdipDrawString(
                    g.0,
                    t.as_ptr(),
                    t.len() as i32,
                    font_of(r, k),
                    &rect,
                    fmt.0,
                    brush(0xFF00_0000 | cell.rgb).0,
                );
                x += cols[k] + gap;
            }
            y += row_h;
            hit.push((y, r.key));
        }
        drop(g); // flush → bits
        drop(bitmap);
        let hit = Hit {
            top: pad_y,
            rows: hit,
        };
        Some((img, hit))
    }
}

/// Resmi blok penceresine basar (konum değişmez).
pub(super) fn blit(hwnd: HWND, img: &Image) -> bool {
    blit_at(hwnd, img, None)
}

/// Resmi pencereye basar; `dst`: pencerenin yeni ekran konumu.
pub(super) fn blit_at(hwnd: HWND, img: &Image, dst: Option<POINT>) -> bool {
    let size = SIZE {
        cx: img.w,
        cy: img.h,
    };
    let src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    // SAFETY: kendi penceremiz; `img.dc` resim yaşadıkça geçerli, yapılar yerel.
    unsafe {
        UpdateLayeredWindow(
            hwnd,
            null_mut(),
            dst.as_ref().map_or(null(), |p| p),
            &size,
            img.dc,
            &src,
            0,
            &blend,
            ULW_ALPHA,
        ) != 0
    }
}
