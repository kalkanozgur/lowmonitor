//! Konuşma balonları: içerik, yerleşim, solma, üzerine gelme.
use super::*;
use crate::{bubble_bg_alpha, ease, lift};
use std::{cell::OnceCell, time::Duration};

/// İmleç "çalışıyor" balonunun üstündeyken balonun tamamının opaklığı (~%20, ADR-0069)
const HOVER_ALPHA: u8 = 51;
/// Çalışırken 125 ms'lik imleç tikleri de gelir; kabuğu her tikte sorgulama.
const FULLSCREEN_POLL: Duration = Duration::from_millis(875);

/// Bir konuşma balonu: içeriği ve kendi üst düzey penceresi (ilk gösterimde kurulur).
pub(super) struct Balloon {
    /// (blok, metin, kenar rengi 0xRRGGBB; yoksa tema kenarı, hesap harfi)
    content: Option<(usize, Line, Option<u32>, Option<char>)>,
    /// Opaklık (solma); 0 = solmuş, yeni içerik gelene kadar gizli
    alpha: u8,
    pub(super) hwnd: HWND,
    /// Son çapa (sağ-alt köşe)
    anchor: (i32, i32),
    dirty: bool,
    /// Yalnız opaklık değişti (solma, üzerine gelme): resim yeniden çizilmez
    alpha_dirty: bool,
    /// Alttaki boşlukla birlikte yükseklik (px); gizliyken 0
    pub(super) h: i32,
    /// Genişlik (px)
    pub(super) w: i32,
    /// Yukarı kayma (px): dikkat balonu "çalışıyor"la çakışınca (`lift`)
    lift: i32,
    /// İmleç "çalışıyor" balonunun üstünde (ADR-0069)
    pub(super) hover: bool,
    /// Üzerine gelme geçişinin o anki üst sınırı (255 ↔ `HOVER_ALPHA`)
    hover_alpha: u8,
    /// Genişlik daralmaz (kayan yazı, ADR-0067): `Some(şimdiye dek en geniş)`; `None` = serbest
    pub(super) min_w: Option<i32>,
}

