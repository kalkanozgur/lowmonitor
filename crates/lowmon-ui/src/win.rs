//! Windows: tek örnek, yerel saat farkı, süreç taraması + sonlandırma.

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsIconic, PostMessageW, SW_RESTORE, SetForegroundWindow, ShowWindow, WM_APP,
};
use windows::core::{PCWSTR, w};

/// Komut satırıyla açılabilen sayfalar: `(argüman, sekme, isimli olay)`. İkinci kopya olayı tetikler,
/// çalışan kopya o sekmeye geçer (taskbar göstergesi ve tray sol tık).
pub const PAGES: [(&str, i32, PCWSTR); 4] = [
    ("--live", 0, w!(r"Local\LowMonitorUi.ShowLive")),
    ("--ai", 3, w!(r"Local\LowMonitorUi.ShowAi")),
    ("--processes", 2, w!(r"Local\LowMonitorUi.ShowProcesses")),
    ("--settings", 4, w!(r"Local\LowMonitorUi.ShowSettings")),
];

/// Olay her tetiklendiğinde `f(sekme)` (arka iş parçacığında) çağrılır.
pub fn on_show_page(f: impl Fn(i32) + Send + Clone + 'static) {
    for (_, tab, name) in PAGES {
        // SAFETY: isimli olay süreç ömrü boyunca açık kalır; dizge sabit.
        let Ok(ev) = (unsafe { CreateEventW(None, false, false, name) }) else {
            continue;
        };
        let ev = ev.0 as usize; // HANDLE Send değil
        let f = f.clone();
        std::thread::spawn(move || {
            // SAFETY: ev yukarıda açılan, hiç kapatılmayan olay handle'ı.
            while unsafe { WaitForSingleObject(HANDLE(ev as _), INFINITE) }.0 == 0 {
                f(tab);
            }
        });
    }
}

/// Başlık çubuğu, görev çubuğu ve Alt+Tab simgesi: exe'ye gömülü olan (`assets/embed-icon.rs`, kimlik 1).
pub fn set_window_icon(w: &slint::winit_030::winit::window::Window) {
    use slint::winit_030::winit::dpi::PhysicalSize;
    use slint::winit_030::winit::platform::windows::{IconExtWindows, WindowExtWindows};
    use slint::winit_030::winit::window::Icon;
    let load = |logical: f64| {
        let px = (logical * w.scale_factor()).round() as u32;
        Icon::from_resource(1, Some(PhysicalSize::new(px, px))).ok()
    };
    w.set_window_icon(load(16.0));
    w.set_taskbar_icon(load(32.0));
}

/// Büyük monitörden kalan pencere küçük ekrana sığmıyorsa varsayılan boyuta döner, ortalanır. Büyütülmüş /
/// küçültülmüş pencereye dokunulmaz.
pub fn fit_to_monitor(w: &slint::winit_030::winit::window::Window) {
    use slint::winit_030::winit::dpi::{PhysicalPosition, PhysicalSize};
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    if w.is_maximized() || w.is_minimized() == Some(true) {
        return;
    }
    let Ok(pos) = w.outer_position() else { return };
    let (outer, inner) = (w.outer_size(), w.inner_size());
    let center = POINT {
        x: pos.x + outer.width as i32 / 2,
        y: pos.y + outer.height as i32 / 2,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: saf sorgu; yapı boyutuyla verilir.
    let ok = unsafe {
        GetMonitorInfoW(
            MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST),
            &mut info,
        )
    };
    if !ok.as_bool() {
        return;
    }
    let r = info.rcWork;
    let s = w.scale_factor();
    let px = |v: f64| (v * s).round() as i32;
    let frame = (
        outer.width as i32 - inner.width as i32,
        outer.height as i32 - inner.height as i32,
    );
    let Some((x, y, width, height)) = refit(
        (outer.width as i32, outer.height as i32),
        (r.left, r.top, r.right, r.bottom),
        (px(1000.0) + frame.0, px(640.0) + frame.1),
        px(20.0),
    ) else {
        return;
    };
    let _ = w.request_inner_size(PhysicalSize::new(
        (width - frame.0).max(0) as u32,
        (height - frame.1).max(0) as u32,
    ));
    w.set_outer_position(PhysicalPosition::new(x, y));
}

