//! Gösterge / liste tıklaması: ilgili oturumu bulur ve öne getirir (ADR-0048, ADR-0053, ADR-0060).
use super::*;
use lowmon_taskbar::{EV_HOVER, EV_LEFT, EV_LIST, EV_MOVED, EV_PANEL, EV_RIGHT};

/// Gösterge tıklamasında çağıranın yapacağı iş.
#[derive(Debug, PartialEq, Eq)]
pub enum Click {
    None,
    /// sağ tık → tray menüsü
    Menu,
    /// AI bloğuna sol tık → `lowmon-ui` AI sekmesi (rapor)
    Report,
    /// sistem ızgarasına sol tık → `lowmon-ui` Canlı sekmesi
    Live,
}

/// Taskbar olayı; `block` = tıklanan blok (`EV_MOVED`'da anlamsız, `EV_PANEL`'de oturum numarası).
pub fn on_bar(ev: usize, block: usize) -> Click {
    let click = handle(ev, block);
    if matches!(ev, EV_LEFT | EV_RIGHT | EV_PANEL) {
        list_close(block);
    }
    click
}

/// Oturumun penceresini öne getirir / masaüstünde açar; biten ya da hatalı kaydı listeden düşürür.
/// Tık bu sürece girdi olarak geldiğinden `SetForegroundWindow` ön plan kilidine takılmaz.
fn open_session(key: usize) {
    let a = ACTIVITY.with_borrow(|a| a.only(key));
    if let Some(w) = a.shown_window() {
        focus_window(w);
    }
    if let Some(host) = a.shown_host() {
        open_host_session(host);
    }
    activity_changed(|a| {
        a.dismiss(key, now());
    });
}

fn front_session() -> Option<usize> {
    let key = BAR.with_borrow(|b| b.as_ref()?.list_front())?;
    let a = ACTIVITY.with_borrow(|a| a.only(key));
    (a.shown_window().is_some() || a.shown_host().is_some()).then_some(key)
}

fn handle(ev: usize, block: usize) -> Click {
    match ev {
        EV_HOVER => {
            list_hover(block);
            Click::None
        }
        EV_LIST => {
            list_watch();
            Click::None
        }
        EV_PANEL => {
            open_session(block);
            Click::None
        }
        EV_MOVED => {
            BAR.with_borrow_mut(|b| b.as_mut().map(Bar::layout));
            Click::None
        }
        EV_LEFT if block == crate::sys::BLOCK => Click::Live,
        // Liste ekrandayken bloğa tık en önemli (en alttaki) oturumu açar; açılacak yeri yoksa rapor
        EV_LEFT if let Some(key) = front_session() => {
            open_session(key);
            Click::None
        }
        EV_LEFT => Click::Report,
        EV_RIGHT => Click::Menu,
        _ => Click::None,
    }
}

/// Claude masaüstü oturumuysa o oturumu açar: `claude://code/continue?session=local_…` (ADR-0051 eki).
/// Kimlik `activity::parse_hook`'ta biçimce denetlendi (URL'ye ek parametre giremez).
// shortcut: belgelenmemiş masaüstü derin bağlantısı; uygulama yolu değiştirirse yalnız pencere öne gelir.
pub(super) fn open_host_session(host: &str) {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let url = format!("claude://code/continue?session={host}");
    // `claude://` hep varsayılan masaüstü profiline gider; ek profilin (`%APPDATA%\Claude-<ad>`) oturumu
    // orada yok, yeni oturum açılıyordu. Bağlantı o profilin çalışan örneğine argümanla verilir (kullanıcı
    // elle doğruladı, 2026-12-13). shortcut: yalnız MSIX kurulumunun `claude-desktop.exe` takma adı;
    // başka klasördeki profil yalnız uygulaması açıkken bulunur.
    let appdata = env_path("APPDATA");
    // Yalnız klasör adı: çalışan Claude örneği `%APPDATA%\<ad>` ile başlatıldı;
    // MSIX bu yolu LocalCache'e yönlendirir.
    let in_appdata = || {
        let a = appdata.as_deref()?;
        let dir = other_profile(a, host)
            .or_else(|| msix_roots().find_map(|d| other_profile(&d, host)))?;
        Some(a.join(dir.file_name()?))
    };
    let (file, params) = match running_profile(host).or_else(in_appdata) {
        Some(dir) => {
            let Some(exe) = env_path("LOCALAPPDATA")
                .map(|d| d.join(r"Microsoft\WindowsApps\claude-desktop.exe"))
                .filter(|p| p.is_file())
            else {
                return; // yalnız pencere öne gelir
            };
            let params = format!("--user-data-dir=\"{}\" {url}", dir.display());
            (exe.to_string_lossy().into_owned(), Some(params))
        }
        // `explorer.exe` aracılığıyla: Windows, paketli uygulamanın bağlantısını doğrudan açan süreçte her
        // çağrıda 13 tutamaç bırakıyor (tray günlerce açık). Aracı süreç 60 s sonra kendiliğinden kapanır.
        None => ("explorer.exe".into(), Some(format!("\"{url}\""))),
    };
    let params = params.map(|p| crate::wide(&p));
    // SAFETY: NUL sonlu dizgeler; dönüş değeri yalnız günlük için.
    let r = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            crate::wide("open").as_ptr(),
            crate::wide(&file).as_ptr(),
            params.as_ref().map_or(ptr::null(), |p| p.as_ptr()),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (r as isize) <= 32 {
        log(&format!("claude:// açılamadı ({})", r as isize));
    }
}

