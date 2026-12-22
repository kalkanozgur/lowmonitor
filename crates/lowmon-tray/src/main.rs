//! lowmon-tray (spek §8): tray ikonu (CPU/RAM çift çubuk) + tooltip, pipe'tan 2 s'de bir Sample.
//! Alarm (ADR-0028): `CH_EVENT` abonesi; AlarmRaise → balon (1 saat sessize alınabilir).
//! Telefon sunucusu (ADR-0031): `lowmon-deck` aynı süreçte; menüde "Telefon ▸", tooltip'te bağlı telefon.
//! AI kullanımı (ADR-0032): `ai` modülü; taskbar göstergesi + menüde "AI kullanımı ▸".
//! Taskbar tekerleği → ses (ADR-0039): `volume` modülü (lowvolume lib); menüde "Ses ▸".
//! Spekten farkı: windows-rs yerine windows-sys (diğer crate'lerle aynı, ADR-0018).
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod ai;
mod autostart;
mod diag;
mod prefs;
mod single;
mod sys;
mod update;
mod volume;

use lowmon_ai::text::tr;
use lowmon_ai::win::wide;
use lowmon_deck::tomlw::Val;

use lowmon_core::{
    metrics::{EventKind, Sample},
    proto::{self, CH_EVENT, CH_SAMPLE, ClientMsg, PIPE_NAME, PROTO, Role, ServerMsg},
};
use std::{
    cell::{Cell, RefCell},
    fs::File,
    io,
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
    Foundation::{
        ERROR_ALREADY_EXISTS, GENERIC_READ, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM,
    },
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject, GetDC, ReleaseDC,
    },
    Storage::FileSystem::FILE_WRITE_DATA,
    System::{
        LibraryLoader::GetModuleHandleW,
        SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::CreateMutexW,
    },
    UI::{
        Shell::{
            NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD, NIM_DELETE,
            NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW, ShellExecuteW,
        },
        WindowsAndMessaging::{
            AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
            DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
            HICON, HMENU, ICONINFO, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION,
            MB_YESNO, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, MessageBoxW,
            PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SW_HIDE,
            SW_SHOWNORMAL, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
            TrackPopupMenu, TranslateMessage, WM_APP, WM_DESTROY, WM_DISPLAYCHANGE, WM_NULL,
            WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW,
        },
    },
};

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
/// Sistem ızgarası hücreleri (`SYS_CELLS` sırası, 60..=67) ve yazı boyu (`SIZES`, 70..=73), ADR-0053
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
const ID_DIAG_ISSUE: usize = lowmon_core::tray::cmd::DIAG_ISSUE;
const ID_ALARM_DISMISS: usize = lowmon_core::tray::cmd::ALARM_DISMISS;
const RATE_MS: u32 = 2_000;
const RETRY: Duration = Duration::from_secs(10);
const MUTE_MS: u64 = 3_600_000;
// shortcut: sabit 16 px; yüksek DPI'da kabuk ölçekler (bulanık), SM_CXSMICON + DPI manifest M4'te
const N: usize = 16;

/// Tray için gereken özet; None = servise bağlı değil.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Live {
    cpu: u16, // 0.01 %
    ram_kb: u64,
    rx_bps: u64,
    tx_bps: u64,
}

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
    static ICON_PX: Cell<Option<[u32; N * N]>> = const { Cell::new(None) };
    /// Toplam RAM, açılışta bir kez (simge + sistem ızgarası).
    pub(crate) static TOTAL_KB: Cell<u64> = const { Cell::new(0) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    /// Telefon sunucusu; yalnız UI thread'inde (menü, tooltip).
    static DECK: RefCell<Option<lowmon_deck::Running>> = const { RefCell::new(None) };
    /// Son dinleme hatası (port kullanımda vb.); menüde gösterilir.
    static DECK_ERR: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn pct(part: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        (part as f32 * 100.0 / total as f32).min(100.0)
    }
}

fn rate(bps: u64) -> String {
    if bps >= 1 << 20 {
        format!("{:.1} MB/s", bps as f32 / (1 << 20) as f32)
    } else {
        format!("{} KB/s", bps >> 10)
    }
}

/// `ai`: AI kısmı ana satırın hemen arkasına (issue #101: uzun alarm listesi 127 karakter sınırında onu kesmesin).
fn tooltip(
    live: Option<Live>,
    total_kb: u64,
    alarms: &[String],
    phone: Option<&str>,
    ai: Option<&str>,
) -> String {
    let mut s: String = match live {
        None => tr(
            "LowMonitor: servise bağlı değil",
            "LowMonitor: not connected to the service",
        )
        .into(),
        Some(l) => format!(
            "CPU {:.0}% · RAM {:.0}% · ↓{}",
            l.cpu as f32 / 100.0,
            pct(l.ram_kb, total_kb),
            rate(l.rx_bps)
        ),
    };
    if let Some(a) = ai {
        s += &format!(" · AI {a}");
    }
    if let Some(p) = phone {
        s += &format!(" · 📱 {p}");
    }
    if !alarms.is_empty() && live.is_some() {
        s += &format!(" · ⚠ {}", alarms.join(", "));
    }
    s
}

/// Olayı aktif listeye uygular; balon gösterilecekse metnini döner (sessizlik çağıranda).
fn on_event(alarms: &mut Vec<String>, kind: EventKind, name: &str, value: i64) -> Option<String> {
    match kind {
        EventKind::AlarmRaise => {
            if !alarms.iter().any(|a| a == name) {
                alarms.push(name.to_owned());
            }
            Some(format!("{name}: {:.1}", value as f64 / 100.0))
        }
        EventKind::AlarmClear => {
            alarms.retain(|a| a != name);
            None
        }
        EventKind::System => None,
    }
}

