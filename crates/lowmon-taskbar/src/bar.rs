//! Win32 tarafı: taskbar bulma, alt pencere, olay kancası, GDI+ çizim.
use crate::{
    Bubble, Config, EV_BUBBLE, EV_LEFT, EV_MOVED, EV_RIGHT, Grid, Line, Monitor, anchor,
    bubble_bg_alpha, columns, ease, lift, pick, scale, widget,
};
use std::cell::OnceCell;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
    Graphics::{
        Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
            CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
            EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
            MONITORINFO, MonitorFromWindow, ScreenToClient, SelectObject,
        },
        GdiPlus::*,
    },
    System::{
        LibraryLoader::GetModuleHandleW,
        Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
    },
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
            SetThreadDpiAwarenessContext,
        },
        WindowsAndMessaging::*,
    },
};

/// Sahip pencere + mesaj; pencere yordamı ve olay kancası buradan okur.
// shortcut: süreç başına tek `Bar` (statik sahip / izleme listesi); ikinci `Bar` gerekirse pencere başına veri
static OWNER: AtomicUsize = AtomicUsize::new(0);
static MSG: AtomicU32 = AtomicU32::new(0);
/// İzlenen pencereler: blokların taskbar'ları + bildirim alanları (en çok 4 taskbar)
static WATCH: [AtomicUsize; 8] = [const { AtomicUsize::new(0) }; 8];
/// Bekleyen EV_MOVED (animasyon sırasında yüzlerce olay → tek mesaj)
static MOVED: AtomicBool = AtomicBool::new(false);

const CLASS: &str = "LowMonitorTaskbar";
/// İmleç "çalışıyor" balonunun üstündeyken balonun tamamının opaklığı (~%20, ADR-0069)
const HOVER_ALPHA: u8 = 51;
/// PixelFormat32bppPARGB (gdipluspixelformats.h; windows-sys'te yok)
const PARGB: i32 = 0x000E_200B;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// `lp` = blok numarası (tıklamalar); `EV_MOVED`'da 0.
fn post(ev: usize, block: isize) {
    // SAFETY: sahip yok olduysa PostMessage yalnız başarısız döner.
    unsafe {
        PostMessageW(
            OWNER.load(Ordering::Relaxed) as HWND,
            MSG.load(Ordering::Relaxed),
            ev,
            block,
        )
    };
}

/// Balon penceresinin `GWLP_USERDATA`'sı (bloklarda blok numarası, ≥ 0).
const BUBBLE_DATA: isize = -1;

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: GWLP_USERDATA'ya `attach` blok numarasını, balon `BUBBLE_DATA` yazar.
    let data = || unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    match msg {
        // Tık taskbar'ı (explorer) öne almasın
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONUP if data() == BUBBLE_DATA => {
            post(EV_BUBBLE, 0);
            0
        }
        WM_RBUTTONUP if data() == BUBBLE_DATA => 0,
        WM_LBUTTONUP => {
            post(EV_LEFT, data());
            0
        }
        WM_RBUTTONUP => {
            post(EV_RIGHT, data());
            0
        }
        // SAFETY: işlenmeyen mesajlar varsayılan işleyiciye.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    obj: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let h = hwnd as usize;
    if obj == OBJID_WINDOW
        && h != 0
        && WATCH.iter().any(|w| w.load(Ordering::Relaxed) == h)
        && !MOVED.swap(true, Ordering::Relaxed)
    {
        post(EV_MOVED, 0);
    }
}

/// Worker thread'den: widget konumu değişti → sahibe tek bir `EV_MOVED` (animasyon olaylarıyla birleşir).
fn widget_moved() {
    if !MOVED.swap(true, Ordering::Relaxed) {
        post(EV_MOVED, 0);
    }
}

/// Bu kapsamda thread per-monitor-v2: taskbar (explorer) PMv2, koordinat/DPI gerçek piksel olsun.
/// Tray süreci DPI-habersiz kalır (menü/ikon değişmez).
struct Pmv2(DPI_AWARENESS_CONTEXT);

impl Pmv2 {
    fn enter() -> Self {
        // SAFETY: yalnız bu thread'in bağlamı; Drop'ta geri alınır.
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for Pmv2 {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: önceki bağlam geri yüklenir.
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

/// `HKCU\<key>` altındaki DWORD değer; yoksa / okunamazsa `None`.
fn reg_dword(key: &str, name: &str) -> Option<u32> {
    let mut v: u32 = 0;
    let mut n = size_of::<u32>() as u32;
    // SAFETY: v/n geçerli; dizgeler NUL sonlu.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut v).cast(),
            &mut n,
        )
    };
    (r == 0).then_some(v)
}

/// Taskbar açık temada mı (`SystemUsesLightTheme`); okunamazsa koyu.
pub fn light_theme() -> bool {
    reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "SystemUsesLightTheme",
    )
    .is_some_and(|v| v != 0)
}

/// Widget çakışması olabilir mi: Win11 taskbar sola hizalı (`TaskbarAl = 0`) ve widget kapalı
/// değil (`TaskbarDa` yoksa varsayılan = açık). Hayırsa UI Automation hiç yüklenmez.
fn widget_possible() -> bool {
    let adv = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    reg_dword(adv, "TaskbarAl") == Some(0) && reg_dword(adv, "TaskbarDa") != Some(0)
}

fn class_is(hwnd: HWND, names: &[&str]) -> bool {
    let mut buf = [0u16; 64];
    // SAFETY: buf 64 öğe.
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) }.max(0) as usize;
    let cls = String::from_utf16_lossy(&buf[..n]);
    names.contains(&cls.as_str())
}

