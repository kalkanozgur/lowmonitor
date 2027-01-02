//! lowmon-tray (spek §8): tray ikonu (CPU/RAM çift çubuk) + tooltip, pipe'tan 2 s'de bir Sample.
//! Alarm (ADR-0028): `CH_EVENT` abonesi; AlarmRaise → balon (1 saat sessize alınabilir).
//! Telefon sunucusu (ADR-0031): `lowmon-deck` aynı süreçte; tooltip'te bağlı telefon.
//! AI kullanımı (ADR-0032): `ai` modülü; taskbar göstergesi.
//! Taskbar tekerleği → ses (ADR-0039): `volume` modülü (lowvolume lib); menüde "Ses ▸".
//! Spekten farkı: windows-rs yerine windows-sys (diğer crate'lerle aynı, ADR-0018).
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod ai;
mod autostart;
mod diag;
mod guard;
mod prefs;
mod shell;
mod single;
mod sys;
mod update;
mod volume;

use lowmon_ai::text::tr;
use lowmon_ai::win::wide;
use lowmon_deck::tomlw::Val;

use lowmon_core::{
    metrics::{EventKind, Sample},
    proto::{self, CH_EVENT, CH_SAMPLE, ClientMsg, PROTO, Role, ServerMsg},
};
use std::{
    cell::{Cell, RefCell},
    os::windows::fs::OpenOptionsExt,
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW,
        SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::CreateMutexW,
    },
    UI::{
        Shell::{NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW},
        WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HICON, IDYES,
            MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNO, MSG, MessageBoxW,
            PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
            SetForegroundWindow, TranslateMessage, WM_APP, WM_DESTROY, WM_DISPLAYCHANGE,
            WM_LBUTTONUP, WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW,
        },
    },
};

mod icon;
mod menu;
mod pipe;
mod status;
mod update_ui;
use {icon::*, menu::*, pipe::*, status::*, update_ui::*};