/// Bağlanışta aktif liste boş değilse tek balon.
fn snapshot_text(alarms: &[String]) -> Option<String> {
    (!alarms.is_empty()).then(|| {
        format!(
            "{}: {}",
            tr("Aktif alarm", "Active alarm"),
            alarms.join(", ")
        )
    })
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

/// 16×16 ARGB (üstten aşağı): solda CPU, sağda RAM çubuğu; bağlı değilse yalnızca iz.
/// Renkler uygulama paleti (`ai::color`): tema rengi, ≥%75 amber, ≥%90 kırmızı.
fn pixels(bars: Option<(f32, f32)>, light: bool) -> [u32; N * N] {
    use lowmon_ai::usage::Level;
    let track = 0x6000_0000 | ai::color(Level::Dim, light);
    let mut px = [0u32; N * N];
    let level = |v: f32| match v {
        v if v >= 90.0 => Level::Critical,
        v if v >= 75.0 => Level::Warn,
        _ => Level::Normal,
    };
    for (x0, idx) in [(1usize, 0), (9, 1)] {
        let (v, c) = match bars {
            None => (0.0, 0),
            Some((cpu, _)) if idx == 0 => (cpu, 0xFF00_0000 | ai::color(level(cpu), light)),
            Some((_, ram)) => (ram, 0xFF00_0000 | ai::color(level(ram), light)),
        };
        // En az 1 px: %0 bile "bağlı" olarak görünsün
        let h = if bars.is_some() {
            ((v / 100.0 * N as f32).round() as usize).clamp(1, N)
        } else {
            0
        };
        for y in 0..N {
            for x in x0..x0 + 6 {
                px[y * N + x] = if y >= N - h { c } else { track };
            }
        }
    }
    px
}

fn make_icon(px: &[u32; N * N]) -> HICON {
    // SAFETY: bits DIB'in N*N*4 B'lık tamponunu gösterir; GDI nesneleri ikon oluşunca silinir.
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: N as i32,
            biHeight: -(N as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let dc = GetDC(ptr::null_mut());
        let mut bits = ptr::null_mut();
        let color = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        ReleaseDC(ptr::null_mut(), dc);
        if color.is_null() {
            return ptr::null_mut();
        }
        ptr::copy_nonoverlapping(px.as_ptr(), bits.cast::<u32>(), N * N);
        let mask_bits = [0u8; N * N / 8];
        let mask = CreateBitmap(N as i32, N as i32, 1, 1, mask_bits.as_ptr().cast());
        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&ii);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

fn notify(hwnd: HWND, msg: u32) {
    let live = *LATEST.lock().unwrap_or_else(|e| e.into_inner());
    let total = TOTAL_KB.get();
    let px = pixels(
        live.map(|l| (l.cpu as f32 / 100.0, pct(l.ram_kb, total))),
        lowmon_taskbar::light_theme(),
    );
    // Çubuklar aynıysa simge yeniden üretilmez, yalnız ipucu gider
    let same = msg == NIM_MODIFY && ICON_PX.get() == Some(px) && lock(&BALLOON).is_none();
    let icon = if same { ICON.get() } else { make_icon(&px) };
    // SAFETY: nid tam doldurulmuş; eski ikon kabuk yeni ikonu aldıktan sonra yok edilir.
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = icon;
        let phone = DECK.with_borrow(|d| d.as_ref().and_then(|d| d.hub.phone_name()));
        let ai = ai::short();
        let tip = tooltip(live, total, &lock(&ALARMS), phone.as_deref(), ai.as_deref());
        let tip: Vec<u16> = tip.encode_utf16().collect();
        let n = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..n].copy_from_slice(&tip[..n]);
        if let Some((info, text)) = lock(&BALLOON).take() {
            nid.uFlags |= NIF_INFO;
            nid.dwInfoFlags = if info { NIIF_INFO } else { NIIF_WARNING };
            for (dst, src) in [
                (
                    &mut nid.szInfoTitle[..],
                    if info {
                        tr("LowMonitor güncelleme", "LowMonitor update")
                    } else {
                        tr("LowMonitor alarmı", "LowMonitor alarm")
                    },
                ),
                (&mut nid.szInfo[..], &text),
            ] {
                let w: Vec<u16> = src.encode_utf16().collect();
                let n = w.len().min(dst.len() - 1);
                dst[..n].copy_from_slice(&w[..n]);
            }
        }
        if same {
            nid.uFlags &= !NIF_ICON;
        }
        let ok = Shell_NotifyIconW(msg, &nid) != 0;
        ICON_PX.set((ok && !icon.is_null()).then_some(px));
        let old = ICON.replace(icon);
        if !old.is_null() && old != icon {
            DestroyIcon(old);
        }
    }
}

