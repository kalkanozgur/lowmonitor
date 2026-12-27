//! Taskbar bulma ve kabuk ayarları (tema, Widget düğmesi).
use super::*;
use crate::pick;
use windows_sys::Win32::{
    Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MonitorFromWindow,
    },
    System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
};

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
pub(super) fn widget_possible() -> bool {
    let adv = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    reg_dword(adv, "TaskbarAl") == Some(0) && reg_dword(adv, "TaskbarDa") != Some(0)
}

pub(super) fn class_is(hwnd: HWND, names: &[&str]) -> bool {
    let mut buf = [0u16; 64];
    // SAFETY: buf 64 öğe.
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) }.max(0) as usize;
    let cls = String::from_utf16_lossy(&buf[..n]);
    names.contains(&cls.as_str())
}

/// `sel` monitörünün taskbar'ı; o monitör ya da taskbar'ı yoksa null.
pub(super) fn find_taskbar(sel: Monitor, base: Monitor) -> HWND {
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