const WM_TRAY: u32 = WM_APP + 1;
const WM_DATA: u32 = WM_APP + 2;
/// `lowmon-ui` Ayarlar kaydetti (`lowmon-ui/src/win.rs` ile aynı): wParam bit 0 = ai + taskbar, bit 1 = deck.
const WM_RELOAD: u32 = WM_APP + 6;
/// IPv4 adresi eklendi/silindi (`NotifyUnicastIpAddressChange`): telefon dinleyicisi yeni IP'ye geçsin mi?
const WM_NETCHANGE: u32 = WM_APP + 7;
/// Sürüm denetimi / indirme bitti (`update.rs` worker thread'inden); wParam = elle mi tetiklendi.
const WM_UPDATE: u32 = WM_APP + 8;
const WM_UPDATE_DL: u32 = WM_APP + 9;
/// Gönderilmiş (sent) mesajlardan ertelenen gösterge işi (ADR-0053); wParam = `DEFER_*`.
/// Gönderilmiş mesaj, tray explorer'ı beklerken (`BAR` ödünçteyken) de gelir: göstergeye yalnız kuyruktan dokunulur.
const WM_DEFER: u32 = WM_APP + 11;
const DEFER_PAUSE: usize = 1;
const DEFER_THEME: usize = 2;
const DEFER_MENU: usize = 3;
const DEFER_CLICK: usize = 4;
/// İkinci tray kopyası (Başlat kısayolu / autostart) → çalışan kopya: ikon + göstergeyi yeniden kur
pub(crate) const WM_REBUILD: u32 = WM_APP + 12;
/// Uyandıktan / ekran değişiminden sonra göstergeyi geri kurma gecikmesi (explorer taskbar'ı kursun)
const RESUME_MS: u32 = 5_000;
const DISPLAY_MS: u32 = 3_000;
/// Açılıştan 60 sn sonra ilk denetim, sonra 24 saatte bir
const TIMER_UPDATE: usize = 0xA7;
const UPDATE_FIRST_MS: u32 = 60_000;
const UPDATE_EVERY_MS: u32 = 86_400_000;
/// Monitör değişiminden sonra taskbar bloklarını bir kez daha kuran tek seferlik zamanlayıcı
const TIMER_DISPLAY: usize = 0xA2;
const ID_UI: usize = lowmon_core::tray::cmd::UI;
const ID_MUTE: usize = lowmon_core::tray::cmd::MUTE;
const ID_EXIT: usize = lowmon_core::tray::cmd::EXIT;
const ID_AUTO: usize = lowmon_core::tray::cmd::AUTO;
const ID_CFG: usize = lowmon_core::tray::cmd::DECK_CFG;
const ID_RELOAD: usize = lowmon_core::tray::cmd::DECK_RELOAD;
const ID_LOG: usize = lowmon_core::tray::cmd::DECK_LOG;
const ID_FIREWALL: usize = lowmon_core::tray::cmd::FIREWALL;
/// Taskbar blokları (`taskbar.toml` `[sys] enabled` / `[ai] enabled`)
const ID_TB_SYS: usize = lowmon_core::tray::cmd::TB_SYS;
const ID_TB_AI: usize = lowmon_core::tray::cmd::TB_AI;
/// Sistem ızgarası hücreleri (`SYS_CELLS` sırası, 60..=68) ve yazı boyu (`SIZES`, 70..=73), ADR-0053
const ID_CELL: usize = lowmon_core::tray::cmd::CELL;
const ID_CELL_LAST: usize = ID_CELL + lowmon_taskbar::SYS_CELLS.len() - 1;
const ID_SIZE: usize = lowmon_core::tray::cmd::SIZE;
const ID_SIZE_LAST: usize = ID_SIZE + lowmon_taskbar::SIZES.len() - 1;
/// Güncelleme, kalıcı balon tercihi, telefon LAN anahtarı (ai: 20–27, volume: 40–42)
const ID_UPDATE_NOW: usize = lowmon_core::tray::cmd::UPDATE_NOW;
const ID_UPDATE_NOTES: usize = lowmon_core::tray::cmd::UPDATE_NOTES;
const ID_UPDATE_AUTO: usize = lowmon_core::tray::cmd::UPDATE_AUTO;
const ID_BALLOONS: usize = lowmon_core::tray::cmd::BALLOONS;
const ID_LAN: usize = lowmon_core::tray::cmd::LAN;
/// Tanılama ▸ (ADR-0043)
const ID_DIAG_REPORT: usize = lowmon_core::tray::cmd::DIAG_REPORT;
const ID_DIAG_DIR: usize = lowmon_core::tray::cmd::DIAG_DIR;
const ID_DIAG_SEND: usize = lowmon_core::tray::cmd::DIAG_SEND;
const ID_ALARM_DISMISS: usize = lowmon_core::tray::cmd::ALARM_DISMISS;
const RATE_MS: u32 = 2_000;
const RETRY: Duration = Duration::from_secs(10);
const MUTE_MS: u64 = 3_600_000;

static LATEST: Mutex<Option<Live>> = Mutex::new(None);
static HWND_: AtomicUsize = AtomicUsize::new(0);
/// Şu an Raised kural id'leri (servisten `Alarms` + olaylar).
static ALARMS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Gösterilmeyi bekleyen balon: (güncelleme bilgisi mi, metin); değilse alarm.
static BALLOON: Mutex<Option<(bool, String)>> = Mutex::new(None);
/// Sessiz bitişi (GetTickCount64 ms); 0 = sessiz değil. Yalnız tray belleğinde.
static MUTE_UNTIL: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static ICON: Cell<HICON> = const { Cell::new(ptr::null_mut()) };
    /// `ICON`'un pikselleri; kabuk simgeyi almadıysa `None`
    static ICON_PX: RefCell<Option<Vec<u32>>> = const { RefCell::new(None) };
    /// Toplam RAM, açılışta bir kez (simge + sistem ızgarası).
    pub(crate) static TOTAL_KB: Cell<u64> = const { Cell::new(0) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    /// Telefon sunucusu; yalnız UI thread'inde (menü, tooltip).
    static DECK: RefCell<Option<lowmon_deck::Running>> = const { RefCell::new(None) };
    /// Son dinleme hatası (port kullanımda vb.); menüde gösterilir.
    static DECK_ERR: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Alarm balonu gösterilsin mi: kalıcı tercih (`tray.toml`) açık ve 1 saatlik sessize alma yok.
fn balloons_on() -> bool {
    prefs::balloons() && !muted()
}

fn muted() -> bool {
    // SAFETY: parametresiz, yan etkisiz.
    let now = unsafe { GetTickCount64() };
    now < MUTE_UNTIL.load(Ordering::Relaxed)
}

/// Modal ileti; sonuç `IDYES` vb. En üstte ve odakta, arayüz açıksa onun monitöründe açılır.
pub fn msgbox(text: &str, title: &str, flags: u32) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowRect, IsIconic, MB_SETFOREGROUND, MB_TOPMOST, SWP_NOACTIVATE,
        SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    };
    let owner = HWND_.load(Ordering::Relaxed) as HWND;
    // SAFETY: NUL sonlu dizgeler. Sahip kendi gizli penceremiz; arayüz penceresi sahip yapılmaz (başka süreç:
    // tray ölürse pencere kilitli kalırdı), yalnız konumu okunur. Kutu sahibin monitöründe ortalanır.
    unsafe {
        let ui = FindWindowW(ptr::null(), wide("LowMonitor").as_ptr());
        if !ui.is_null() && IsIconic(ui) == 0 {
            let mut r = std::mem::zeroed();
            if GetWindowRect(ui, &mut r) != 0 {
                let f = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                SetWindowPos(owner, ptr::null_mut(), x, y, 0, 0, f);
            }
        }
        MessageBoxW(
            owner,
            wide(text).as_ptr(),
            wide(title).as_ptr(),
            flags | MB_TOPMOST | MB_SETFOREGROUND,
        )
    }
}

