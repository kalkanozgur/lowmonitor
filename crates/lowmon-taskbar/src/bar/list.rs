//! Oturum listesi (ADR-0104): bloğun üstündeki tek pencere. Dururken en önemli satırlar, fare blokta
//! bekleyince aynı yerde büyüyen tam liste. İçeriğe ve büyümeye sahip karar verir.
use super::*;
use crate::PanelRow;
use std::cell::RefCell;

/// Küçük listede imleç çalışan satırdayken pencerenin opaklığı (~%20): altındaki yazı okunur
const FAINT: u8 = 51;

thread_local! {
    /// Ekrandaki satırlar; `wndproc` tıkta buradan okur (`Bar` o sırada ödünçte olabilir)
    static HIT: RefCell<Hit> = const { RefCell::new(Hit { top: 0, rows: Vec::new() }) };
}

/// Çizilen satırların dikey yerleşimi (px) ve oturum numaraları.
pub(super) struct Hit {
    pub(super) top: i32,
    /// (alt kenar, oturum)
    pub(super) rows: Vec<(i32, usize)>,
}

impl Hit {
    pub(super) fn at(&self, y: i32) -> Option<usize> {
        let &(_, key) = self.rows.iter().find(|r| y < r.0)?;
        (y >= self.top && key != 0).then_some(key)
    }
}

/// Liste penceresinde `y`'deki satırın oturumu.
pub(super) fn row_at(y: i32) -> Option<usize> {
    HIT.with_borrow(|h| h.at(y))
}

/// İmlecin etkisi: vurgulanan oturum, soluk çizim, tıkı alta geçirme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Pointer {
    pub(super) hover: Option<usize>,
    pub(super) faint: bool,
    pub(super) through: bool,
}

/// `over`: imleç pencerede mi, `key`: altındaki oturum. Büyük liste her satırda tıklanır; küçük listede
/// çalışan satır fareyi alttaki pencereye bırakır, tıklanacak satır yoksa pencerenin tümü bırakır.
pub(super) fn pointer(rows: &[PanelRow], open: bool, over: bool, key: Option<usize>) -> Pointer {
    let key = key.filter(|_| over);
    if open {
        return Pointer {
            hover: key,
            ..Default::default()
        };
    }
    let clickable = rows.iter().any(|r| r.key != 0 && !r.pass);
    let on_pass = rows.iter().any(|r| r.pass && key == Some(r.key));
    let faint = over && (on_pass || !clickable);
    Pointer {
        hover: key.filter(|_| !faint),
        faint,
        through: faint || !clickable,
    }
}

/// Resmi belirleyen her şey; aynıysa yeniden çizilmez.
#[derive(PartialEq)]
struct Shown {
    rows: Vec<PanelRow>,
    pointer: Pointer,
    /// Zemin yarı saydam: küçük liste, fare üstünde değil
    glass: bool,
    /// Bloğun sağ üst köşesi
    anchor: (i32, i32),
    dpi: u32,
    light: bool,
}

pub(super) struct List {
    pub(super) hwnd: HWND,
    block: usize,
    rows: Vec<PanelRow>,
    open: bool,
    /// `None` = gizli
    shown: Option<Shown>,
}

impl List {
    pub(super) fn new() -> Self {
        Self {
            hwnd: null_mut(),
            block: 0,
            rows: Vec::new(),
            open: false,
            shown: None,
        }
    }

    pub(super) fn hide(&mut self) {
        if self.shown.take().is_some() {
            // SAFETY: kendi penceremiz.
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
    }

    /// (imleç pencerede mi, altındaki oturum); çağıran `Pmv2` içinde.
    fn under_cursor(&self) -> (bool, Option<usize>) {
        if self.shown.is_none() || !cursor_over(self.hwnd) {
            return (false, None);
        }
        // SAFETY: yerel çıktılar.
        let y = unsafe {
            let (mut p, mut r): (POINT, RECT) = std::mem::zeroed();
            GetCursorPos(&mut p);
            GetWindowRect(self.hwnd, &mut r);
            p.y - r.top
        };
        (true, row_at(y))
    }

    fn pointer(&self) -> Pointer {
        let (over, key) = self.under_cursor();
        pointer(&self.rows, self.open, over, key)
    }
}

impl Bar {
    /// Listeyi yazar (satırlar yukarıdan aşağı; boş = gizli). `open`: fareyle büyümüş. Blok görünmüyorsa ya da
    /// tam ekran uygulama varsa gösterilmez; aynı içerikte çizim yok.
    pub fn list(&mut self, block: usize, rows: Vec<PanelRow>, open: bool) {
        (self.list.block, self.list.rows, self.list.open) = (block, rows, open);
        self.place_list();
    }

    /// Ekrandaki listede bloğa en yakın (en önemli) oturum.
    pub fn list_front(&self) -> Option<usize> {
        let s = self.list.shown.as_ref()?;
        s.rows.iter().rev().map(|r| r.key).find(|&k| k != 0)
    }

    /// Satır vurgusunu imlece uydurur; dönüş: imleç listede ya da `from` ve sonraki bloklarda mı.
    pub fn list_track(&mut self, from: usize) -> bool {
        let _dpi = Pmv2::enter();
        let now = self.list.pointer();
        if self.list.shown.as_ref().is_some_and(|s| s.pointer != now) {
            self.place_list();
        }
        self.list.under_cursor().0 || self.blocks.iter().skip(from).any(|b| cursor_over(b.hwnd))
    }

    /// Listeyi bloğun üstüne yerleştirir ya da gizler; blok kayınca da çağrılır.
    pub(super) fn place_list(&mut self) {
        if self.paused || self.list.rows.is_empty() || !self.draw_list() {
            self.list.hide();
        }
    }

    fn draw_list(&mut self) -> bool {
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        };
        let Some(b) = self.blocks.get(self.list.block) else {
            return false;
        };
        let (block, dpi) = (b.hwnd, b.dpi.max(96));
        let _dpi = Pmv2::enter();
        // SAFETY: blok tutamacı burada doğrulanır; liste penceresi bize ait, Drop'ta yok edilir; yapılar yerel.
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            if b.grid.is_none()
                || IsWindowVisible(block) == 0
                || GetWindowRect(block, &mut r) == 0
                || fullscreen_on(block)
            {
                return false;
            }
            let pointer = self.list.pointer();
            let new = Shown {
                rows: self.list.rows.clone(),
                pointer,
                glass: !self.list.open && pointer.hover.is_none(),
                anchor: (r.right, r.top),
                dpi,
                light: light_theme(),
            };
            if self.list.shown.as_ref() == Some(&new) {
                return true;
            }
            let drawn = draw_rows(
                &new.rows,
                pointer.hover,
                new.glass,
                dpi,
                &self.cfg,
                self.fam,
            );
            let Some((img, hit)) = drawn else {
                return false;
            };
            if self.list.hwnd.is_null() {
                self.list.hwnd = CreateWindowExW(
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
                if self.list.hwnd.is_null() {
                    return false;
                }
                SetWindowLongPtrW(self.list.hwnd, GWLP_USERDATA, LIST_DATA);
            }
            let hwnd = self.list.hwnd;
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT as isize;
            let want = if pointer.through {
                style | bit
            } else {
                style & !bit
            };
            if want != style {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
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
            let alpha = if pointer.faint { FAINT } else { 255 };
            if !blit_at(hwnd, &img, Some(dst), alpha) {
                return false;
            }
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            HIT.set(hit);
            self.list.shown = Some(new);
            true
        }
    }
}
