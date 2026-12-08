//! `LowMonitor.exe` (ADR-0049): Başlat menüsü başlatıcısı. Yanındaki kurulu bileşenleri açar ve çıkar:
//! - `lowmon-tray.exe`: tek örnek; zaten çalışıyorsa yeni kopya kendisi çıkar
//! - `lowmon-net.exe`: yalnız kurulumda LAN açıldıysa ve çalışmıyorsa (tek örnek kilidi yok), gizli konsolla
//! - `lowmon-ui.exe`: tek örnek; açıksa var olan pencere öne gelir
//!
//! Servis kullanıcı yetkisiyle başlatılamaz: durmuşsa yalnız uyarır. Olmayan bileşen sessizce atlanır.
#![cfg_attr(windows, windows_subsystem = "windows")]

/// Kurulumun LAN kaydı (`HKLM\Software\LowMonitor` `Lan`): yoksa eski kurulum = açık (kurucunun `LanOn`'u gibi).
fn lan_on(value: Option<u32>) -> bool {
    value != Some(0)
}

fn main() {
    #[cfg(windows)]
    win::run();
}

#[cfg(windows)]
mod win {
    use std::path::Path;
    use std::ptr::null;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW,
    };
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_MANAGER_CONNECT,
        SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STATUS,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MB_ICONWARNING, MessageBoxW, SW_HIDE, SW_SHOWNORMAL,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// Exe varsa başlatır.
    fn start(exe: &Path, show: i32) {
        if !exe.exists() {
            return;
        }
        let path = wide(&exe.to_string_lossy());
        // SAFETY: dizge NUL sonlu, çağrı boyunca yaşar; sahip pencere yok.
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                null(),
                path.as_ptr(),
                null(),
                null(),
                show,
            )
        };
    }

    fn lan_value() -> Option<u32> {
        let (key, name) = (wide(r"Software\LowMonitor"), wide("Lan"));
        let (mut v, mut n) = (0u32, 4u32);
        // SAFETY: çıktı tamponu 4 bayt, boyutuyla verilir; dizgeler NUL sonlu.
        let r = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&raw mut v).cast(),
                &mut n,
            )
        };
        (r == 0).then_some(v)
    }

    /// Aynı adlı süreç çalışıyor mu (büyük/küçük harf duyarsız).
    fn running(exe: &str) -> bool {
        // SAFETY: anlık görüntü yalnız bu blokta; giriş yapısı boyutuyla başlatılır.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return false;
            }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut e) != 0;
            let mut found = false;
            while ok && !found {
                let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
                found = String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case(exe);
                ok = Process32NextW(snap, &mut e) != 0;
            }
            CloseHandle(snap);
            found
        }
    }

    /// Servis kurulu ama çalışmıyorsa `true` (kurulu değilse / sorgulanamazsa `false`: uyarı yok).
    fn service_stopped() -> bool {
        let name = wide("LowMonitor");
        // SAFETY: tutamaçlar bu blokta açılıp kapanır; durum yapısı yerel.
        unsafe {
            let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
            if scm.is_null() {
                return false;
            }
            let svc = OpenServiceW(scm, name.as_ptr(), SERVICE_QUERY_STATUS);
            let mut st: SERVICE_STATUS = std::mem::zeroed();
            let stopped = !svc.is_null()
                && QueryServiceStatus(svc, &mut st) != 0
                && st.dwCurrentState != SERVICE_RUNNING
                && st.dwCurrentState != SERVICE_START_PENDING;
            if !svc.is_null() {
                CloseServiceHandle(svc);
            }
            CloseServiceHandle(scm);
            stopped
        }
    }

    pub fn run() {
        let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(Path::to_path_buf))
        else {
            return;
        };
        start(&dir.join("lowmon-tray.exe"), SW_SHOWNORMAL);
        if super::lan_on(lan_value()) && !running("lowmon-net.exe") {
            start(&dir.join("lowmon-net.exe"), SW_HIDE);
        }
        start(&dir.join("lowmon-ui.exe"), SW_SHOWNORMAL);
        if service_stopped() {
            // SAFETY: argümansız.
            let turkish = unsafe { GetUserDefaultUILanguage() } & 0x3FF == 0x1F;
            let text = if turkish {
                "LowMonitor servisi çalışmıyor: geçmiş ve alarmlar kaydedilmiyor.\n\nHizmetler (services.msc) → LowMonitor → Başlat (yönetici gerekir)."
            } else {
                "The LowMonitor service is not running: history and alarms are not recorded.\n\nServices (services.msc) → LowMonitor → Start (requires admin)."
            };
            let (text, title) = (wide(text), wide("LowMonitor"));
            // SAFETY: NUL sonlu dizgeler; modal kutu.
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    text.as_ptr(),
                    title.as_ptr(),
                    MB_ICONWARNING,
                )
            };
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn lan_registry() {
        assert!(super::lan_on(Some(1)));
        assert!(!super::lan_on(Some(0)));
        assert!(super::lan_on(None)); // kayıt yok: eski kurulum, kurucu da açık sayar
    }
}