/// `deck.toml`'u (yoksa `agent.cfg` göçü) okuyup dinlemeyi (yeniden) açar. Hata menüde görünür;
/// `show` (kullanıcı tıkladı) ise ayrıca kutu. Açılışta kutu yok: port kurulu agent'ta olabilir (ADR-0031).
fn deck_reload(show: bool) {
    let r = lowmon_deck::load_or_create(&lowmon_deck::config_path(), &lowmon_deck::legacy_path())
        .map_err(|e| e.to_string())
        .and_then(|c| DECK.with_borrow_mut(|d| d.as_mut().map_or(Ok(()), |d| d.reload(c))));
    let err = r.err();
    if let Some(e) = &err {
        lowmon_deck::log::write(&format!("telefon dinlenemedi: {e}"));
        if show {
            msgbox(
                e,
                tr("LowMonitor telefon", "LowMonitor phone"),
                MB_ICONERROR,
            );
        }
    }
    DECK_ERR.replace(err);
}

/// IPv4 adres değişimlerine abone olur (olay tabanlı, polling yok); geri çağrı sistem thread'inde → UI thread'ine mesaj.
/// Tutamaç süreç boyunca yaşar (kapatılmaz). Abonelik olmazsa yalnız açılıştaki düşme (`listen`) kalır.
fn watch_ip() {
    use windows_sys::Win32::{
        Foundation::HANDLE,
        NetworkManagement::IpHelper::{
            MIB_NOTIFICATION_TYPE, MIB_UNICASTIPADDRESS_ROW, NotifyUnicastIpAddressChange,
        },
        Networking::WinSock::AF_INET,
    };
    unsafe extern "system" fn cb(
        _: *const std::ffi::c_void,
        _: *const MIB_UNICASTIPADDRESS_ROW,
        _: MIB_NOTIFICATION_TYPE,
    ) {
        // SAFETY: PostMessageW thread güvenli; pencere yoksa çağrı sessizce düşer.
        unsafe { PostMessageW(HWND_.load(Ordering::Relaxed) as HWND, WM_NETCHANGE, 0, 0) };
    }
    let mut h: HANDLE = ptr::null_mut();
    // SAFETY: geri çağrı 'static fonksiyon, bağlam yok; h çıkış parametresi.
    let r = unsafe { NotifyUnicastIpAddressChange(AF_INET, Some(cb), ptr::null(), false, &mut h) };
    if r != 0 {
        lowmon_deck::log::write(&format!("IP değişimi izlenemiyor: {r}"));
    }
}

/// WM_SETTINGCHANGE lParam'ı (NUL sonlu UTF-16 ya da NULL) `name` mi?
fn setting_is(lp: LPARAM, name: &str) -> bool {
    if lp == 0 {
        return false;
    }
    let p = lp as *const u16;
    // SAFETY: sistem lParam'ı NUL sonlu dizge; en fazla name.len()+1 öğe okunur.
    let got = (0..=name.len())
        .map(|i| unsafe { *p.add(i) })
        .take_while(|&c| c != 0);
    got.eq(name.encode_utf16())
}