/// `outer` çalışma alanından (`slack`'ten fazla: görünmez kenarlıklar) taşıyorsa yeni `(x, y, en, boy)`:
/// `def` boyu (alana sığdığı kadar), ortada.
fn refit(
    outer: (i32, i32),
    work: (i32, i32, i32, i32),
    def: (i32, i32),
    slack: i32,
) -> Option<(i32, i32, i32, i32)> {
    let (ww, wh) = (work.2 - work.0, work.3 - work.1);
    if outer.0 <= ww + slack && outer.1 <= wh + slack {
        return None;
    }
    let (w, h) = (def.0.min(ww), def.1.min(wh));
    Some((work.0 + (ww - w) / 2, work.1 + (wh - h) / 2, w, h))
}

/// İkinci kopya mevcut pencereyi öne getirip çıkar (tray "Arayüzü aç" tekrar tıklanınca).
/// Ayarlar kaydedildi → tray yeniden yükler (`lowmon-tray` `WM_RELOAD`). bit 0 = ai + taskbar, bit 1 = deck.
/// Tray kapalıysa `false` (ayar sonraki açılışta okunur).
pub fn tray_reload(bits: usize) -> bool {
    // SAFETY: sınıf adı sabit; pencere bulunmazsa çağrı yapılmaz.
    unsafe {
        match FindWindowW(w!("LowMonitorTray"), None) {
            Ok(h) => PostMessageW(
                Some(h),
                WM_APP + 6,
                windows::Win32::Foundation::WPARAM(bits),
                windows::Win32::Foundation::LPARAM(0),
            )
            .is_ok(),
            Err(_) => false,
        }
    }
}

/// Arka plan uygulaması (tray) açık mı.
pub fn tray_running() -> bool {
    // SAFETY: saf sorgu, sınıf adı sabit.
    unsafe { FindWindowW(w!("LowMonitorTray"), None) }.is_ok()
}

/// Yanımızdaki `lowmon-tray.exe`'yi başlatır; çalışan kopya varsa yenisi kendiliğinden çıkar.
pub fn start_tray() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe.with_file_name("lowmon-tray.exe")).spawn();
    }
}

/// Nokta bağlı bir monitörde mi (fiziksel koordinat).
pub fn on_screen(x: i32, y: i32) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint};
    // SAFETY: saf sorgu.
    !unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.is_invalid()
}

/// Tray menü komutu (ADR-0055). Tray'in açacağı pencere (Notepad, UAC, kutu) öne gelebilsin diye odak hakkı verilir.
pub fn tray_cmd(id: usize) -> bool {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, GetWindowThreadProcessId,
    };
    // SAFETY: sınıf adı sabit; pencere bulunmazsa çağrı yapılmaz, pid yerel çıkış parametresi.
    unsafe {
        let Ok(h) = FindWindowW(w!("LowMonitorTray"), None) else {
            return false;
        };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        PostMessageW(
            Some(h),
            lowmon_core::tray::WM_TRAY_CMD,
            WPARAM(id),
            LPARAM(0),
        )
        .is_ok()
    }
}

/// Tray'den durum ister (ADR-0055). Tray kapalı, askıda ya da eski sürümse `None`.
/// 2 s'ye kadar bloklar: çağıran ayrı thread'de çalıştırır.
pub fn tray_status() -> Option<std::collections::HashMap<String, String>> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{SMTO_ABORTIFHUNG, SendMessageTimeoutW};
    let path = lowmon_core::tray::status_path();
    let _ = std::fs::remove_file(&path); // önceki isteğin dosyası yanıt sanılmasın
    // SAFETY: sınıf adı sabit; pencere bulunmazsa çağrı yapılmaz, mesaj işaretçi taşımaz.
    let sent = unsafe {
        let h = FindWindowW(w!("LowMonitorTray"), None).ok()?;
        SendMessageTimeoutW(
            h,
            lowmon_core::tray::WM_TRAY_STATUS,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            2000,
            None,
        )
    };
    if sent.0 == 0 {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    Some(lowmon_core::tray::parse_status(&text))
}