fn env_path(k: &str) -> Option<std::path::PathBuf> {
    std::env::var_os(k).map(Into::into)
}

/// Klasörün içindekiler; okunamazsa boş.
fn dirs(p: std::path::PathBuf) -> impl Iterator<Item = std::path::PathBuf> {
    std::fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}

fn named(p: &std::path::Path, f: impl Fn(&str) -> bool) -> bool {
    p.file_name().is_some_and(|n| f(&n.to_string_lossy()))
}

/// MSIX kurulumu: paket klasörü `Claude_<id>` sabitlenmez, `Claude_` önekiyle taranır;
/// oturumlar `%LOCALAPPDATA%\Packages\Claude_*\LocalCache\Roaming\Claude-<ad>` altında.
fn msix_roots() -> impl Iterator<Item = std::path::PathBuf> {
    env_path("LOCALAPPDATA")
        .into_iter()
        .flat_map(|d| dirs(d.join("Packages")))
        .filter(|p| named(p, |n| n.starts_with("Claude_")))
        .map(|p| p.join(r"LocalCache\Roaming"))
}

/// Profildeki oturum kaydı: `claude-code-sessions\*\*\<host>.json`.
fn session_record(profile: std::path::PathBuf, host: &str) -> Option<std::path::PathBuf> {
    let file = format!("{host}.json");
    dirs(profile.join("claude-code-sessions"))
        .flat_map(dirs)
        .map(|p| p.join(&file))
        .find(|p| p.is_file())
}

/// Çalışan ek profillerin klasörleri, nerede olurlarsa olsunlar.
fn running_profiles() -> impl Iterator<Item = std::path::PathBuf> {
    lowmon_ai::win::desktop_profiles()
        .into_iter()
        .map(Into::into)
}

fn running_profile(host: &str) -> Option<std::path::PathBuf> {
    running_profiles().find(|p| session_record(p.clone(), host).is_some())
}

/// Oturumun ek Claude masaüstü profili (`<appdata>\Claude-*`).
pub(super) fn other_profile(appdata: &std::path::Path, host: &str) -> Option<std::path::PathBuf> {
    dirs(appdata.to_path_buf())
        .filter(|p| named(p, |n| n.starts_with("Claude-")))
        .find(|p| session_record(p.clone(), host).is_some())
}

/// Masaüstü oturumunun satır başlığı (ADR-0071); kayıt varsayılan ya da ek profilde aranır.
// shortcut: belgelenmemiş kayıt biçimi; değişirse satır klasör adına döner.
pub(super) fn session_title(host: &str) -> Option<String> {
    let data = env_path("LOCALAPPDATA").map(|d| d.join("Claude-Data"));
    let file = env_path("APPDATA")
        .into_iter()
        .chain(msix_roots())
        .flat_map(dirs)
        .filter(|p| named(p, |n| n == "Claude" || n.starts_with("Claude-")))
        .chain(data.into_iter().flat_map(dirs))
        .chain(running_profiles())
        .find_map(|p| session_record(p, host))?;
    lowmon_ai::activity::record_title(&std::fs::read(file).ok()?)
}

fn focus_window(w: usize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, IsWindow, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };
    let w = w as HWND;
    // SAFETY: tutamaç dışarıdan geldi; IsWindow ile doğrulanır, yalnız pencere durumu çağrıları.
    unsafe {
        if IsWindow(w) == 0 || IsWindowVisible(w) == 0 {
            log("liste tıklaması: oturum penceresi yok");
            return;
        }
        if IsIconic(w) != 0 {
            ShowWindow(w, SW_RESTORE);
        }
        SetForegroundWindow(w);
    }
}