/// Göstergeyi kuyruk mesajıyla söker ve `ms` sonra geri kurar (`TIMER_DISPLAY`); `ms` = 0 → yalnız söker
/// (uyanış ayrıca kurar). Gönderilmiş mesaj işleyicilerinden güvenle çağrılır: `BAR`'a dokunmaz.
fn defer_pause(hwnd: HWND, ms: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};
    // SAFETY: kendi penceremiz / zamanlayıcımız; aynı kimlikle yeniden kurmak süreyi baştan başlatır.
    unsafe {
        PostMessageW(hwnd, WM_DEFER, DEFER_PAUSE, 0);
        if ms == 0 {
            KillTimer(hwnd, TIMER_DISPLAY);
        } else {
            SetTimer(hwnd, TIMER_DISPLAY, ms, None);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_DATA => {
            notify(hwnd, NIM_MODIFY);
            sys::sync(hwnd); // sensör abonesi geldiyse iş parçacığını aç
            sys::render();
        }
        // Sensör okuması geldi; servis çalışıyorsa çizim zaten WM_DATA ritminde (2 s'de iki çizim olmasın)
        sys::WM_SYS if LATEST.lock().unwrap_or_else(|e| e.into_inner()).is_none() => sys::render(),
        // Menü kendi ileti döngüsünü çalıştırır: `BAR` ödünçteyken içeriden açılmasın diye kuyruktan
        WM_TRAY if lp as u32 == WM_RBUTTONUP => {
            // SAFETY: kendi penceremiz.
            unsafe { PostMessageW(hwnd, WM_DEFER, DEFER_MENU, 0) };
        }
        WM_TRAY if lp as u32 == WM_LBUTTONUP => {
            // SAFETY: kendi penceremiz.
            unsafe { PostMessageW(hwnd, WM_DEFER, DEFER_CLICK, 0) };
        }
        ai::WM_AI => ai::render(),
        // Adres değişimi birkaç bildirim üretir (eski sil + yeni ekle); bind hâlâ doğruysa iş yok.
        WM_NETCHANGE if DECK.with_borrow(|d| d.as_ref().is_some_and(|d| d.bind_stale())) => {
            lowmon_deck::log::write("IP değişti, telefon dinleyicisi yeniden açılıyor");
            deck_reload(false);
            notify(hwnd, NIM_MODIFY);
        }
        WM_UPDATE => on_update(hwnd, wp != 0),
        WM_UPDATE_DL => match update::take_ready() {
            Some((path, sha)) => update::launch(hwnd, &path, &sha),
            None => {
                if let update::Status::Failed(e) = update::status() {
                    msgbox(
                        &e,
                        tr("LowMonitor güncelleme", "LowMonitor update"),
                        MB_ICONERROR,
                    );
                }
            }
        },
        WM_TIMER if wp == TIMER_UPDATE => {
            // ilk denetimden sonra 24 saatlik periyot
            // SAFETY: kendi zamanlayıcımız.
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::SetTimer(
                    hwnd,
                    TIMER_UPDATE,
                    UPDATE_EVERY_MS,
                    None,
                )
            };
            if prefs::update_check() {
                update::start_check(hwnd, WM_UPDATE, false);
            }
        }
        // ADR-0055: arayüzden menü komutu (izin listesi) / durum isteği
        lowmon_core::tray::WM_TRAY_CMD => {
            if lowmon_core::tray::remote_allowed(wp) {
                command(hwnd, wp);
            }
        }
        lowmon_core::tray::WM_TRAY_STATUS => write_status(),
        WM_RELOAD => {
            if wp & 1 != 0 {
                ai::start(hwnd);
            }
            if wp & 2 != 0 {
                deck_reload(true);
                notify(hwnd, NIM_MODIFY);
            }
        }
        // Çözünürlük / monitör değişti (oyun tam ekrana geçti, monitör uyandı): bloklar hemen sökülür,
        // değişim durulunca (son mesajdan DISPLAY_MS sonra) taskbar'larına yeniden kurulur (ADR-0053).
        WM_DISPLAYCHANGE => {
            lowmon_deck::log::write(&format!(
                "ekran değişti: {}×{}",
                lp & 0xFFFF,
                (lp >> 16) & 0xFFFF
            ));
            defer_pause(hwnd, DISPLAY_MS);
        }
        // Uyku: explorer uyanışta taskbar'ı yeniden kurarken bizim alt pencerelerimizi beklemesin
        WM_POWERBROADCAST => {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
            };
            match wp as u32 {
                PBT_APMSUSPEND => {
                    lowmon_deck::log::write("güç: uyku");
                    defer_pause(hwnd, 0);
                }
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => {
                    lowmon_deck::log::write("güç: uyanış");
                    defer_pause(hwnd, RESUME_MS);
                }
                _ => {}
            }
            return 1; // TRUE
        }
        WM_DEFER if wp == DEFER_PAUSE => {
            lowmon_deck::log::write("gösterge söküldü");
            ai::pause();
        }
        WM_DEFER if wp == DEFER_MENU => menu(hwnd),
        WM_DEFER if wp == DEFER_CLICK => left_click(hwnd),
        WM_DEFER if wp == DEFER_THEME => {
            shell::theme_menu();
            ai::render();
            sys::render();
            ai::theme_changed();
        }
        WM_REBUILD => {
            lowmon_deck::log::write("ikinci kopya: ikon ve gösterge yeniden kuruluyor");
            notify(hwnd, NIM_ADD);
            ai::taskbar_created();
        }
        ai::WM_HOOK => ai::drain_hooks(),
        WM_TIMER if wp == TIMER_DISPLAY => {
            // SAFETY: kendi zamanlayıcımız.
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, TIMER_DISPLAY) };
            lowmon_deck::log::write("gösterge yeniden kuruluyor");
            ai::taskbar_created();
        }
        WM_TIMER if wp == ai::TIMER => ai::render(),
        WM_TIMER if wp == ai::TIMER_BLINK => ai::blink_tick(),
        WM_TIMER if wp == ai::TIMER_FADE => ai::fade_tick(hwnd),
        WM_TIMER if wp == ai::TIMER_HOVER => ai::hover_tick(hwnd),
        WM_TIMER if wp == ai::TIMER_ROT => ai::rotate_tick(),
        WM_TIMER if wp == ai::TIMER_LINGER => ai::linger_tick(hwnd),
        WM_TIMER if wp == ai::TIMER_SCREEN => ai::screen_tick(),
        WM_TIMER if wp == ai::TIMER_PANEL => ai::panel_tick(hwnd),
        // Claude Code hook olayı (`lowmon-hook`, ADR-0034); 1 = işlendi
        windows_sys::Win32::UI::WindowsAndMessaging::WM_COPYDATA => {
            return ai::on_hook(lp) as LRESULT;
        }
        ai::WM_BAR => match ai::on_bar(wp, lp as usize) {
            ai::Click::Menu => menu(hwnd),
            ai::Click::Report => open_ui(hwnd, "--ai"),
            ai::Click::Live => open_ui(hwnd, "--live"),
            ai::Click::None => {}
        },
        // Taskbar açık/koyu tema değişti → metin rengi (gönderilmiş mesaj: kuyruktan)
        WM_SETTINGCHANGE if setting_is(lp, "ImmersiveColorSet") => {
            // SAFETY: kendi penceremiz.
            unsafe { PostMessageW(hwnd, WM_DEFER, DEFER_THEME, 0) };
        }
        // Explorer yeniden başladı → ikon ve taskbar göstergesi kayboldu, yeniden kur (zamanlayıcıyla)
        m if m == TASKBAR_CREATED.get() && m != 0 => {
            notify(hwnd, NIM_ADD);
            defer_pause(hwnd, DISPLAY_MS);
        }
        WM_DESTROY => {
            ai::stop(hwnd);
            volume::stop();
            // SAFETY: nid yalnızca kimlik alanlarıyla; ikon silinir.
            unsafe {
                let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = hwnd;
                nid.uID = 1;
                Shell_NotifyIconW(NIM_DELETE, &nid);
                PostQuitMessage(0);
            }
        }
        // SAFETY: işlenmeyen mesajlar varsayılan işleyiciye.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    0
}