pub fn single_instance(page: Option<i32>) -> bool {
    // SAFETY: isimli mutex süreç ömrü boyunca açık kalır (handle bilerek kapatılmaz); dizgeler sabit.
    unsafe {
        let _ = CreateMutexW(None, false, w!(r"Local\LowMonitorUi"));
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
        if let Ok(h) = FindWindowW(None, w!("LowMonitor")) {
            // Yalnız simge durumundakine: tam ekran pencereyi küçültürdü. SW_SHOW da olmaz, sürecin ilk
            // ShowWindow'u başlatanın istediği boyutu (tray: SW_SHOWNORMAL) uygular.
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
        }
        if let Some((_, _, name)) = PAGES.iter().find(|p| Some(p.1) == page)
            && let Ok(ev) = CreateEventW(None, false, false, *name)
        {
            let _ = SetEvent(ev);
        }
    }
    false
}

/// Yerel saat farkı deck'te (AI raporu da kullanır, LowDeck ADR-0009).
pub use lowmon_deck::utc_offset_s;

// ---------------- Süreçler (LM spek §9.4, §10) ----------------

use crate::procs::exit;
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE};
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{SHOW_WINDOW_CMD, SW_HIDE, SW_SHOWNORMAL};

/// Tarama ve sonlandırma deck'te (LowDeck ADR-0009 telefonla ortak).
pub use lowmon_deck::procs::{kill, scan};

/// Handle'ı kapsam sonunda kapatır.
struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: ShellExecuteExW'den alınan geçerli handle, bir kez kapatılır.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Süreç ayrıntısı (Süreçler paneli, seçimde bir kez): tam yol + komut satırı. Erişim yoksa `None`.
pub fn proc_details(pid: u32) -> (Option<String>, Option<String>) {
    use windows::Wdk::System::Threading::{
        NtQueryInformationProcess, ProcessCommandLineInformation,
    };
    use windows::Win32::Foundation::UNICODE_STRING;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;
    // SAFETY: yalnız sorgu hakkıyla açılır, Owned kapatır.
    let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return (None, None);
    };
    let h = Owned(h);
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    // SAFETY: buf n karakter, API n'yi yazılan uzunlukla günceller.
    let path = unsafe {
        QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n)
    }
    .ok()
    .map(|_| String::from_utf16_lossy(&buf[..n as usize]));
    // Yanıt: UNICODE_STRING başlığı + hemen ardından metin (aynı tamponda); u64 → hizalı
    let mut out = vec![0u64; 4096];
    let mut len = 0u32;
    // SAFETY: tampon boyutu bayt olarak verilir; başarıda Buffer tamponun içini gösterir ve Length bayttır.
    let cmd = unsafe {
        let st = NtQueryInformationProcess(
            h.0,
            ProcessCommandLineInformation,
            out.as_mut_ptr().cast(),
            (out.len() * 8) as u32,
            &mut len,
        );
        if st.is_ok() {
            let u = &*(out.as_ptr() as *const UNICODE_STRING);
            (!u.Buffer.is_null()).then(|| {
                String::from_utf16_lossy(std::slice::from_raw_parts(
                    u.Buffer.0,
                    u.Length as usize / 2,
                ))
            })
        } else {
            None
        }
    };
    (path, cmd)
}

/// Takas dosyalarında duran bellek, bayt; takas dosyası yoksa `None`.
pub fn page_file() -> Option<u64> {
    use windows::Win32::System::ProcessStatus::{ENUM_PAGE_FILE_INFORMATION, EnumPageFilesW};
    use windows::core::BOOL;
    const PAGE: u64 = 4096; // x64 ve ARM64 Windows
    unsafe extern "system" fn add(
        sum: *mut core::ffi::c_void,
        i: *mut ENUM_PAGE_FILE_INFORMATION,
        _: PCWSTR,
    ) -> BOOL {
        // SAFETY: `sum` aşağıdaki yerel değişken, `i` çağrı boyunca geçerli.
        unsafe {
            let sum = &mut *sum.cast::<Option<u64>>();
            *sum = Some(sum.unwrap_or(0) + (*i).TotalInUse as u64);
        }
        true.into()
    }
    let mut pages: Option<u64> = None;
    // SAFETY: geri çağrı yalnız bu çağrı sürerken çalışır.
    unsafe { EnumPageFilesW(Some(add), (&raw mut pages).cast()) }.ok()?;
    Some(pages? * PAGE)
}