impl Balloon {
    pub(super) fn new() -> Self {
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

    fn visible(&self) -> bool {
        // SAFETY: kendi penceremiz; geçersiz tutamaçta IsWindowVisible 0 döner.
        !self.hwnd.is_null() && unsafe { IsWindowVisible(self.hwnd) } != 0
    }

    pub(super) fn hide(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: kendi penceremiz.
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
        (self.h, self.lift, self.dirty) = (0, 0, true); // yeniden görünürken çizilsin
    }
}

/// Windows sunum ayarı açık mı. Tam ekran pencere `fullscreen_on`'da monitör başına ölçülür: kabuğun
/// `QUNS_BUSY` / D3D durumu sistem genelidir, öteki monitördeki oyun buradaki balonu gizlerdi.
pub(super) fn presentation() -> bool {
    use windows_sys::Win32::UI::Shell::{QUNS_PRESENTATION_MODE, SHQueryUserNotificationState};
    let mut st = 0;
    // SAFETY: st yerel çıktı.
    let ok = unsafe { SHQueryUserNotificationState(&mut st) } == 0;
    ok && st == QUNS_PRESENTATION_MODE
}

/// Monitörü kaplasa da tam ekran sayılmayan pencere: masaüstü, küçültülmüş, büyütülmüş (otomatik gizlenen görev
/// çubuğu; F11 tam ekran başlığı ve kalın çerçeveyi kaldırır), tıklamayı geçiren örtü, gizli (cloaked).
fn never_fullscreen(w: HWND) -> bool {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    // SAFETY: yalnız sorgu; geçersiz tutamaçta başarısız / 0 döner; `cloaked` yerel, boyutu verilen kadar.
    unsafe {
        let style = GetWindowLongW(w, GWL_STYLE) as u32;
        let framed = style & WS_CAPTION == WS_CAPTION || style & WS_THICKFRAME != 0;
        let mut cloaked = 0u32;
        IsIconic(w) != 0
            || super::find::class_is(w, &["Progman", "WorkerW"])
            || (IsZoomed(w) != 0 && framed)
            || GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0
            || (DwmGetWindowAttribute(
                w,
                DWMWA_CLOAKED as u32,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            ) == 0
                && cloaked != 0)
    }
}

/// Bloğun monitöründe tam ekran var mı: sunum ayarı, ya da ön plan penceresi / bloğun ortasını örten pencere
/// (odağı başka monitöre geçmiş video) monitörün tümünü kaplıyorsa. Kenarlıksız oyun ve F11 de böyle yakalanır.
/// Çağıran `Pmv2` içinde (fiziksel piksel).
pub(super) fn fullscreen_on(block: HWND, presenting: &OnceCell<bool>) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    if *presenting.get_or_init(presentation) {
        return true;
    }
    // SAFETY: pencere tutamaçları yalnız sorgulanır; çıktılar yerel ve cbSize ayarlı.
    unsafe {
        let monitor = MonitorFromWindow(block, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        let mut b: RECT = std::mem::zeroed();
        if GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(block, &mut b) == 0 {
            return false;
        }
        let centre = POINT {
            x: (b.left + b.right) / 2,
            y: (b.top + b.bottom) / 2,
        };
        let m = info.rcMonitor;
        [
            GetForegroundWindow(),
            GetAncestor(WindowFromPoint(centre), GA_ROOT),
        ]
        .into_iter()
        .any(|w| {
            let mut r: RECT = std::mem::zeroed();
            !w.is_null()
                && GetWindowRect(w, &mut r) != 0
                && r.left <= m.left
                && r.top <= m.top
                && r.right >= m.right
                && r.bottom >= m.bottom
                && !never_fullscreen(w)
        })
    }
}

impl Bar {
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
        if self.bubble_needs_poll() && self.polled.elapsed() >= FULLSCREEN_POLL {
            self.place_bubbles();
        }
        let b = &mut self.bubbles[Bubble::Working as usize];
        if b.content.is_none() || b.alpha == 0 {
            return false;
        }
        let over = {
            let _dpi = Pmv2::enter();
            cursor_over(b.hwnd)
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

    /// Tam ekran nedeniyle gizlenen balon yeniden gösterilebilmek için yoklanır.
    pub fn bubble_needs_poll(&self) -> bool {
        self.bubbles
            .iter()
            .any(|b| b.content.is_some() && b.alpha > 0)
    }

    /// AI bloğu tıklaması yalnız ekrandaki balona gider (ADR-0053). Panel açıkken: yerine geçtiği balon.
    pub fn bubble_visible(&self) -> bool {
        self.bubbles.iter().any(|b| self.shows(b))
    }

    pub fn alert_visible(&self) -> bool {
        self.shows(&self.bubbles[Bubble::Alert as usize])
    }

    fn shows(&self, b: &Balloon) -> bool {
        b.visible() || (self.panel.visible() && b.content.is_some() && b.alpha > 0)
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
    pub(super) fn place_bubbles(&mut self) {
        self.polled = Instant::now();
        let full = OnceCell::new(); // sunum ayarı sorgusu ~0,1 ms: iki balon için en çok bir kez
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
            (shown && b.alpha > 0).then(|| (k.hwnd, k.dpi.max(96), line.clone(), *edge, *badge))
        });
        let target = target.filter(|_| !self.panel.visible()); // panel balonların yerine geçer
        let Some((block, dpi, line, edge, badge)) = target else {
            b.hide();
            return;
        };
        let _dpi = Pmv2::enter();
        if fullscreen_on(block, full) {
            b.hide();
            return;
        }
        // SAFETY: blok penceresi yukarıda doğrulandı; balon penceresi bize ait, Drop'ta yok edilir.
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(block, &mut r);
            let hold = !working && cursor_over(b.hwnd);
            let up = |prev, w| {
                let overlap = r.right - w < below.1 && below.0 < r.right;
                lift(prev, below.2, overlap, hold)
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
            let Some(img) = draw_bubble(&line, edge, dpi, &self.cfg, self.fam, min_w, bg, badge)
            else {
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
}

/// İmleç görünür pencerenin üstünde mi (çağıran `Pmv2` içinde).
pub(super) fn cursor_over(hwnd: HWND) -> bool {
    // SAFETY: yerel çıktılar; geçersiz tutamaçta IsWindowVisible 0 döner.
    unsafe {
        let (mut p, mut r): (POINT, RECT) = std::mem::zeroed();
        IsWindowVisible(hwnd) != 0
            && GetCursorPos(&mut p) != 0
            && GetWindowRect(hwnd, &mut r) != 0
            && (r.left..r.right).contains(&p.x)
            && (r.top..r.bottom).contains(&p.y)
    }
}