/// `sel` monitörünün taskbar'ı; o monitör ya da taskbar'ı yoksa null.
fn find_taskbar(sel: Monitor, base: Monitor) -> HWND {
    unsafe extern "system" fn mon(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> i32 {
        let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        // SAFETY: lp = &mut Vec, EnumDisplayMonitors süresince yaşar.
        unsafe {
            if GetMonitorInfoW(m, &mut mi) != 0 {
                (*(lp as *mut Vec<(HMONITOR, i32, bool)>)).push((
                    m,
                    mi.rcMonitor.left,
                    mi.dwFlags & MONITORINFOF_PRIMARY != 0,
                ));
            }
        }
        1
    }
    unsafe extern "system" fn win(h: HWND, lp: LPARAM) -> i32 {
        // SAFETY: lp = &mut (HMONITOR, HWND), EnumWindows süresince yaşar.
        let c = unsafe { &mut *(lp as *mut (HMONITOR, HWND)) };
        if class_is(h, &["Shell_TrayWnd", "Shell_SecondaryTrayWnd"])
            // SAFETY: h EnumWindows'tan.
            && unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) } == c.0
        {
            c.1 = h;
            return 0;
        }
        1
    }
    let mut mons: Vec<(HMONITOR, i32, bool)> = Vec::new();
    // SAFETY: geri çağrılar yalnız çağrı süresince, verilen işaretçilerle çalışır.
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(mon), (&raw mut mons) as LPARAM);
        let keys: Vec<(i32, bool)> = mons.iter().map(|m| (m.1, m.2)).collect();
        let Some(i) = pick(&keys, sel, base) else {
            return null_mut();
        };
        let mut ctx: (HMONITOR, HWND) = (mons[i].0, null_mut());
        EnumWindows(Some(win), (&raw mut ctx) as LPARAM);
        ctx.1
    }
}