/// Pil: (yüzde, güç mW; eksi = boşalıyor). Pil yoksa `None`; güç bilinmiyorsa 0.
pub fn battery() -> Option<(u32, i32)> {
    use windows::Win32::System::Power::{
        CallNtPowerInformation, GetSystemPowerStatus, SYSTEM_BATTERY_STATE, SYSTEM_POWER_STATUS,
        SystemBatteryState,
    };
    // Yüzde Windows'unkiyle aynı olsun: MaxCapacity bazı pillerde fabrika kapasitesidir
    let mut p = SYSTEM_POWER_STATUS::default();
    // SAFETY: API yalnız verilen yapıyı doldurur.
    unsafe { GetSystemPowerStatus(&mut p) }.ok()?;
    if p.BatteryLifePercent > 100 {
        return None; // 255 = bilinmiyor / pil yok
    }
    let mut s = SYSTEM_BATTERY_STATE::default();
    // SAFETY: çıktı tamponu yapının kendisi, boyutu doğru; girdi yok.
    let st = unsafe {
        CallNtPowerInformation(
            SystemBatteryState,
            None,
            0,
            Some((&raw mut s).cast()),
            size_of::<SYSTEM_BATTERY_STATE>() as u32,
        )
    };
    if st.is_err() || !s.BatteryPresent {
        return None;
    }
    // 0x80000000 = bilinmiyor
    let mw = s.Rate as i32;
    Some((
        u32::from(p.BatteryLifePercent),
        if mw == i32::MIN { 0 } else { mw },
    ))
}

/// Exe'yi Gezgin'de seçili gösterir. Yol `QueryFullProcessImageNameW`'den gelir (Windows yolunda `"` olamaz).
pub fn reveal(path: &str) {
    if path.is_empty() {
        return;
    }
    // Gezgin tam yoluyla: çalışma klasöründeki sahte bir `explorer.exe` çalışmasın
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let file: Vec<u16> = format!(r"{root}\explorer.exe")
        .encode_utf16()
        .chain([0])
        .collect();
    let args: Vec<u16> = format!(r#"/select,"{path}""#)
        .encode_utf16()
        .chain([0])
        .collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: info tam dolduruldu, dizgeler çağrı boyunca yaşar. Başarısızlık sessiz: pencere açılmaz.
    unsafe {
        let _ = ShellExecuteExW(&mut info);
    }
}

/// Yükseltilmiş kopya: `lowmon-ui.exe --kill <pid> <ctime> …` (tek UAC). Aynı kontroller orada tekrar yapılır.
/// Bloklar (UAC + çıkış beklenir): çağıran ayrı thread'de çalıştırır.
pub fn kill_elevated(list: &[(u32, i64)]) -> i32 {
    let args: String = list.iter().map(|(p, c)| format!(" {p} {c}")).collect();
    runas(&format!("--kill{args}"), SW_HIDE, true)
}

/// Yükseltilmiş kopya: `lowmon-ui.exe --service-settings` (UAC, ADR-0030 eki); çıkışı beklenmez.
/// UAC istemi sürerken bloklar: çağıran ayrı thread'de çalıştırır.
pub fn service_settings_elevated() -> i32 {
    runas("--service-settings", SW_SHOWNORMAL, false)
}

/// `ShellExecuteExW(runas)` ile bu exe; `wait` ise çıkış kodu, değilse başlatma sonucu.
fn runas(args: &str, show: SHOW_WINDOW_CMD, wait: bool) -> i32 {
    let Some(exe) = std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(String::from))
    else {
        return exit::FAILED;
    };
    let file: Vec<u16> = exe.encode_utf16().chain([0]).collect();
    let args: Vec<u16> = args.encode_utf16().chain([0]).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: show.0,
        ..Default::default()
    };
    // SAFETY: info tam dolduruldu, dizgeler çağrı boyunca yaşar.
    if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
        return if e.code() == ERROR_CANCELLED.to_hresult() {
            exit::CANCELLED
        } else {
            exit::FAILED
        };
    }
    let h = Owned(info.hProcess);
    if !wait {
        return exit::OK;
    }
    let mut code = exit::FAILED as u32;
    // SAFETY: h, SEE_MASK_NOCLOSEPROCESS ile dönen süreç handle'ı.
    unsafe {
        WaitForSingleObject(h.0, INFINITE);
        let _ = GetExitCodeProcess(h.0, &mut code);
    }
    code as i32
}