/// Deck hub'ı, UI thread'i dışından (sensör iş parçacığı) erişim için.
pub static DECK_HUB: std::sync::OnceLock<std::sync::Arc<lowmon_deck::Hub>> =
    std::sync::OnceLock::new();

fn post_redraw() {
    // SAFETY: pencere yok olduysa PostMessage yalnızca başarısız döner.
    unsafe { PostMessageW(HWND_.load(Ordering::Relaxed) as HWND, WM_DATA, 0, 0) };
}

/// `--setup lan=on|off balloons=on|off update=on|off`: kurulum yanıtlarını yazar (ADR-0058). `lan` verilmişse
/// uygulanır (güncellemede yalnız yanıt değişince verilir); `tray.toml` varsa dokunulmaz.
fn setup(opts: &[String]) -> i32 {
    let mut p = prefs::Prefs::default();
    let mut lan = None;
    for o in opts {
        let Some((k, v @ ("on" | "off"))) = o.split_once('=') else {
            return 2;
        };
        match k {
            "lan" => lan = Some(v == "on"),
            "balloons" => p.balloons = v == "on",
            "update" => p.update_check = v == "on",
            _ => return 2,
        }
    }
    let lan_r = lan.map_or(Ok(()), |on| {
        lowmon_deck::setup_lan(&lowmon_deck::config_path(), &lowmon_deck::legacy_path(), on)
    });
    i32::from(lan_r.and(prefs::create(&p)).is_err())
}

