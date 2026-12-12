//! Tek örnek devri (ADR-0053). Kilit (`Local\LowMonitorTray`) başka kopyadaysa:
//! - o kopya yanıt veriyorsa ona `WM_REBUILD` gönderilir (ikon + gösterge yeniden kurulur), bu kopya çıkar;
//! - askıdaysa (uyku dönüşü explorer'la kilitlenmiş) sonlandırılır, bu kopya devam eder.
//!
//! Eskiden ikinci kopya koşulsuz çıkıyordu: askıdaki tray kilidi tuttuğu için Başlat kısayolu tray'i
//! açamıyor, arayüz de bağlanacak tray bulamıyordu.
use lowmon_ai::win::wide;
use std::ptr;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
    },
    UI::WindowsAndMessaging::{
        FindWindowW, GetWindowThreadProcessId, PostMessageW, SMTO_ABORTIFHUNG, SMTO_BLOCK,
        SendMessageTimeoutW, WM_NULL,
    },
};

/// Çalışan kopya yanıt vermezse bu kadar beklenir
const PING_MS: u32 = 3_000;

/// Sınıf adı `LowMonitorTray` olan pencere (`lowmon-ui` ve başlatıcı da böyle bulur).
pub fn window() -> HWND {
    let class = wide("LowMonitorTray");
    // SAFETY: sınıf adı NUL sonlu.
    unsafe { FindWindowW(class.as_ptr(), ptr::null()) }
}

/// Pencere mesajlara yanıt veriyor mu (askıdaysa `SMTO_ABORTIFHUNG` hemen döner).
pub fn responsive(h: HWND) -> bool {
    let mut r = 0usize;
    // SAFETY: h başka sürecin penceresi olabilir; WM_NULL yan etkisiz.
    unsafe {
        SendMessageTimeoutW(
            h,
            WM_NULL,
            0,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            PING_MS,
            &mut r,
        ) != 0
    }
}

/// `true`: bu kopya devam etmeli (eski kopya askıdaydı, sonlandırıldı).
pub fn take_over() -> bool {
    let h = window();
    if h.is_null() {
        return false; // kopya açılış / kapanış arasında; ikinci kopya açmayız
    }
    if responsive(h) {
        // SAFETY: kuyruk mesajı; pencere yoksa yalnız başarısız döner.
        unsafe { PostMessageW(h, crate::WM_REBUILD, 0, 0) };
        return false;
    }
    let mut pid = 0;
    // SAFETY: tutamaç bu blokta açılıp kapanır; yalnız aynı kullanıcının tray süreci.
    unsafe {
        GetWindowThreadProcessId(h, &mut pid);
        let p = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
        if p.is_null() {
            lowmon_deck::log::write(&format!("askıdaki tray ({pid}) açılamadı"));
            return false;
        }
        TerminateProcess(p, 1);
        WaitForSingleObject(p, 5_000);
        CloseHandle(p);
    }
    lowmon_deck::log::write(&format!(
        "askıdaki tray ({pid}) sonlandırıldı, yeni kopya devraldı"
    ));
    true
}
