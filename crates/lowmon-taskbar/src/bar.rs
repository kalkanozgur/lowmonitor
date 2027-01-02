//! Win32 tarafı: taskbar bulma, alt pencere, olay kancası, GDI+ çizim.
use crate::{
    Bubble, Config, EV_BUBBLE, EV_HOVER, EV_LEFT, EV_MOVED, EV_PANEL, EV_RIGHT, Grid, Line,
    Monitor, PanelRow, anchor, columns, scale, widget,
};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::Instant;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
    Graphics::{
        Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, HDC, ScreenToClient},
        GdiPlus::*,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
            SetThreadDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::{TME_HOVER, TRACKMOUSEEVENT, TrackMouseEvent},
        WindowsAndMessaging::*,
    },
};

/// `WM_MOUSEHOVER` (winuser.h; windows-sys'te ayrı `Controls` özelliğinde)
const WM_MOUSEHOVER: u32 = 0x02A1;
/// Fare blokta bu kadar durunca `EV_HOVER`: üstünden geçerken panel açılmasın
const HOVER_MS: u32 = 200;

mod balloon;
mod draw;
mod find;
mod panel;
use draw::Image; // GdiPlus::Image ile karışmasın
pub use find::*;
use {balloon::*, draw::*, panel::*};

/// Sahip pencere + mesaj; pencere yordamı ve olay kancası buradan okur.
// shortcut: süreç başına tek `Bar` (statik sahip / izleme listesi); ikinci `Bar` gerekirse pencere başına veri
static OWNER: AtomicUsize = AtomicUsize::new(0);
static MSG: AtomicU32 = AtomicU32::new(0);
/// İzlenen pencereler: blokların taskbar'ları + bildirim alanları (en çok 4 taskbar)
static WATCH: [AtomicUsize; 8] = [const { AtomicUsize::new(0) }; 8];
/// Bekleyen EV_MOVED (animasyon sırasında yüzlerce olay → tek mesaj)
static MOVED: AtomicBool = AtomicBool::new(false);

const CLASS: &str = "LowMonitorTaskbar";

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
/// Oturum panelinin `GWLP_USERDATA`'sı.
const PANEL_DATA: isize = -2;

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
        WM_LBUTTONUP if data() == PANEL_DATA => {
            if let Some(key) = row_at((lp >> 16) as i16 as i32) {
                post(EV_PANEL, key as isize);
            }
            0
        }
        WM_RBUTTONUP if data() < 0 => 0,
        WM_MOUSEMOVE if data() >= 0 => {
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_HOVER,
                hwndTrack: hwnd,
                dwHoverTime: HOVER_MS,
            };
            // SAFETY: yapı yerel, boyutu yazılı; pencere bizim.
            unsafe { TrackMouseEvent(&mut t) };
            0
        }
        WM_MOUSEHOVER if data() >= 0 => {
            post(EV_HOVER, data());
            0
        }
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

/// `place` sırasında bir taskbar'ın ölçüleri ve sıradaki bloğun sağ kenarı.
struct Dock {
    taskbar: HWND,
    ch: i32,
    dpi: u32,
    gap: i32,
    right: i32,
}

/// Taskbar göstergesi: bloklar bildirim alanının solunda yan yana; aynı taskbar'daki bloklardan
/// küçük numaralı olan daha sağda. Sahip pencerenin thread'inde oluşturulur ve kullanılır.
pub struct Bar {
    cfg: Config,
    /// Yazı tipi ailesi: her çizimde açılırsa GDI+ font dosyasını da yeniden açıyor (kare 1,55 → 1,14 ms)
    fam: *mut GpFontFamily,
    gdip: usize,
    hooks: Vec<HWINEVENTHOOK>,
    blocks: Vec<Block>,
    /// Konuşma balonları, `Bubble` sırasıyla
    bubbles: [Balloon; 2],
    panel: Panel,
    /// Son `place_bubbles` (tam ekran yoklaması, `bubble_track`)
    polled: Instant,
    /// Widget düğmesi konumu: UIA ayrı worker thread'de (ilk ihtiyaçta kurulur), burası yalnız önbelleğe bakar.
    // shortcut: düğme genişliği olaysız değişirse (hava durumu metni) kenar sonraki tam yerleşime (EV_MOVED / tema / DPI) kadar eski kalır
    widget: Option<widget::Finder>,
    /// Uyku / ekran değişimi sürerken pencereler explorer'dan sökülü kalır (`pause`); `reset` kaldırır
    paused: bool,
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
            fam: font_family(&cfg.font),
            cfg,
            gdip,
            hooks: Vec::new(),
            bubbles: [Balloon::new(), Balloon::new()],
            panel: Panel::new(),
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
}

impl Bar {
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
        self.panel_hide();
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
                            b.cache.retain(|(g, i)| {
                                g.rows == grid.rows && g.bars == grid.bars && i.h == dock.ch
                            });
                            if b.cache.len() >= CACHE_MAX {
                                b.cache.remove(0);
                            }
                            let Some(img) =
                                draw(grid, dock.ch, dock.dpi, &self.cfg, self.fam, &mut b.cols)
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
        for h in self.bubbles.iter().map(|b| b.hwnd).chain([self.panel.hwnd]) {
            if !h.is_null() {
                // SAFETY: kendi penceremiz, bir kez.
                unsafe { DestroyWindow(h) };
            }
        }
        if self.gdip != 0 {
            // SAFETY: GdiplusStartup'tan alınan jeton; aile dışındaki GDI+ nesneleri çizim sonunda silindi.
            unsafe {
                GdipDeleteFontFamily(self.fam);
                GdiplusShutdown(self.gdip);
            }
        }
    }
}

#[cfg(test)]
mod tests;