/// GDI+ ile çizilmiş PARGB DIB, bellek DC'sine seçili.
struct Image {
    dc: HDC,
    bmp: *mut core::ffi::c_void,
    old: *mut core::ffi::c_void,
    w: i32,
    h: i32,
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

/// Bir bloğu çizer. `cols`: önceki sütun genişlikleri; ölçülenle büyütülüp geri yazılır (`columns`).
fn draw(grid: &Grid, h: i32, dpi: u32, cfg: &Config, cols: &mut Vec<i32>) -> Option<Image> {
    let text: [Vec<Vec<u16>>; 2] = grid
        .rows
        .each_ref()
        .map(|r| r.iter().map(|c| c.text.encode_utf16().collect()).collect());
    // SAFETY: tüm GDI+/GDI nesneleri bu fonksiyonda (Gp/Image ile) sahiplenilir; tampon DIB'in.
    unsafe {
        let mut fam = null_mut();
        if GdipCreateFontFamilyFromName(wide(&cfg.font).as_ptr(), null_mut(), &mut fam) != Ok {
            GdipGetGenericFontFamilySansSerif(&mut fam);
        }
        let fam = Gp(fam, GdipDeleteFontFamily);
        let mut font = null_mut();
        let px = cfg.font_pt * dpi as f32 / 72.0;
        GdipCreateFont(fam.0, px, FontStyleRegular, UnitPixel, &mut font);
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
        drop(g);
        *cols = columns([&measured[0], &measured[1]], cols);
        let pad = scale(3, dpi);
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
            + igap;
        let h = h.max(1);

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
        let img = Image {
            dc,
            bmp,
            old: SelectObject(dc, bmp),
            w,
            h,
        };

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
            let mut x = pad + isz + igap;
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
            GdipCreateFont(fam.0, px * 0.85, FontStyleBold, UnitPixel, &mut small);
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
fn draw_bubble(
    line: &Line,
    edge: Option<u32>,
    dpi: u32,
    cfg: &Config,
    min_w: i32,
    bg_alpha: u8,
    badge: Option<char>,
) -> Option<Image> {
    let text: Vec<u16> = line.text.encode_utf16().collect();
    // SAFETY: tüm GDI+/GDI nesneleri bu fonksiyonda (Gp/Image ile) sahiplenilir; tampon DIB'in.
    unsafe {
        let mut fam = null_mut();
        if GdipCreateFontFamilyFromName(wide(&cfg.font).as_ptr(), null_mut(), &mut fam) != Ok {
            GdipGetGenericFontFamilySansSerif(&mut fam);
        }
        let fam = Gp(fam, GdipDeleteFontFamily);
        let mut font = null_mut();
        GdipCreateFont(
            fam.0,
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
        let img = Image {
            dc,
            bmp,
            old: SelectObject(dc, bmp),
            w,
            h,
        };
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
        let (bg, thin) = if light_theme() {
            (0x00F3_F3F3, 0x4000_0000)
        } else {
            (0x002B_2B2B, 0x50FF_FFFF)
        };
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
            GdipCreateFont(fam.0, m * 0.7, FontStyleBold, UnitPixel, &mut small);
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

/// Bir blok: kendi alt penceresi + son içeriği.
struct Block {
    /// İstenen monitör (`None` → ortak `cfg.monitor`)
    mon: Option<Monitor>,
    hwnd: HWND,
    /// Kurulduğu taskbar ve onun bildirim alanı (ikincil taskbar'da yok → null)
    taskbar: HWND,
    notify: HWND,
    grid: Option<Grid>,
    /// Yapışkan sütun genişlikleri (`columns`); DPI değişince sıfırlanır
    cols: Vec<i32>,
    /// Aynı metnin çizilmiş simge durumları (yanıp sönme / dalga): kare başına yeniden çizim yok
    cache: Vec<(Grid, Image)>,
    dpi: u32,
    /// Son çizilen genişlik (px)
    w: i32,
    /// Son konum (taskbar istemci x'i)
    x: i32,
}

/// Blok başına saklanan en çok resim (dalga fazı sayısı kadar)
const CACHE_MAX: usize = 8;

/// Sahibin 125 ms'lik tikiyle birlikte balon tam ekranın üstünde en çok ~1 s kalır
const FULLSCREEN_POLL: Duration = Duration::from_millis(875);

/// `place` sırasında bir taskbar'ın ölçüleri ve sıradaki bloğun sağ kenarı.
struct Dock {
    taskbar: HWND,
    ch: i32,
    dpi: u32,
    gap: i32,
    right: i32,
}

/// Bir konuşma balonu: içeriği ve kendi üst düzey penceresi (ilk gösterimde kurulur).
struct Balloon {
    /// (blok, metin, kenar rengi 0xRRGGBB; yoksa tema kenarı, hesap harfi)
    content: Option<(usize, Line, Option<u32>, Option<char>)>,
    /// Opaklık (solma); 0 = solmuş, yeni içerik gelene kadar gizli
    alpha: u8,
    hwnd: HWND,
    /// Son çapa (sağ-alt köşe)
    anchor: (i32, i32),
    dirty: bool,
    /// Yalnız opaklık değişti (solma, üzerine gelme): resim yeniden çizilmez
    alpha_dirty: bool,
    /// Alttaki boşlukla birlikte yükseklik (px); gizliyken 0
    h: i32,
    /// Genişlik (px)
    w: i32,
    /// Yukarı kayma (px): dikkat balonu "çalışıyor"la çakışınca (`lift`)
    lift: i32,
    /// İmleç "çalışıyor" balonunun üstünde (ADR-0069)
    hover: bool,
    /// Üzerine gelme geçişinin o anki üst sınırı (255 ↔ `HOVER_ALPHA`)
    hover_alpha: u8,
    /// Genişlik daralmaz (kayan yazı, ADR-0067): `Some(şimdiye dek en geniş)`; `None` = serbest
    min_w: Option<i32>,
}

impl Balloon {
    fn new() -> Self {
        Self {
            content: None,
            alpha: 255,
            hwnd: null_mut(),
            anchor: (0, 0),
            dirty: false,
            alpha_dirty: false,
            h: 0,
            w: 0,
            lift: 0,
            hover: false,
            hover_alpha: 255,
            min_w: None,
        }
    }

    fn hide(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: kendi penceremiz.
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
        (self.h, self.lift, self.dirty) = (0, 0, true); // yeniden görünürken çizilsin
    }
}

/// Taskbar göstergesi: bloklar bildirim alanının solunda yan yana; aynı taskbar'daki bloklardan
/// küçük numaralı olan daha sağda. Sahip pencerenin thread'inde oluşturulur ve kullanılır.
pub struct Bar {
    cfg: Config,
    gdip: usize,
    hooks: Vec<HWINEVENTHOOK>,
    blocks: Vec<Block>,
    /// Konuşma balonları, `Bubble` sırasıyla
    bubbles: [Balloon; 2],
    /// Son `place_bubbles` (tam ekran yoklaması, `bubble_track`)
    polled: Instant,
    /// Widget düğmesi konumu: UIA ayrı worker thread'de (ilk ihtiyaçta kurulur), burası yalnız önbelleğe bakar.
    // shortcut: düğme genişliği olaysız değişirse (hava durumu metni) kenar sonraki tam yerleşime (EV_MOVED / tema / DPI) kadar eski kalır
    widget: Option<widget::Finder>,
    /// Uyku / ekran değişimi sürerken pencereler explorer'dan sökülü kalır (`pause`); `reset` kaldırır
    paused: bool,
}

/// Resmi blok penceresine basar (konum değişmez).
fn blit(hwnd: HWND, img: &Image) -> bool {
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
            null(),
            &size,
            img.dc,
            &src,
            0,
            &blend,
            ULW_ALPHA,
        ) != 0
    }
}

/// Tam ekran uygulama / sunum var mı (balon oyunun, videonun üstüne çıkmasın).
fn fullscreen() -> bool {
    use windows_sys::Win32::UI::Shell::{
        QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
        SHQueryUserNotificationState,
    };
    let mut st = 0;
    // SAFETY: st yerel çıktı.
    let ok = unsafe { SHQueryUserNotificationState(&mut st) } == 0;
    ok && matches!(
        st,
        QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
    )
}

impl Bar {
    /// `monitors`: blok başına monitör (`None` → ortak `cfg.monitor`). Olaylar
    /// `PostMessage(owner, msg, EV_*, blok)` ile gelir. Pencereler ilk `show`'da kurulur.
    pub fn new(owner: HWND, msg: u32, cfg: Config, monitors: &[Option<Monitor>]) -> Self {
        OWNER.store(owner as usize, Ordering::Relaxed);
        MSG.store(msg, Ordering::Relaxed);
        let mut gdip = 0;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        let class = wide(CLASS);
        // SAFETY: input geçerli; sınıf adı süreç ömrünce statik değil ama RegisterClassW kopyalar.
        unsafe {
            GdiplusStartup(&mut gdip, &input, null_mut());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: GetModuleHandleW(null()),
                hCursor: LoadCursorW(null_mut(), IDC_HAND),
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc); // ikinci Bar'da "zaten var" hatası zararsız
        }
        Self {
            cfg,
            gdip,
            hooks: Vec::new(),
            bubbles: [Balloon::new(), Balloon::new()],
            polled: Instant::now(),
            paused: false,
            widget: None,
            blocks: monitors
                .iter()
                .map(|&mon| Block {
                    mon,
                    hwnd: null_mut(),
                    taskbar: null_mut(),
                    notify: null_mut(),
                    grid: None,
                    cols: Vec::new(),
                    cache: Vec::new(),
                    dpi: 0,
                    w: 0,
                    x: 0,
                })
                .collect(),
        }
    }

    /// Bloğun içeriğini gösterir (gerekirse pencereleri taskbar'a kurar). İçerik aynıysa iş yapılmaz.
    pub fn show(&mut self, block: usize, grid: Grid) {
        let Some(b) = self.blocks.get_mut(block) else {
            return;
        };
        if b.grid.as_ref() == Some(&grid) && self.alive() {
            return;
        }
        let swapped = self.swap_icon(block, &grid);
        self.blocks[block].grid = Some(grid);
        if !swapped {
            self.place(Some(block));
        }
    }

    /// Bloğun yalnız simge rengini / dalga fazını değiştirir; `false`: sahip tam `show` yapmalı.
    pub fn recolor(&mut self, block: usize, rgb: u32, wave: Option<u8>) -> bool {
        let Some(mut grid) = self.blocks.get(block).and_then(|b| b.grid.clone()) else {
            return false;
        };
        let Some(icon) = &mut grid.icon else {
            return false;
        };
        (icon.rgb, icon.wave) = (rgb, wave);
        if self.blocks[block].grid.as_ref() == Some(&grid) {
            return true;
        }
        let done = self.swap_icon(block, &grid);
        if done {
            self.blocks[block].grid = Some(grid);
        }
        done
    }

    /// Yalnız simge değiştiyse (yanıp sönme / dalga) hazır resmi basar: yerleşim, widget ve balon sorgusu
    /// yok. Taskbar kayınca `EV_MOVED` → `layout`. `false`: tam `place` gerekir.
    fn swap_icon(&self, block: usize, grid: &Grid) -> bool {
        let b = &self.blocks[block];
        let same = |o: &Grid| o.rows == grid.rows && o.right == grid.right;
        if !b.grid.as_ref().is_some_and(same) || !self.alive() || !self.on_top() {
            return false;
        }
        let Some((_, img)) = b.cache.iter().find(|(g, i)| g == grid && i.w == b.w) else {
            return false;
        };
        let _dpi = Pmv2::enter();
        // SAFETY: alive() ile doğrulanan kendi penceremiz.
        unsafe { IsWindowVisible(b.hwnd) != 0 && blit(b.hwnd, img) }
    }

    /// Gösterilen blokların üstünde taskbar'ın XAML penceresi yok (içeriksiz blok öne alınmaz, sayılmaz).
    fn on_top(&self) -> bool {
        self.blocks.iter().filter(|b| b.grid.is_some()).all(|b| {
            // SAFETY: geçersiz tutamaçta null döner.
            let above = unsafe { GetWindow(b.hwnd, GW_HWNDPREV) };
            above.is_null() || self.blocks.iter().any(|o| o.hwnd == above)
        })
    }

    pub fn hide(&mut self, block: usize) {
        let Some(b) = self.blocks.get_mut(block) else {
            return;
        };
        if b.grid.take().is_none() {
            return;
        }
        if !b.hwnd.is_null() {
            // SAFETY: kendi penceremiz.
            unsafe { ShowWindow(b.hwnd, SW_HIDE) };
        }
        self.place(Some(block)); // kalan bloklar kayar
    }

    /// Bloğun üstünde konuşma balonu gösterir (`None` → gizler). Balon ayrı üst düzey penceredir, odak
    /// almaz; blok görünmüyorsa ya da tam ekran uygulama varsa gösterilmez. `edge`: kenar rengi 0xRRGGBB,
    /// `badge`: köşedeki hesap harfi.
    pub fn bubble(
        &mut self,
        which: Bubble,
        block: usize,
        line: Option<Line>,
        edge: Option<u32>,
        badge: Option<char>,
    ) {
        let b = &mut self.bubbles[which as usize];
        let new = line.map(|l| (block, l, edge, badge));
        if b.content == new {
            return;
        }
        if new.is_none() {
            (b.hover, b.hover_alpha) = (false, 255);
        }
        (b.content, b.alpha, b.lift, b.dirty) = (new, 255, 0, true);
        self.place_bubbles();
    }

    /// Açıkken "çalışıyor" balonunun genişliği daralmaz: kayan yazıda sol kenar titremesin (ADR-0067).
    pub fn bubble_hold(&mut self, on: bool) {
        let b = &mut self.bubbles[Bubble::Working as usize];
        if on != b.min_w.is_some() {
            b.min_w = on.then_some(0);
        }
    }

    /// İmleç "çalışıyor" balonuna girdi / çıktıysa `true`: sahip `hover_step` zamanlayıcısını kurar. Bu
    /// balon fareyi geçirir, fare olayı gelmez; sahip kendi tikinde çağırır.
    /// Tam ekran uygulama da burada, saniyede bir yoklanır (yanıp sönme karesi balona bakmaz).
    pub fn bubble_track(&mut self) -> bool {
        if self.bubble_visible() && self.polled.elapsed() >= FULLSCREEN_POLL {
            self.place_bubbles();
        }
        let b = &mut self.bubbles[Bubble::Working as usize];
        if b.content.is_none() {
            return false;
        }
        let over = {
            let _dpi = Pmv2::enter();
            // SAFETY: yerel çıktılar; geçersiz tutamaçta IsWindowVisible 0 döner.
            unsafe {
                let (mut p, mut r): (POINT, RECT) = std::mem::zeroed();
                IsWindowVisible(b.hwnd) != 0
                    && GetCursorPos(&mut p) != 0
                    && GetWindowRect(b.hwnd, &mut r) != 0
                    && (r.left..r.right).contains(&p.x)
                    && (r.top..r.bottom).contains(&p.y)
            }
        };
        std::mem::replace(&mut b.hover, over) != over
    }

    /// Üzerine gelme geçişinin bir karesi; geçiş sürüyorsa `true`.
    pub fn hover_step(&mut self) -> bool {
        let b = &mut self.bubbles[Bubble::Working as usize];
        let target = if b.hover { HOVER_ALPHA } else { 255 };
        if b.hover_alpha == target {
            return false;
        }
        b.hover_alpha = ease(b.hover_alpha, target);
        b.alpha_dirty = true;
        let more = b.hover_alpha != target;
        self.place_bubbles();
        more
    }

    /// Balonlardan biri görünür mü (içerik var, solmamış); AI bloğu tıklaması oturuma gider (ADR-0053).
    pub fn bubble_visible(&self) -> bool {
        self.bubbles
            .iter()
            .any(|b| b.content.is_some() && b.alpha > 0)
    }

    /// "Çalışıyor" balonunu bir adım soldurur; hâlâ görünürse `true`.
    pub fn fade_bubble(&mut self, step: u8) -> bool {
        let b = &mut self.bubbles[Bubble::Working as usize];
        if b.content.is_none() || b.alpha == 0 {
            return false;
        }
        b.alpha = b.alpha.saturating_sub(step);
        b.alpha_dirty = true;
        let more = b.alpha > 0;
        self.place_bubbles();
        more
    }

    /// İki balonu yerleştirir: "çalışıyor" bloğun üstünde, dikkat balonu kendi
    /// bloğunun üstünde, "çalışıyor"la çakışırsa onun da üstünde (ADR-0070).
    fn place_bubbles(&mut self) {
        self.polled = Instant::now();
        let full = OnceCell::new(); // ~0,1 ms: iki balon için en çok bir sorgu
        self.place_bubble(Bubble::Working, (0, 0, 0), &full);
        let w = &self.bubbles[Bubble::Working as usize];
        let below = (w.anchor.0 - w.w, w.anchor.0, w.h);
        self.place_bubble(Bubble::Alert, below, &full);
    }

    /// Balonu bloğun üstüne yerleştirir / gizler. `below`: kaçınılacak balon (sol, sağ, yükseklik). İçerik ve konum değişmediyse iş yapmaz.
    fn place_bubble(&mut self, which: Bubble, below: (i32, i32, i32), full: &OnceCell<bool>) {
        let working = which == Bubble::Working;
        let b = &mut self.bubbles[which as usize];
        let target = b.content.as_ref().and_then(|(i, line, edge, badge)| {
            let k = self.blocks.get(*i)?;
            // SAFETY: IsWindowVisible geçersiz tutamaçta 0 döner.
            let shown =
                k.grid.is_some() && !k.hwnd.is_null() && unsafe { IsWindowVisible(k.hwnd) } != 0;
            (shown && b.alpha > 0 && !full.get_or_init(fullscreen))
                .then(|| (k.hwnd, k.dpi.max(96), line.clone(), *edge, *badge))
        });
        let Some((block, dpi, line, edge, badge)) = target else {
            b.hide();
            return;
        };
        let _dpi = Pmv2::enter();
        // SAFETY: blok penceresi yukarıda doğrulandı; balon penceresi bize ait, Drop'ta yok edilir.
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(block, &mut r);
            let up = |prev, w| {
                let overlap = r.right - w < below.1 && below.0 < r.right;
                lift(prev, below.2, overlap)
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: b.alpha.min(b.hover_alpha),
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            if !b.dirty && b.anchor == (r.right, r.top - up(b.lift, b.w)) {
                // Kaynak DC'siz çağrı yalnız opaklığı değiştirir; başarısızsa aşağıda tam çizim
                if !std::mem::take(&mut b.alpha_dirty)
                    || UpdateLayeredWindow(
                        b.hwnd,
                        null_mut(),
                        null(),
                        null(),
                        null_mut(),
                        null(),
                        0,
                        &blend,
                        ULW_ALPHA,
                    ) != 0
                {
                    return;
                }
            }
            if b.hwnd.is_null() {
                // "Çalışıyor" balonu tıklamayı alttaki pencereye geçirir (ADR-0056)
                let pass = if working { WS_EX_TRANSPARENT } else { 0 };
                b.hwnd = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | pass,
                    wide(CLASS).as_ptr(),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    null_mut(),
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                );
                if b.hwnd.is_null() {
                    return;
                }
                SetWindowLongPtrW(b.hwnd, GWLP_USERDATA, BUBBLE_DATA);
            }
            let min_w = b.min_w.unwrap_or(0);
            let bg = bubble_bg_alpha(self.cfg.ai.bubble_transparency, working);
            let Some(img) = draw_bubble(&line, edge, dpi, &self.cfg, min_w, bg, badge) else {
                return;
            };
            if let Some(m) = &mut b.min_w {
                *m = img.w;
            }
            let size = SIZE {
                cx: img.w,
                cy: img.h,
            };
            (b.w, b.h, b.lift) = (img.w, img.h + scale(2, dpi), up(b.lift, img.w));
            let anchor = (r.right, r.top - b.lift);
            let dst = POINT {
                x: anchor.0 - img.w,
                y: anchor.1 - b.h,
            };
            let src = POINT { x: 0, y: 0 };
            UpdateLayeredWindow(
                b.hwnd,
                null_mut(),
                &dst,
                &size,
                img.dc,
                &src,
                0,
                &blend,
                ULW_ALPHA,
            );
            ShowWindow(b.hwnd, SW_SHOWNOACTIVATE);
            (b.anchor, b.dirty, b.alpha_dirty) = (anchor, false, false);
        }
    }

    /// Explorer yeniden başladı (`TaskbarCreated`) ya da monitör takıldı / çıkarıldı: pencereler
    /// bırakılır, her blok monitörünün taskbar'ına yeniden kurulur.
    pub fn reset(&mut self) {
        self.paused = false;
        self.detach();
        self.layout();
    }

    /// Uyku / ekran değişimi başladı: blok pencereleri explorer'ın taskbar'ından sökülür, balon gizlenir;
    /// `reset`'e kadar yeniden kurulmaz. Explorer taskbar'ı yeniden kurarken bizim alt pencerelerimizi
    /// beklemesin (`AppHangXProcB1`, P6 = lowmon-tray; ADR-0053).
    pub fn pause(&mut self) {
        self.paused = true;
        self.detach();
        for b in &mut self.bubbles {
            b.hide();
        }
    }

    /// `EV_MOVED`, tema, DPI: tüm blokları yeniden konumla + çiz.
    pub fn layout(&mut self) {
        self.place(None);
    }

    /// Blokları, her taskbar'da sağdan sola dizer. `only`: yalnız bu blok yeniden çizilir (diğerleri
    /// yalnız konumlanır); `None` = hepsi çizilir.
    fn place(&mut self, only: Option<usize>) {
        MOVED.store(false, Ordering::Relaxed);
        if self.paused {
            return; // içerik saklandı; `reset` hepsini çizer
        }
        if self.blocks.iter().all(|b| b.grid.is_none()) {
            self.place_bubbles(); // blok gizlendi → balon da
            return;
        }
        let _dpi = Pmv2::enter();
        let mut only = only;
        if !self.alive() {
            self.detach();
            if !self.attach() {
                return;
            }
            only = None; // yeni pencereler: hepsi çizilir
        }
        // Tek blok değiştiyse yeri aynı kalanlara dokunulmaz (her `SetWindowPos` ~0,3 ms, explorer'ı da
        // çalıştırır). Üstümüze taskbar'ın XAML penceresi çıktıysa hepsi yeniden öne alınır.
        let keep = only.is_some() && self.on_top();
        let mut docks: Vec<Dock> = Vec::new();
        for i in 0..self.blocks.len() {
            let (tb, notify) = (self.blocks[i].taskbar, self.blocks[i].notify);
            let d = match docks.iter().position(|d| d.taskbar == tb) {
                Some(d) => d,
                None => {
                    let widget = self.widget_left(tb, only.is_none()); // tam yerleşimde worker yeniden okur
                    docks.push(self.dock(tb, notify, widget));
                    docks.len() - 1
                }
            };
            let dock = &mut docks[d];
            let b = &mut self.blocks[i];
            // SAFETY: tutamaçlar alive() ile doğrulandı; yapılar yerel.
            unsafe {
                if dock.ch <= 0 {
                    ShowWindow(b.hwnd, SW_HIDE); // dikey taskbar desteklenmiyor (C++ ile aynı)
                    continue;
                }
                let Some(grid) = &b.grid else { continue };
                if only.is_none_or(|o| o == i) || b.dpi != dock.dpi || b.w == 0 {
                    if b.dpi != dock.dpi {
                        b.cols.clear();
                        b.cache.clear();
                        b.dpi = dock.dpi;
                    }
                    let hit = b
                        .cache
                        .iter()
                        .position(|(g, i)| g == grid && i.h == dock.ch);
                    let k = match hit {
                        Some(k) => k,
                        None => {
                            // Metin ya da yükseklik değişti: eski resimler (ve eski `cols`) geçersiz
                            b.cache
                                .retain(|(g, i)| g.rows == grid.rows && i.h == dock.ch);
                            if b.cache.len() >= CACHE_MAX {
                                b.cache.remove(0);
                            }
                            let Some(img) = draw(grid, dock.ch, dock.dpi, &self.cfg, &mut b.cols)
                            else {
                                continue;
                            };
                            b.cache.push((grid.clone(), img));
                            b.cache.len() - 1
                        }
                    };
                    let img = &b.cache[k].1;
                    blit(b.hwnd, img);
                    b.w = img.w;
                }
                let x = dock.right - b.w;
                // Gizlenen / yeni kurulan pencere görünmez olduğundan eski `x`'e güvenilmez
                if !keep || b.x != x || IsWindowVisible(b.hwnd) == 0 {
                    // HWND_TOP: taskbar'ın XAML içerik penceresinin üstünde kal
                    SetWindowPos(b.hwnd, HWND_TOP, x, 0, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                    ShowWindow(b.hwnd, SW_SHOWNA);
                    b.x = x;
                }
                dock.right -= b.w + dock.gap;
            }
        }
        self.place_bubbles(); // blok yer değiştirdiyse / gizlendiyse balon izler
    }

    /// Taskbar'daki widget düğmesinin sol kenarı (istemci x'i); bloklamaz, önbellekten gelir.
    fn widget_left(&mut self, taskbar: HWND, refresh: bool) -> Option<i32> {
        if !widget_possible() {
            return None;
        }
        self.widget
            .get_or_insert_with(|| widget::Finder::new(widget_moved))
            .get(taskbar, refresh)
    }

    /// Taskbar ölçüleri; `ch == 0` → dikey / geçersiz (bloklar gizlenir).
    fn dock(&self, taskbar: HWND, notify: HWND, widget: Option<i32>) -> Dock {
        // SAFETY: taskbar alive() ile doğrulandı; yapılar yerel.
        unsafe {
            let mut cr: RECT = std::mem::zeroed();
            GetClientRect(taskbar, &mut cr);
            let (cw, ch) = (cr.right, cr.bottom);
            let dpi = GetDpiForWindow(taskbar).max(96);
            let mut nr: RECT = std::mem::zeroed();
            let notify_left = (!notify.is_null()
                && IsWindowVisible(notify) != 0
                && GetWindowRect(notify, &mut nr) != 0)
                .then(|| {
                    let mut p = POINT {
                        x: nr.left,
                        y: nr.top,
                    };
                    ScreenToClient(taskbar, &mut p);
                    p.x
                });
            let gap = scale(self.cfg.gap_px, dpi);
            Dock {
                taskbar,
                ch: if ch > cw { 0 } else { ch },
                dpi,
                gap,
                right: anchor(
                    cw,
                    notify_left,
                    widget,
                    gap,
                    scale(self.cfg.reserved_px, dpi),
                ),
            }
        }
    }

    fn alive(&self) -> bool {
        // SAFETY: IsWindow geçersiz tutamaçta 0 döner.
        unsafe {
            self.blocks
                .iter()
                .all(|b| !b.hwnd.is_null() && IsWindow(b.hwnd) != 0 && IsWindow(b.taskbar) != 0)
        }
    }

    fn attach(&mut self) -> bool {
        let class = wide(CLASS);
        let base = self.cfg.monitor;
        let mut tids: Vec<u32> = Vec::new();
        let mut watch: Vec<usize> = Vec::new();
        // SAFETY: taskbar'lar geçerli üst düzey pencereler; oluşturulan pencereler/kancalar detach'te bırakılır.
        unsafe {
            for (i, b) in self.blocks.iter_mut().enumerate() {
                // Bloğun monitöründe taskbar yoksa (tek monitör, "tüm ekranlarda göster" kapalı) ortak monitör
                let mut tb = find_taskbar(b.mon.unwrap_or(base), base);
                if tb.is_null() {
                    tb = find_taskbar(base, base);
                }
                if tb.is_null() {
                    return false; // yarım kalanları sonraki `place` → detach temizler
                }
                // NOPARENTNOTIFY: oluştur / yok et explorer'a eşzamanlı WM_PARENTNOTIFY göndermesin
                b.hwnd = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY,
                    class.as_ptr(),
                    null(),
                    WS_CHILD | WS_CLIPSIBLINGS,
                    0,
                    0,
                    1,
                    1,
                    tb,
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                );
                if b.hwnd.is_null() {
                    return false;
                }
                SetWindowLongPtrW(b.hwnd, GWLP_USERDATA, i as isize);
                b.taskbar = tb;
                b.notify = FindWindowExW(tb, null_mut(), wide("TrayNotifyWnd").as_ptr(), null());
                b.w = 0;
                for h in [b.taskbar as usize, b.notify as usize] {
                    if h != 0 && !watch.contains(&h) {
                        watch.push(h);
                    }
                }
                let mut pid = 0;
                let tid = GetWindowThreadProcessId(tb, &mut pid);
                if !tids.contains(&tid) {
                    tids.push(tid);
                    self.hooks.push(SetWinEventHook(
                        EVENT_OBJECT_LOCATIONCHANGE,
                        EVENT_OBJECT_LOCATIONCHANGE,
                        null_mut(),
                        Some(on_event),
                        pid,
                        tid,
                        WINEVENT_OUTOFCONTEXT,
                    ));
                }
            }
        }
        for (slot, h) in WATCH.iter().zip(watch.iter().chain(std::iter::repeat(&0))) {
            slot.store(*h, Ordering::Relaxed);
        }
        true
    }

    fn detach(&mut self) {
        // SAFETY: kendi kancalarımız/pencerelerimiz; explorer gittiyse DestroyWindow yalnız başarısız döner.
        unsafe {
            for h in self.hooks.drain(..) {
                if !h.is_null() {
                    UnhookWinEvent(h);
                }
            }
            for b in &mut self.blocks {
                if !b.hwnd.is_null() {
                    DestroyWindow(b.hwnd);
                }
                (b.hwnd, b.taskbar, b.notify) = (null_mut(), null_mut(), null_mut());
                b.cache.clear();
            }
        }
        for w in &WATCH {
            w.store(0, Ordering::Relaxed);
        }
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        self.detach();
        for b in &self.bubbles {
            if !b.hwnd.is_null() {
                // SAFETY: kendi penceremiz, bir kez.
                unsafe { DestroyWindow(b.hwnd) };
            }
        }
        if self.gdip != 0 {
            // SAFETY: GdiplusStartup'tan alınan jeton, tüm GDI+ nesneleri silindi.
            unsafe { GdiplusShutdown(self.gdip) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Provider;

    /// Çizim yolunun parça maliyetleri (µs / çağrı); pencere göstermez.
    /// `cargo test --release -p lowmon-taskbar cost -- --ignored --nocapture`
    #[test]
    #[ignore = "ölçüm"]
    fn cost() {
        /// Sürecin CPU süresi (15,6 ms çözünürlük; "taskbar" thread'i dahil).
        fn cpu_us() -> f64 {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetProcessTimes(
                    h: isize,
                    t: *mut [u64; 4],
                    e: *mut u64,
                    k: *mut u64,
                    u: *mut u64,
                ) -> i32;
            }
            let (mut t, mut k, mut u) = ([0u64; 4], 0, 0);
            let e = unsafe { (&raw mut t).cast::<u64>().add(1) };
            // SAFETY: -1 = kendi sürecimiz; çıktılar yerel.
            unsafe { GetProcessTimes(-1, &mut t, e, &mut k, &mut u) };
            (k + u) as f64 / 10.0
        }
        fn t(name: &str, n: u32, mut f: impl FnMut()) {
            f(); // ısınma: font önbelleği, DLL yüklemesi
            let (s, c) = (std::time::Instant::now(), cpu_us());
            for _ in 0..n {
                f();
            }
            let (wall, cpu) = (s.elapsed().as_secs_f64() * 1e6, cpu_us() - c);
            let n = f64::from(n);
            println!("{name:<30}{:>8.1} µs   CPU {:>7.1} µs", wall / n, cpu / n);
        }
        let mut gdip = 0;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        // SAFETY: jeton test sonunda kapatılır.
        unsafe { GdiplusStartup(&mut gdip, &input, null_mut()) };
        let cfg = Config::default();
        let line = |s: &str| Line {
            text: s.into(),
            rgb: 0xFFFFFF,
        };
        let ai = Grid::lines([line("S 33% 2h 10m"), line("W 68% 3d 4h")])
            .with_icon(Provider::Claude, 0xFFB74D);
        let mut cols = Vec::new();
        t("draw (AI bloğu)", 500, || {
            assert!(draw(&ai, 48, 96, &cfg, &mut cols).is_some());
        });
        let text = line("lowmonitor · 3/7\nplan adımı metni burada\nBash: cargo test");
        t("draw_bubble", 500, || {
            assert!(draw_bubble(&text, None, 96, &cfg, 0, 140, Some('w')).is_some());
        });
        t("font ailesi + font", 500, || unsafe {
            let (mut fam, mut font) = (null_mut(), null_mut());
            GdipCreateFontFamilyFromName(wide(&cfg.font).as_ptr(), null_mut(), &mut fam);
            GdipCreateFont(fam, 12.0, FontStyleRegular, UnitPixel, &mut font);
            GdipDeleteFont(font);
            GdipDeleteFontFamily(fam);
        });
        t("fullscreen()", 500, || {
            fullscreen();
        });
        t("light_theme()", 2000, || {
            light_theme();
        });
        t("widget_possible()", 2000, || {
            widget_possible();
        });
        // SAFETY: test başındaki jeton; GDI+ nesneleri silindi.
        unsafe { GdiplusShutdown(gdip) };

        // Uçtan uca: ekran dışında, başka thread'in penceresi taskbar yerine geçer (explorer gibi)
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                wide("Static").as_ptr(),
                null(),
                WS_POPUP | WS_VISIBLE,
                -9000,
                -9000,
                1920,
                48,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            tx.send(h as usize).unwrap();
            let mut m: MSG = std::mem::zeroed();
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&m);
            }
        });
        let tb = rx.recv().unwrap() as HWND;
        let mut bar = Bar::new(null_mut(), WM_NULL, Config::default(), &[None; 4]);
        for b in &mut bar.blocks {
            b.taskbar = tb;
            // SAFETY: üst pencere yukarıda oluşturuldu; Bar düşünce yok edilir.
            b.hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY,
                    wide(CLASS).as_ptr(),
                    null(),
                    WS_CHILD | WS_CLIPSIBLINGS,
                    0,
                    0,
                    1,
                    1,
                    tb,
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                )
            };
            assert!(!b.hwnd.is_null());
        }
        for i in 0..4 {
            bar.show(i, ai.clone());
        }
        bar.bubble(Bubble::Working, 1, Some(text.clone()), None, Some('w'));
        assert!(
            bar.bubbles[0].h > 0,
            "balon çizilmedi (tam ekran uygulama: {}, blok: {:?})",
            fullscreen(),
            (bar.blocks[1].w, bar.alive())
        );
        let h = bar.blocks[1].hwnd;
        t("SetWindowPos(HWND_TOP)", 400, || unsafe {
            let f = SWP_NOSIZE | SWP_NOACTIVATE;
            SetWindowPos(bar.blocks[1].hwnd, HWND_TOP, 500, 0, 0, 0, f);
            SetWindowPos(bar.blocks[2].hwnd, HWND_TOP, 700, 0, 0, 0, f);
        });
        t("ShowWindow (görünür)", 400, || unsafe {
            ShowWindow(h, SW_SHOWNA);
        });
        let mut n = 0u32;
        t("yanıp sönme karesi (2 blok)", 400, || {
            n += 1;
            for i in 1..3 {
                let rgb = 0xFFFFFF - 0x10 * (n % 5);
                bar.show(
                    i,
                    ai.clone().with_icon(Provider::Claude, rgb).with_badge('w'),
                );
            }
        });
        t("kayan yazı karesi", 400, || {
            n += 1;
            let l = line(&format!("{} {n}", text.text));
            bar.bubble(Bubble::Working, 1, Some(l), None, Some('w'));
        });
        t("üzerine gelme karesi", 400, || {
            if !bar.hover_step() {
                bar.bubbles[0].hover ^= true;
                bar.hover_step();
            }
        });
    }
}
