//! Oturum paneli (ADR-0068 Faz 2): blokta bekleyen fareyle açılan tıklanabilir liste.
use super::*;
use crate::{PanelRow, bubble_bg_alpha};
use std::cell::{OnceCell, RefCell};

thread_local! {
    /// Ekrandaki satırlar; `wndproc` tıkta buradan okur (`Bar` o sırada ödünçte olabilir)
    static HIT: RefCell<Hit> = const { RefCell::new(Hit { top: 0, row_h: 1, keys: Vec::new() }) };
}

/// Çizilen satırların dikey yerleşimi (px) ve oturum numaraları.
pub(super) struct Hit {
    pub(super) top: i32,
    pub(super) row_h: i32,
    pub(super) keys: Vec<usize>,
}

impl Hit {
    pub(super) fn at(&self, y: i32) -> Option<usize> {
        let i = usize::try_from((y - self.top).div_euclid(self.row_h.max(1))).ok()?;
        self.keys.get(i).copied()
    }
}

/// Panel penceresinde `y`'deki satırın oturumu.
pub(super) fn row_at(y: i32) -> Option<usize> {
    HIT.with_borrow(|h| h.at(y))
}

/// Resmi belirleyen her şey; aynıysa yeniden çizilmez.
#[derive(PartialEq)]
struct Shown {
    rows: Vec<PanelRow>,
    hover: Option<usize>,
    /// Bloğun sağ üst köşesi
    anchor: (i32, i32),
    dpi: u32,
    light: bool,
}

pub(super) struct Panel {
    pub(super) hwnd: HWND,
    block: usize,
    /// `None` = gizli
    shown: Option<Shown>,
}

impl Panel {
    pub(super) fn new() -> Self {
        Self {
            hwnd: null_mut(),
            block: 0,
            shown: None,
        }
    }

    pub(super) fn visible(&self) -> bool {
        self.shown.is_some()
    }
}

impl Bar {
    /// Paneli bloğun üstünde açar ya da yeniler; açıkken balonlar gizlenir. Satır yoksa, blok görünmüyorsa
    /// ya da tam ekran uygulama varsa kapatır. Dönüş: panel ekranda mı.
    pub fn panel(&mut self, block: usize, rows: Vec<PanelRow>) -> bool {
        let opening = !self.panel.visible();
        let hover = self.panel.shown.as_ref().and_then(|s| s.hover);
        self.panel.block = block;
        if rows.is_empty() || self.paused || !self.draw_panel(rows, hover) {
            self.panel_hide();
            return false;
        }
        if opening {
            self.place_bubbles();
        }
        true
    }

    pub fn panel_visible(&self) -> bool {
        self.panel.visible()
    }

    pub fn panel_hide(&mut self) {
        if self.panel.shown.take().is_some() {
            // SAFETY: kendi penceremiz.
            unsafe { ShowWindow(self.panel.hwnd, SW_HIDE) };
            self.place_bubbles(); // balonlar geri gelir
        }
    }

    /// İmleç panelde ya da `from` ve sonraki bloklarda mı; paneldeyse altındaki satırı vurgular.
    pub fn panel_track(&mut self, from: usize) -> bool {
        let _dpi = Pmv2::enter();
        // SAFETY: yerel çıktılar.
        let (over, y) = unsafe {
            let (mut p, mut r): (POINT, RECT) = std::mem::zeroed();
            let over = self.panel.visible() && cursor_over(self.panel.hwnd);
            GetCursorPos(&mut p);
            GetWindowRect(self.panel.hwnd, &mut r);
            (over, p.y - r.top)
        };
        let hover = over.then(|| row_at(y)).flatten();
        if let Some(s) = self.panel.shown.as_ref().filter(|s| s.hover != hover) {
            self.draw_panel(s.rows.clone(), hover);
        }
        over || self.blocks.iter().skip(from).any(|b| cursor_over(b.hwnd))
    }

    fn draw_panel(&mut self, rows: Vec<PanelRow>, hover: Option<usize>) -> bool {
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        };
        let Some(b) = self.blocks.get(self.panel.block) else {
            return false;
        };
        let (block, dpi) = (b.hwnd, b.dpi.max(96));
        let _dpi = Pmv2::enter();
        // SAFETY: blok tutamacı burada doğrulanır; panel penceresi bize ait, Drop'ta yok edilir; yapılar yerel.
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            if b.grid.is_none()
                || IsWindowVisible(block) == 0
                || GetWindowRect(block, &mut r) == 0
                || fullscreen_on(block, &OnceCell::new())
            {
                return false;
            }
            let new = Shown {
                rows,
                hover,
                anchor: (r.right, r.top),
                dpi,
                light: light_theme(),
            };
            if self.panel.shown.as_ref() == Some(&new) {
                return true;
            }
            let bg = bubble_bg_alpha(self.cfg.ai.bubble_transparency, false);
            let Some((img, hit)) = draw_rows(&new.rows, hover, dpi, &self.cfg, self.fam, bg) else {
                return false;
            };
            if self.panel.hwnd.is_null() {
                self.panel.hwnd = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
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
                if self.panel.hwnd.is_null() {
                    return false;
                }
                SetWindowLongPtrW(self.panel.hwnd, GWLP_USERDATA, PANEL_DATA);
            }
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(
                MonitorFromWindow(block, MONITOR_DEFAULTTONEAREST),
                &mut info,
            );
            let dst = POINT {
                x: (r.right - img.w).max(info.rcMonitor.left),
                y: r.top - img.h - scale(2, dpi),
            };
            if !blit_at(self.panel.hwnd, &img, Some(dst)) {
                return false;
            }
            ShowWindow(self.panel.hwnd, SW_SHOWNOACTIVATE);
            HIT.set(hit);
            self.panel.shown = Some(new);
            true
        }
    }
}
