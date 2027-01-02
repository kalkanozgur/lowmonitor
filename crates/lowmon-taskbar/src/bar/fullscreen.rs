//! Bloğun monitöründe tam ekran uygulama var mı; imleç denetimi.
use super::*;

/// Windows sunum ayarı açık mı. Tam ekran pencere `fullscreen_on`'da monitör başına ölçülür: kabuğun
/// `QUNS_BUSY` / D3D durumu sistem genelidir, öteki monitördeki oyun buradaki listeyi gizlerdi.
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
pub(super) fn fullscreen_on(block: HWND) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    if presentation() {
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