/// `lowmon-ui.exe`'yi açar (`args` = "--ai" → AI sekmesi). Exe yoksa sessiz: menü satırı zaten pasif.
fn open_ui(hwnd: HWND, args: &str) {
    if let autostart::Ui::Ready(exe) = autostart::ui() {
        // SAFETY: dizgeler çağrı boyunca yaşar.
        // ShellExecuteW: std::process::Command exe'ye ~75 KB ekliyordu.
        unsafe {
            ShellExecuteW(
                hwnd,
                ptr::null(),
                wide(&exe).as_ptr(),
                wide(args).as_ptr(),
                ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

fn menu(hwnd: HWND) {
    // SAFETY: menü bu fonksiyonda oluşturulup yok edilir.
    unsafe {
        let m = CreatePopupMenu();
        let ui = autostart::ui();
        let grayed = if matches!(ui, autostart::Ui::Ready(_)) {
            0
        } else {
            MF_GRAYED
        };
        AppendMenuW(m, MF_STRING | grayed, ID_UI, wide(ui.label()).as_ptr());
        AppendMenuW(m, MF_SEPARATOR, 0, ptr::null());
        // Dosyadan: menü her açılışta gerçek ayarı gösterir (bozuksa varsayılan = açık)
        let tb = lowmon_taskbar::Config::load(&lowmon_taskbar::config_path()).unwrap_or_default();
        let popup = |text: &str, sub: HMENU| {
            AppendMenuW(m, MF_STRING | MF_POPUP, sub as usize, wide(text).as_ptr());
        };
        popup(tr("Göstergeler", "Indicators"), indicators_menu(&tb));
        popup(tr("Bildirimler", "Notifications"), notifications_menu());
        // Kurulumda seçilmeyen bölüm gri (ADR-0058)
        let part = |feature: &str, text: &str, sub: fn() -> HMENU| {
            if autostart::installed(feature) {
                return popup(text, sub());
            }
            let text = format!("{text} ({})", tr("kurulu değil", "not installed"));
            AppendMenuW(m, MF_STRING | MF_GRAYED, 0, wide(&text).as_ptr());
        };
        part("Phone", tr("Telefon", "Phone"), phone_menu);
        part("Claude", tr("AI kullanımı", "AI usage"), ai::menu);
        popup(
            tr("Ses (taskbar tekerleği)", "Volume (taskbar wheel)"),
            volume::menu(),
        );
        AppendMenuW(m, MF_SEPARATOR, 0, ptr::null());
        let checked = if autostart::enabled() { MF_CHECKED } else { 0 };
        AppendMenuW(
            m,
            MF_STRING | checked,
            ID_AUTO,
            wide(tr("Windows ile başlat", "Start with Windows")).as_ptr(),
        );
        popup(tr("Güncelleme", "Update"), update_menu());
        popup(tr("Tanılama", "Diagnostics"), diag_menu());
        AppendMenuW(m, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(m, MF_STRING, ID_EXIT, wide(tr("Çıkış", "Exit")).as_ptr());
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        // Menü dışına tıklayınca kapanması için (KB135788)
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(m); // alt menüyü de yok eder
        command(hwnd, cmd as usize);
    }
}

/// Menü öğesi ya da arayüzden gelen komut (ADR-0055, `WM_TRAY_CMD`): aynı kod yolu.
fn command(hwnd: HWND, cmd: usize) {
    // Dosyadan: toggle'lar gerçek ayarın tersini yazar
    let tb = lowmon_taskbar::Config::load(&lowmon_taskbar::config_path()).unwrap_or_default();
    // SAFETY: Win32 çağrıları kendi penceremiz ve geçici dizgelerle.
    unsafe {
        match cmd {
            ID_EXIT => {
                DestroyWindow(hwnd);
            }
            // Uygulama tek örnek: zaten açıksa kendi penceresini öne getirip çıkar.
            // Exe yoksa menü zaten pasif (etiket nedeni söyler); menü açıkken silinmesi ihmal.
            ID_UI => open_ui(hwnd, ""),
            ai::ID_REPORT => open_ui(hwnd, "--ai"),
            ID_MUTE => {
                let until = if muted() {
                    0
                } else {
                    GetTickCount64() + MUTE_MS
                };
                MUTE_UNTIL.store(until, Ordering::Relaxed);
            }
            ID_CFG => open_notepad(hwnd, &lowmon_deck::config_path()),
            ai::ID_NOW => ai::refresh_now(),
            ai::ID_CFG => open_notepad(hwnd, &lowmon_ai::config_path()),
            ai::ID_RELOAD => ai::start(hwnd),
            ai::ID_KEY_SAVE => ai::save_key(hwnd),
            ai::ID_KEY_DEL => ai::delete_key(),
            ai::ID_HOOK_SET => ai::hooks(hwnd, true),
            ai::ID_HOOK_DEL => ai::hooks(hwnd, false),
            ai::ID_AG_HOOK_SET => ai::ag_hooks(hwnd, true),
            ai::ID_AG_HOOK_DEL => ai::ag_hooks(hwnd, false),
            ai::ID_VIEW_SIDE => ai::set_view(hwnd, lowmon_taskbar::AiMode::Side),
            ai::ID_VIEW_ROT => ai::set_view(hwnd, lowmon_taskbar::AiMode::Rotate),
            id @ ai::ID_PROV..=ai::ID_PROV_LAST => {
                ai::toggle_provider(hwnd, lowmon_taskbar::Provider::ALL[id - ai::ID_PROV]);
            }
            ID_LOG => open_notepad(hwnd, &lowmon_deck::config_path().with_file_name("deck.log")),
            ID_RELOAD => {
                deck_reload(true);
                notify(hwnd, NIM_MODIFY);
            }
            // UAC tek kez: cmd.exe yükseltilir, tray yükseltilmemiş kalır. Sonuç dönmez (runas asenkron).
            ID_FIREWALL => {
                let port =
                    DECK.with_borrow(|d| d.as_ref().and_then(|d| d.config()).map(|c| c.port));
                let exe = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.to_str().map(String::from));
                if let (Some(port), Some(exe)) = (port, exe) {
                    let args = wide(&lowmon_deck::firewall_args(port, &exe));
                    ShellExecuteW(
                        hwnd,
                        wide("runas").as_ptr(),
                        wide("cmd.exe").as_ptr(),
                        args.as_ptr(),
                        ptr::null(),
                        SW_HIDE,
                    );
                }
            }
            ID_DIAG_REPORT => match diag::write_report() {
                Ok((path, _)) => open_notepad(hwnd, &path),
                Err(e) => {
                    lowmon_deck::log::write(&format!("tanılama raporu yazılamadı: {e}"));
                    msgbox(&e.to_string(), tr("Tanılama", "Diagnostics"), MB_ICONERROR);
                }
            },
            ID_DIAG_ISSUE => diag_issue(hwnd),
            ID_DIAG_DIR => {
                ShellExecuteW(
                    hwnd,
                    wide("open").as_ptr(),
                    wide(&diag::dir().display().to_string()).as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    SW_SHOWNORMAL,
                );
            }
            ID_BALLOONS => {
                let _ = prefs::set(|p| p.balloons = !p.balloons);
            }
            ID_ALARM_DISMISS => {
                DECK.with_borrow(|d| d.as_ref().map(|d| d.hub.dismiss_alarms()));
                // Servis bağlantısı yenilenirse tooltip'te yine görünür; kapanınca düşer
                lock(&ALARMS).clear();
                notify(hwnd, NIM_MODIFY);
            }
            ID_LAN => lan_toggle(hwnd),
            ID_UPDATE_NOW => update_now(hwnd),
            ID_UPDATE_NOTES => {
                if let update::Status::Available(r) = update::status() {
                    ShellExecuteW(
                        hwnd,
                        wide("open").as_ptr(),
                        wide(&r.page).as_ptr(),
                        ptr::null(),
                        ptr::null(),
                        SW_SHOWNORMAL,
                    );
                }
            }
            ID_UPDATE_AUTO => {
                let _ = prefs::set(|p| p.update_check = !p.update_check);
                schedule_update(hwnd);
            }
            volume::ID_ENABLED => volume::toggle(),
            volume::ID_CFG => open_notepad(hwnd, &volume::ensure_config()),
            volume::ID_RELOAD => volume::reload(),
            ID_TB_SYS => taskbar_toggle(hwnd, "sys", !tb.sys.enabled),
            ID_TB_AI => taskbar_toggle(hwnd, "ai", !tb.ai.enabled),
            id @ ID_CELL..=ID_CELL_LAST => {
                let c = lowmon_taskbar::SYS_CELLS[id - ID_CELL];
                taskbar_set(hwnd, &["sys", c.key()], Val::Bool(!tb.sys.shows(c)));
            }
            id @ ID_SIZE..=ID_SIZE_LAST => taskbar_set(
                hwnd,
                &["font_pt"],
                Val::Float(f64::from(lowmon_taskbar::SIZES[id - ID_SIZE])),
            ),
            ID_AUTO => {
                // shortcut: kayıt hatası sessiz; menü bir sonraki açılışta gerçek durumu gösterir
                let cmd = (!autostart::enabled()).then(autostart::this_exe);
                let _ = match cmd {
                    Some(Ok(c)) => autostart::set(autostart::VALUE, Some(&c)),
                    Some(Err(e)) => Err(e),
                    None => autostart::set(autostart::VALUE, None),
                };
            }
            _ => {}
        }
    }
}

/// `taskbar.toml` `[block] enabled`'ı yazar (yorumlar korunur) ve göstergeleri yeniden kurar.
fn taskbar_toggle(hwnd: HWND, block: &str, on: bool) {
    taskbar_set(hwnd, &[block, "enabled"], Val::Bool(on));
}

/// `taskbar.toml`'da tek anahtarı yazar (yorumlar korunur) ve göstergeleri yeniden kurar.
fn taskbar_set(hwnd: HWND, key: &[&str], v: Val) {
    let r = lowmon_deck::tomlw::write(&lowmon_taskbar::config_path(), &[(key, v)], |s| {
        lowmon_taskbar::Config::parse(s).map(|_| ())
    });
    match r {
        Ok(()) => ai::start(hwnd),
        Err(e) => {
            lowmon_deck::log::write(&format!("taskbar.toml yazılamadı: {e}"));
            msgbox(&e, "taskbar.toml", MB_ICONERROR);
        }
    }
}

fn check_flag(on: bool) -> u32 {
    if on { MF_CHECKED } else { 0 }
}

/// Hücre adı (menü)
fn cell_label(c: lowmon_taskbar::SysCell) -> &'static str {
    use lowmon_taskbar::SysCell::*;
    match c {
        Cpu => tr("CPU kullanımı %", "CPU usage %"),
        CpuC => tr("CPU sıcaklığı °C", "CPU temperature °C"),
        Gpu => tr("GPU kullanımı %", "GPU usage %"),
        GpuC => tr("GPU sıcaklığı °C", "GPU temperature °C"),
        Mem => tr("Bellek %", "Memory %"),
        DiskC => tr("Disk sıcaklığı °C", "Disk temperature °C"),
        Up => tr("Ağ ↑ gönderme", "Network ↑ upload"),
        Down => tr("Ağ ↓ alma", "Network ↓ download"),
    }
}

/// "Göstergeler ▸": taskbar blokları, sistem ızgarası hücreleri, yazı boyu (ADR-0053).
fn indicators_menu(tb: &lowmon_taskbar::Config) -> HMENU {
    // SAFETY: dizgeler çağrı boyunca yaşar; menü tutamacı çağırana devredilir.
    unsafe {
        let sub = CreatePopupMenu();
        let cells = CreatePopupMenu();
        let grey = if tb.sys.enabled { 0 } else { MF_GRAYED };
        for (i, &c) in lowmon_taskbar::SYS_CELLS.iter().enumerate() {
            AppendMenuW(
                cells,
                MF_STRING | grey | check_flag(tb.sys.shows(c)),
                ID_CELL + i,
                wide(cell_label(c)).as_ptr(),
            );
        }
        let size = CreatePopupMenu();
        let names = [
            tr("Küçük", "Small"),
            tr("Normal", "Normal"),
            tr("Büyük", "Large"),
            tr("Çok büyük", "Extra large"),
        ];
        for (i, (&pt, name)) in lowmon_taskbar::SIZES.iter().zip(names).enumerate() {
            AppendMenuW(
                size,
                MF_STRING | check_flag((tb.font_pt - pt).abs() < 0.05),
                ID_SIZE + i,
                wide(&format!("{name} ({pt} pt)")).as_ptr(),
            );
        }
        for (id, on, text) in [
            (
                ID_TB_SYS,
                tb.sys.enabled,
                tr("Taskbar: sistem göstergesi", "Taskbar: system meter"),
            ),
            (
                ID_TB_AI,
                tb.ai.enabled,
                tr("Taskbar: AI göstergesi", "Taskbar: AI meter"),
            ),
        ] {
            AppendMenuW(sub, MF_STRING | check_flag(on), id, wide(text).as_ptr());
        }
        AppendMenuW(sub, MF_SEPARATOR, 0, ptr::null());
        for (m, text) in [
            (
                cells,
                tr("Sistem göstergesi hücreleri", "System meter cells"),
            ),
            (size, tr("Boyut", "Size")),
        ] {
            AppendMenuW(sub, MF_STRING | MF_POPUP, m as usize, wide(text).as_ptr());
        }
        sub
    }
}

/// "Bildirimler ▸": kalıcı balon tercihi + geçici sessize alma.
fn notifications_menu() -> HMENU {
    // SAFETY: dizgeler çağrı boyunca yaşar; menü tutamacı çağırana devredilir.
    unsafe {
        let sub = CreatePopupMenu();
        AppendMenuW(
            sub,
            MF_STRING | check_flag(prefs::balloons()),
            ID_BALLOONS,
            wide(tr("Alarm balonları", "Alarm balloons")).as_ptr(),
        );
        AppendMenuW(
            sub,
            MF_STRING | check_flag(muted()),
            ID_MUTE,
            wide(tr("Alarmları sessize al (1 saat)", "Mute alarms (1 hour)")).as_ptr(),
        );
        AppendMenuW(
            sub,
            MF_STRING,
            ID_ALARM_DISMISS,
            wide(tr("Aktif alarmları kapat", "Dismiss active alarms")).as_ptr(),
        );
        sub
    }
}

/// "Güncelleme ▸": durum satırı (pasif), GitHub'dan güncelle, sürüm notları, otomatik denetim.
fn update_menu() -> HMENU {
    let st = update::status();
    let busy = matches!(
        st,
        update::Status::Checking | update::Status::Downloading | update::Status::Installing
    );
    // SAFETY: dizgeler çağrı boyunca yaşar; menü tutamacı çağırana devredilir.
    unsafe {
        let sub = CreatePopupMenu();
        AppendMenuW(
            sub,
            MF_STRING | MF_GRAYED,
            0,
            wide(&update::describe(&st, tr)).as_ptr(),
        );
        AppendMenuW(sub, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(
            sub,
            MF_STRING | if busy { MF_GRAYED } else { 0 },
            ID_UPDATE_NOW,
            wide(tr("GitHub'dan güncelle…", "Update from GitHub…")).as_ptr(),
        );
        if matches!(st, update::Status::Available(_)) {
            AppendMenuW(
                sub,
                MF_STRING,
                ID_UPDATE_NOTES,
                wide(tr("Sürüm notları", "Release notes")).as_ptr(),
            );
        }
        AppendMenuW(
            sub,
            MF_STRING | check_flag(prefs::update_check()),
            ID_UPDATE_AUTO,
            wide(tr(
                "Otomatik denetle (yalnız yeni 1.x sürümleri; açılışta, 24 saatte bir)",
                "Check automatically (new 1.x releases only; at startup, every 24 h)",
            ))
            .as_ptr(),
        );
        sub
    }
}

/// Arayüz Ayarlar'ı için durum dosyası (ADR-0055); `WM_TRAY_STATUS` ile istenir. Token yazılmaz.
fn write_status() {
    let mut v: Vec<(&'static str, String)> = Vec::new();
    let b = |x: bool| u8::from(x).to_string();
    v.push(("autostart", b(autostart::enabled())));
    v.push(("balloons", b(prefs::balloons())));
    v.push(("mute", b(muted())));
    let st = update::status();
    v.push(("update", update::describe(&st, tr)));
    v.push((
        "update_busy",
        b(matches!(
            st,
            update::Status::Checking | update::Status::Downloading | update::Status::Installing
        )),
    ));
    v.push((
        "update_avail",
        b(matches!(st, update::Status::Available(_))),
    ));
    v.push(("update_check", b(prefs::update_check())));
    let phone = DECK.with_borrow(|d| {
        let d = d.as_ref();
        match d.and_then(|d| d.config()) {
            Some(c) => {
                let who = d
                    .and_then(|d| d.hub.phone_name())
                    .map_or(tr("Bekliyor", "Waiting").into(), |n| {
                        format!("{}: {n}", tr("Bağlı", "Connected"))
                    });
                (format!("{} · {} · {who}", c.bind, c.port), true)
            }
            None => {
                let e = DECK_ERR.with_borrow(|e| e.clone()).unwrap_or_default();
                (
                    format!(
                        "{}: {}",
                        tr("Kapalı", "Off"),
                        e.lines().next().unwrap_or("")
                    ),
                    false,
                )
            }
        }
    });
    v.push(("no_phone", b(!autostart::installed("Phone"))));
    v.push(("no_ai", b(!autostart::installed("Claude"))));
    v.push(("phone", phone.0));
    v.push(("phone_listening", b(phone.1)));
    v.push((
        "lan",
        b(lowmon_deck::lan_enabled(&lowmon_deck::config_path())),
    ));
    let tb = lowmon_taskbar::Config::load(&lowmon_taskbar::config_path()).unwrap_or_default();
    let cells: Vec<String> = lowmon_taskbar::SYS_CELLS
        .iter()
        .map(|&c| b(tb.sys.shows(c)))
        .collect();
    v.push(("cells", cells.join(",")));
    ai::ui_status(&mut v);
    volume::ui_status(&mut v);
    let path = lowmon_core::tray::status_path();
    let _ = path.parent().map(std::fs::create_dir_all);
    if let Err(e) =
        lowmon_core::fs::write_atomic(&path, lowmon_core::tray::format_status(&v).as_bytes())
    {
        lowmon_deck::log::write(&format!("durum dosyası yazılamadı: {e}"));
    }
}

/// "Tanılama ▸": rapor + log klasörü.
fn diag_menu() -> HMENU {
    // SAFETY: dizgeler çağrı boyunca yaşar; menü tutamacı çağırana devredilir.
    unsafe {
        let sub = CreatePopupMenu();
        for (id, text) in [
            (
                ID_DIAG_REPORT,
                tr("Tanılama raporu oluştur…", "Create diagnostics report…"),
            ),
            (
                ID_DIAG_ISSUE,
                tr(
                    "Raporu GitHub'a gönder (issue taslağı)…",
                    "Send report to GitHub (issue draft)…",
                ),
            ),
            (ID_DIAG_DIR, tr("Log klasörünü aç", "Open log folder")),
        ] {
            AppendMenuW(sub, MF_STRING, id, wide(text).as_ptr());
        }
        sub
    }
}

/// Rapor → Notepad'de göster + panoya kopyala → onayla → tarayıcıda hazır başlıklı issue sayfası.
/// Rapor URL'ye girmez; gönderme kullanıcının kendi GitHub hesabıyla, kendi yapıştırmasıyla olur.
fn diag_issue(hwnd: HWND) {
    let title = tr("Tanılama raporu", "Diagnostics report");
    let (path, text) = match diag::write_report() {
        Ok(r) => r,
        Err(e) => {
            lowmon_deck::log::write(&format!("tanılama raporu yazılamadı: {e}"));
            msgbox(&e.to_string(), title, MB_ICONERROR);
            return;
        }
    };
    open_notepad(hwnd, &path);
    let copied = diag::copy_to_clipboard(&text);
    let ask = format!(
        "{}\n\n{}\n\n{}",
        if copied {
            tr(
                "Rapor panoya kopyalandı ve Not Defteri'nde açıldı.",
                "The report was copied to the clipboard and opened in Notepad.",
            )
        } else {
            tr(
                "Rapor Not Defteri'nde açıldı (panoya kopyalanamadı: oradan kopyalayın).",
                "The report opened in Notepad (clipboard copy failed: copy it from there).",
            )
        },
        tr(
            "Önce içinde kişisel bilgi olmadığını kontrol edin (token satırları çıkarıldı, kullanıcı adı maskelendi). Devam ederseniz tarayıcıda GitHub'da yeni bir issue sayfası açılır; depo herkese açıktır, gönderdiğiniz issue'yu herkes görebilir. Yapıştırıp Gönder'e siz basarsınız. Açılsın mı?",
            "First check that it contains nothing personal (token lines removed, user name masked). If you continue, a new GitHub issue page opens in your browser; the repository is public, so anyone can see an issue you submit. You paste and press Submit yourself. Open it?",
        ),
        path.display(),
    );
    if msgbox(&ask, title, MB_YESNO | MB_ICONQUESTION) == IDYES {
        // SAFETY: NUL sonlu dizgeler çağrı boyunca yaşar.
        unsafe {
            ShellExecuteW(
                hwnd,
                wide("open").as_ptr(),
                wide(&diag::issue_url()).as_ptr(),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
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

/// "Telefon ▸ Yerel ağda dinle": `deck.toml` `bind`'i loopback ↔ LAN IP, dinleyici yeniden açılır.
fn lan_toggle(hwnd: HWND) {
    let path = lowmon_deck::config_path();
    let on = !lowmon_deck::lan_enabled(&path);
    match lowmon_deck::set_lan(&path, &lowmon_deck::legacy_path(), on) {
        Ok(()) => {
            deck_reload(true);
            notify(hwnd, NIM_MODIFY);
        }
        Err(e) => {
            lowmon_deck::log::write(&format!("deck.toml yazılamadı: {e}"));
            msgbox(&e.to_string(), "deck.toml", MB_ICONERROR);
        }
    }
}

/// Yeni sürüm varsa onay (UAC uyarısıyla) → indir + doğrula; yoksa denetler.
fn update_now(hwnd: HWND) {
    match update::status() {
        update::Status::Available(r) => confirm_update(hwnd, r),
        _ => update::start_check(hwnd, WM_UPDATE, true),
    }
}

fn confirm_update(hwnd: HWND, r: update::Release) {
    let text = format!(
        "{} {} ({} MB)\n\n{}",
        tr("LowMonitor", "LowMonitor"),
        r.tag,
        r.size.div_ceil(1 << 20),
        tr(
            "GitHub'dan indirilecek, SHA-256 özeti doğrulanıp kurulum başlatılacak. Kurulum yönetici onayı (UAC) isteyecek; LowMonitor kapanıp yeniden açılır. Devam edilsin mi?",
            "It will be downloaded from GitHub, its SHA-256 verified, and setup started. Setup asks for administrator approval (UAC); LowMonitor closes and reopens. Continue?",
        )
    );
    if msgbox(
        &text,
        tr("LowMonitor güncelleme", "LowMonitor update"),
        MB_YESNO | MB_ICONQUESTION,
    ) == IDYES
    {
        update::start_download(hwnd, WM_UPDATE_DL, r);
    }
}

/// `update::start_check` bitti.
fn on_update(hwnd: HWND, manual: bool) {
    let title = tr("LowMonitor güncelleme", "LowMonitor update");
    match update::status() {
        update::Status::Available(r) if manual => confirm_update(hwnd, r),
        update::Status::Available(r) => {
            // Güncelleme bilgisi alarm değil: tercihten bağımsız, 1 saatlik sessize almadan da etkilenmez
            let text = format!(
                "{} {} {}",
                r.tag,
                tr(
                    "mevcut. Sağ tık → Güncelleme.",
                    "available. Right-click → Update."
                ),
                ""
            );
            *lock(&BALLOON) = Some((true, text.trim().to_string()));
            notify(hwnd, NIM_MODIFY);
        }
        update::Status::UpToDate if manual => {
            msgbox(
                &format!("{} {}", tr("Güncel sürüm:", "Up to date:"), update::VERSION),
                title,
                MB_ICONINFORMATION,
            );
        }
        update::Status::Failed(e) if manual => {
            msgbox(&e, title, MB_ICONERROR);
        }
        _ => {}
    }
}

/// Otomatik denetim zamanlayıcısını tercihe göre kurar / kaldırır.
fn schedule_update(hwnd: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};
    // SAFETY: kendi penceremiz ve zamanlayıcımız.
    unsafe {
        if prefs::update_check() {
            SetTimer(hwnd, TIMER_UPDATE, UPDATE_FIRST_MS, None);
        } else {
            KillTimer(hwnd, TIMER_UPDATE);
        }
    }
}

/// "Telefon ▸": durum satırları (pasif) + ayar/log/yeniden yükle/firewall.
/// Dönen menü üst menüye eklenir, onunla birlikte yok edilir.
fn phone_menu() -> HMENU {
    let (lines, listening) = DECK.with_borrow(|d| {
        let d = d.as_ref();
        match d.and_then(|d| d.config()) {
            Some(c) => {
                let who = d.and_then(|d| d.hub.phone_name());
                let who = who.map_or(tr("Bekliyor", "Waiting").into(), |n| {
                    format!("{}: {n}", tr("Bağlı", "Connected"))
                });
                (
                    vec![format!("⚙  {}  ·  {}  ·  {}", c.bind, c.port, c.token), who],
                    true,
                )
            }
            None => {
                let e = DECK_ERR.with_borrow(|e| e.clone()).unwrap_or_default();
                (
                    vec![format!(
                        "{}: {}",
                        tr("Kapalı", "Off"),
                        e.lines().next().unwrap_or("")
                    )],
                    false,
                )
            }
        }
    });
    // SAFETY: dizgeler çağrı boyunca yaşar; menü tutamacı çağırana devredilir.
    unsafe {
        let sub = CreatePopupMenu();
        for l in &lines {
            AppendMenuW(sub, MF_STRING | MF_GRAYED, 0, wide(l).as_ptr());
        }
        AppendMenuW(sub, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(
            sub,
            MF_STRING | check_flag(lowmon_deck::lan_enabled(&lowmon_deck::config_path())),
            ID_LAN,
            wide(tr(
                "Yerel ağda dinle (telefon)",
                "Listen on local network (phone)",
            ))
            .as_ptr(),
        );
        for (id, text) in [
            (ID_CFG, tr("Ayar dosyasını aç", "Open config file")),
            (ID_RELOAD, tr("Ayarı yeniden yükle", "Reload config")),
            (ID_LOG, tr("Log'u aç", "Open log")),
        ] {
            AppendMenuW(sub, MF_STRING, id, wide(text).as_ptr());
        }
        let fw = if listening { 0 } else { MF_GRAYED };
        AppendMenuW(
            sub,
            MF_STRING | fw,
            ID_FIREWALL,
            wide(tr(
                "Firewall kuralı ekle (yönetici)…",
                "Add firewall rule (admin)…",
            ))
            .as_ptr(),
        );
        sub
    }
}

fn open_notepad(hwnd: HWND, path: &std::path::Path) {
    // SAFETY: NUL sonlu dizgeler çağrı boyunca yaşar.
    unsafe {
        ShellExecuteW(
            hwnd,
            wide("open").as_ptr(),
            wide("notepad.exe").as_ptr(),
            wide(&path.display().to_string()).as_ptr(),
            ptr::null(),
            SW_SHOWNORMAL,
        );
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
        WM_TRAY if lp as u32 == WM_RBUTTONUP => menu(hwnd),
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
        WM_DEFER if wp == DEFER_THEME => {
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
        // Claude Code hook olayı (`lowmon-hook`, ADR-0034); 1 = işlendi
        windows_sys::Win32::UI::WindowsAndMessaging::WM_COPYDATA => {
            return ai::on_hook(lp) as LRESULT;
        }
        ai::WM_BAR => match ai::on_bar(wp, lp as usize) {
            ai::Click::Menu => menu(hwnd),
            ai::Click::Report => open_ui(hwnd, "--ai"),
            ai::Click::Live => open_ui(hwnd, ""),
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

fn connect() -> io::Result<File> {
    // GENERIC_WRITE değil: pipe DACL'ı IU'ya FILE_CREATE_PIPE_INSTANCE vermiyor (ADR-0018)
    std::fs::OpenOptions::new()
        .access_mode(GENERIC_READ | FILE_WRITE_DATA)
        .share_mode(0)
        .open(PIPE_NAME)
}

fn post(live: Option<Live>) {
    *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = live;
    post_redraw();
}

/// Deck hub'ı, UI thread'i dışından (sensör iş parçacığı) erişim için.
pub static DECK_HUB: std::sync::OnceLock<std::sync::Arc<lowmon_deck::Hub>> =
    std::sync::OnceLock::new();

fn post_redraw() {
    // SAFETY: pencere yok olduysa PostMessage yalnızca başarısız döner.
    unsafe { PostMessageW(HWND_.load(Ordering::Relaxed) as HWND, WM_DATA, 0, 0) };
}

fn summarize(s: &Sample) -> Live {
    Live {
        cpu: s.cpu_total,
        ram_kb: s.ram_used_kb,
        rx_bps: s.net.iter().map(|n| n.rx_bps).sum(),
        tx_bps: s.net.iter().map(|n| n.tx_bps).sum(),
    }
}

fn session(f: &mut File) -> io::Result<()> {
    proto::write(
        f,
        &ClientMsg::Hello {
            proto: PROTO,
            role: Role::Tray,
        },
    )?;
    proto::write(
        f,
        &ClientMsg::Subscribe {
            channels: CH_SAMPLE | CH_EVENT,
            rate_ms: RATE_MS,
        },
    )?;
    loop {
        match proto::read::<ServerMsg>(f)? {
            ServerMsg::Sample(s) => post(Some(summarize(&s))),
            ServerMsg::Alarms(a) => {
                // Bağlanmadan önce Raise olmuş alarmlar (tray geç açıldı / servis yeniden başladı)
                if let Some(text) = snapshot_text(&a).filter(|_| balloons_on()) {
                    *lock(&BALLOON) = Some((false, text));
                }
                *lock(&ALARMS) = a;
                let live = *lock(&LATEST);
                post(live);
            }
            ServerMsg::Event {
                kind, name, value, ..
            } => {
                let text = on_event(&mut lock(&ALARMS), kind, &name, value);
                if let Some(text) = text.filter(|_| balloons_on()) {
                    *lock(&BALLOON) = Some((false, text));
                }
                let live = *lock(&LATEST);
                post(live); // tooltip / balon hemen
            }
            ServerMsg::Error { code } => return Err(io::Error::other(format!("{code:?}"))),
            _ => {}
        }
    }
}

/// Servis yoksa / koparsa ikon gri, 10 s'de bir yeniden dener (spek §8).
fn pipe_loop() {
    loop {
        if let Ok(mut f) = connect() {
            let _ = session(&mut f);
        }
        lock(&ALARMS).clear();
        post(None);
        thread::sleep(RETRY);
    }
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

/// `--autostart on|off`: kurulum betiği için; pencere açmaz. Çıkış kodu 0 başarı, 1 kayıt hatası, 2 kullanım.
fn cli(args: &[String]) -> Option<i32> {
    let on = match args {
        [] => return None,
        [a, rest @ ..] if a == "--setup" => return Some(setup(rest)),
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
        notify(hwnd, NIM_ADD);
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
mod tests {
    use super::*;

    #[test]
    fn tooltip_format() {
        let l = Live {
            cpu: 1234,
            ram_kb: 8 << 20,
            rx_bps: 3 << 19,
            tx_bps: 0,
        };
        assert_eq!(
            tooltip(Some(l), 16 << 20, &[], None, None),
            "CPU 12% · RAM 50% · ↓1.5 MB/s"
        );
        assert_eq!(
            tooltip(
                Some(l),
                16 << 20,
                &["cpu_high".into(), "wan_rx".into()],
                Some("toco"),
                None
            ),
            "CPU 12% · RAM 50% · ↓1.5 MB/s · 📱 toco · ⚠ cpu_high, wan_rx"
        );
        // issue #101: uzun alarm listesinde AI hatası 127 UTF-16 sınırının içinde kalır
        let err = format!("⚠ {}", "OAuth: token süresi dolmuş");
        let many: Vec<String> = (0..12).map(|i| format!("alarm_{i}")).collect();
        let tip = tooltip(Some(l), 16 << 20, &many, Some("Pixel 9 Pro XL"), Some(&err));
        let head: String = char::decode_utf16(tip.encode_utf16().take(127))
            .map(|c| c.unwrap_or('?'))
            .collect();
        assert!(head.contains("AI ⚠ OAuth: token süresi dolmuş"), "{head}");
        assert_eq!(
            tooltip(Some(Live { rx_bps: 2048, ..l }), 0, &[], None, None),
            "CPU 12% · RAM 0% · ↓2 KB/s"
        );
        assert_eq!(
            tooltip(None, 1, &["x".into()], Some("toco"), None),
            "LowMonitor: servise bağlı değil · 📱 toco"
        );
    }

    #[test]
    fn events_update_active_list() {
        let mut a = vec!["old".to_string()];
        let b = on_event(&mut a, EventKind::AlarmRaise, "cpu_high", 9350);
        assert_eq!(b.as_deref(), Some("cpu_high: 93.5"));
        on_event(&mut a, EventKind::AlarmRaise, "cpu_high", 9400); // yinelenen Raise
        assert_eq!(a, ["old", "cpu_high"]);
        assert_eq!(on_event(&mut a, EventKind::AlarmClear, "old", 0), None);
        assert_eq!(on_event(&mut a, EventKind::System, "write_error", 0), None);
        assert_eq!(a, ["cpu_high"]);
        assert_eq!(snapshot_text(&[]), None);
        assert_eq!(snapshot_text(&a).as_deref(), Some("Aktif alarm: cpu_high"));
    }

    #[test]
    fn indicator_menu_writes() {
        // ADR-0053: kök `font_pt` ve `[sys]` hücre anahtarı, mevcut dosyada doğru yere yazılır
        let text = "font_pt = 9.0\n\n[sys]\nmonitor = \"left\"\n";
        let check = |s: &str| lowmon_taskbar::Config::parse(s).map(|_| ());
        let out = lowmon_deck::tomlw::apply(
            text,
            &[
                (&["font_pt"], Val::Float(10.5)),
                (&["sys", "show_gpu"], Val::Bool(false)),
            ],
            check,
        )
        .unwrap();
        let c = lowmon_taskbar::Config::parse(&out).unwrap();
        assert_eq!(c.font_pt, 10.5);
        assert!(!c.sys.show_gpu && c.sys.show_cpu);
        let fresh = lowmon_deck::tomlw::apply("", &[(&["font_pt"], Val::Float(12.0))], check);
        assert_eq!(
            lowmon_taskbar::Config::parse(&fresh.unwrap())
                .unwrap()
                .font_pt,
            12.0
        );
        assert_eq!(ID_CELL_LAST, 67);
        assert_eq!(ID_SIZE_LAST, 73);
    }

    /// Aynı pencerede iki zamanlayıcı aynı kimliği alırsa ilk `match` kolu ikisini de yutar.
    #[test]
    fn timer_ids_are_distinct() {
        let mut ids = [
            ai::TIMER,
            ai::TIMER_BLINK,
            ai::TIMER_FADE,
            ai::TIMER_ROT,
            ai::TIMER_HOVER,
            TIMER_UPDATE,
            TIMER_DISPLAY,
        ];
        ids.sort_unstable();
        assert!(ids.windows(2).all(|w| w[0] != w[1]), "{ids:x?}");
    }

    #[test]
    fn bars() {
        let p = pixels(Some((50.0, 95.0)), false);
        let col = |x: usize| (0..N).filter(|y| p[y * N + x] >> 24 == 0xFF).count();
        assert_eq!((col(1), col(9), col(0)), (8, 15, 0));
        assert_eq!(p[(N - 1) * N + 9], 0xFFE5_484D, "≥%90 kırmızı");
        assert_eq!(p[(N - 1) * N + 1], 0xFFFF_FFFF, "koyu temada beyaz");
        let q = pixels(Some((80.0, 10.0)), true);
        assert_eq!(q[(N - 1) * N + 1], 0xFFF0_A030, "≥%75 amber");
        assert_eq!(q[(N - 1) * N + 9], 0xFF1A_1A1A, "açık temada koyu");
        assert!(
            pixels(None, false).iter().all(|&c| c >> 24 != 0xFF),
            "gri: dolu çubuk yok"
        );
        assert_eq!(col(16 - 1), 0);
    }
}

#[cfg(test)]
/// Elle duman testi (servis/`run` açıkken): `cargo test -p lowmon-tray -- --ignored --nocapture`
mod live_debug {
    use super::*;
    #[test]
    #[ignore]
    fn live() {
        let mut f = connect().unwrap();
        eprintln!("bağlandı");
        proto::write(
            &mut f,
            &ClientMsg::Hello {
                proto: PROTO,
                role: Role::Tray,
            },
        )
        .unwrap();
        eprintln!("hello yazıldı");
        proto::write(
            &mut f,
            &ClientMsg::Subscribe {
                channels: CH_SAMPLE | CH_EVENT,
                rate_ms: RATE_MS,
            },
        )
        .unwrap();
        eprintln!("subscribe yazıldı");
        for _ in 0..4 {
            eprintln!(
                "{:?}",
                proto::read::<ServerMsg>(&mut f)
                    .map(|m| format!("{m:?}").chars().take(80).collect::<String>())
            );
        }
    }
}