/// `--autostart on|off`, `--hooks off`: kurulum / kaldırma için; pencere açmaz. Çıkış kodu 0 başarı, 1 yazma
/// hatası, 2 kullanım.
fn cli(args: &[String]) -> Option<i32> {
    let on = match args {
        [] => return None,
        [a, rest @ ..] if a == "--setup" => return Some(setup(rest)),
        [a, v] if a == "--hooks" && v == "off" => return Some(i32::from(!ai::remove_hooks())),
        [a, v] if a == "--autostart" && v == "on" => true,
        [a, v] if a == "--autostart" && v == "off" => false,
        _ => return Some(2),
    };
    let r = if on {
        autostart::this_exe().and_then(|c| autostart::set(autostart::VALUE, Some(&c)))
    } else {
        autostart::set(autostart::VALUE, None)
    };
    Some(i32::from(r.is_err()))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = cli(&args) {
        std::process::exit(code);
    }
    prefs::init();
    lowmon_deck::log::init(lowmon_deck::config_path().with_file_name("deck.log"));
    std::panic::set_hook(Box::new(|info| {
        // panic = "abort": mesaj başka yerde kalmaz (0xc0000409); sonraki çöküşün nedeni log'da görünsün
        lowmon_deck::log::write(&format!("PANİK: {info}"));
    }));
    // Tek kopya kilidinden önce: yeni kopya kilidi alabilsin
    if guard::relaunch() {
        return;
    }
    let mutex = wide(r"Local\LowMonitorTray");
    // SAFETY: isimli mutex süreç ömrü boyunca açık kalır (tek örnek kilidi).
    unsafe {
        CreateMutexW(ptr::null(), 0, mutex.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS && !single::take_over() {
            return; // çalışan kopya yanıt veriyor: ikonunu / göstergesini o yeniden kurar
        }
        let mut ms: MEMORYSTATUSEX = std::mem::zeroed();
        ms.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut ms) != 0 {
            TOTAL_KB.set(ms.ullTotalPhys / 1024);
        }
        TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));

        let class = wide("LowMonitorTray");
        let inst = GetModuleHandleW(ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        // Görünmez üst düzey pencere (HWND_MESSAGE değil: SetForegroundWindow + menü için)
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            inst,
            ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        HWND_.store(hwnd as usize, Ordering::Relaxed);
        let deck = lowmon_deck::start();
        // Telefon bağlandı/koptu → tooltip (UI thread'inde WM_DATA ile)
        let _ = deck.hub.on_client.set(Box::new(post_redraw));
        let _ = DECK_HUB.set(deck.hub.clone());
        DECK.set(Some(deck));
        deck_reload(false);
        watch_ip();
        shell::theme_menu();
        notify(hwnd, NIM_ADD);
        shell::promote_icon();
        ai::start(hwnd);
        volume::start();
        schedule_update(hwnd);
        let _ = thread::Builder::new()
            .name("pipe".into())
            .stack_size(64 * 1024)
            .spawn(pipe_loop);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
/// Elle duman testi (servis/`run` açıkken): `cargo test -p lowmon-tray -- --ignored --nocapture`
mod live_debug;