/// Servise `Control::ReloadConfig` (yalnız yükseltilmiş kopyada geçer: Admin token, spek §6.1).
/// Yanıt toplayıcı döngüsünün bir tick'i kadar sürebilir: çağıran ayrı thread'de çalıştırır.
pub fn reload_service() -> Result<(), String> {
    use lowmon_core::proto::{self, ClientMsg, Control};
    let mut f = open_service()?;
    proto::write(&mut f, &ClientMsg::Control(Control::ReloadConfig)).map_err(|e| e.to_string())?;
    ack(&mut f)
}

/// Servis pipe'ına bağlanır ve `Hello` gönderir.
pub fn open_service() -> Result<std::fs::File, String> {
    use lowmon_core::proto::{self, ClientMsg, PIPE_NAME, PROTO, Role};
    use std::os::windows::fs::OpenOptionsExt;
    // GENERIC_READ | FILE_WRITE_DATA: GENERIC_WRITE pipe DACL'ında yok (ADR-0018, tray ile aynı)
    let mut f = std::fs::OpenOptions::new()
        .access_mode(0x8000_0000 | 0x0002)
        .open(PIPE_NAME)
        .map_err(|e| format!("pipe: {e}"))?;
    let hello = ClientMsg::Hello {
        proto: PROTO,
        role: Role::Viewer,
    };
    proto::write(&mut f, &hello).map_err(|e| e.to_string())?;
    // Servis Hello'yu da Ack'ler (`lowmon-svc` `pipe.rs`)
    ack(&mut f)?;
    Ok(f)
}

fn ack(r: &mut impl std::io::Read) -> Result<(), String> {
    use lowmon_core::proto::{self, ServerMsg};
    match proto::read::<ServerMsg>(r).map_err(|e| e.to_string())? {
        ServerMsg::Ack => Ok(()),
        ServerMsg::Error { code } => Err(format!("{code:?}")),
        _ => Err("?".into()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn control_result_is_the_second_reply() {
        use lowmon_core::proto::{ErrorCode, ServerMsg, encode};
        let code = ErrorCode::Forbidden;
        let mut b = encode(&ServerMsg::Ack).unwrap();
        b.extend(encode(&ServerMsg::Error { code }).unwrap());
        let mut r = b.as_slice();
        assert_eq!(super::ack(&mut r), Ok(())); // Hello
        assert!(super::ack(&mut r).is_err()); // ReloadConfig reddedildi
    }

    #[test]
    fn oversized_window_returns_to_default() {
        // 1920×1020 çalışma alanı (%125), pencere büyük monitörden 1936×1090 gelmiş
        let work = (0, 0, 1920, 1020);
        assert_eq!(
            super::refit((1936, 1090), work, (1266, 839), 25),
            Some((327, 90, 1266, 839))
        );
        // sığan ve yalnız görünmez kenarlık kadar taşan pencereye dokunulmaz
        assert_eq!(super::refit((1400, 900), work, (1266, 839), 25), None);
        assert_eq!(super::refit((960, 1030), work, (1266, 839), 25), None);
        // varsayılan bile sığmıyorsa alana kırpılır; soldaki monitör (eksi koordinat)
        assert_eq!(
            super::refit((2000, 900), (-1280, 0, 0, 720), (1266, 839), 25),
            Some((-1273, 0, 1266, 720))
        );
    }

    #[test]
    fn own_details() {
        let (path, cmd) = super::proc_details(std::process::id());
        assert!(path.is_some_and(|p| p.ends_with(".exe")));
        assert!(cmd.is_some_and(|c| c.contains("lowmon_ui")));
    }
}
