//! Tray menüsü ve komutları.
use super::*;
use windows_sys::Win32::{
    Foundation::POINT,
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, DestroyMenu, DestroyWindow, GetCursorPos, MF_CHECKED,
            MF_GRAYED, MF_SEPARATOR, MF_STRING, SW_HIDE, SW_SHOWNORMAL, SetMenuDefaultItem,
            TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
        },
    },
};

/// `lowmon-ui.exe`'yi açar (`args` = "--ai" → AI sekmesi). Exe yoksa sessiz: menü satırı zaten pasif.
pub(super) fn open_ui(hwnd: HWND, args: &str) {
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

/// Simgeye sol tık (ADR-0087). Açılacak arayüz yoksa menü: kullanıcı nedenini orada görür.
pub(super) fn left_click(hwnd: HWND) {
    use prefs::LeftClick::*;
    let ready = matches!(autostart::ui(), autostart::Ui::Ready(_));
    match prefs::left_click() {
        None => {}
        Menu => menu(hwnd),
        _ if !ready => menu(hwnd),
        Open => open_ui(hwnd, ""),
        Processes => open_ui(hwnd, "--processes"),
        Ai if autostart::installed("Claude") => open_ui(hwnd, "--ai"),
        Ai => open_ui(hwnd, ""),
    }
}

// Yalnız menüde kullanılan kimlikler: arayüzden gelemez (`remote_allowed` 100 ve üstünü reddeder).
const ID_PROCS: usize = 101;
const ID_SETTINGS: usize = 102;
const ID_DIR: usize = 103;
const ID_RELOAD_ALL: usize = 104;

/// Menünün içeriğini belirleyen durum (ADR-0088).
#[derive(Default)]
pub(super) struct MenuState {
    /// `lowmon-ui.exe` var
    pub ui: bool,
    /// AI bölümü kurulu (ADR-0058)
    pub ai: bool,
    pub sys_on: bool,
    pub ai_on: bool,
    pub muted: bool,
    pub alarms: bool,
    /// Windows ile başlat açık (yalnız arayüzsüz menüde satır)
    pub autostart: bool,
    /// Yeni sürümün etiketi (`v1.8.0`)
    pub update: Option<String>,
    /// İndirme / kurulum sürüyorsa durum metni
    pub busy: Option<String>,
    pub ai_error: Option<String>,
}

/// Menü satırları `(kimlik, bayraklar, metin)`. Alt menü yok; ayarlar arayüzün Ayarlar sayfasında.
pub(super) fn rows(s: &MenuState) -> Vec<(usize, u32, String)> {
    let mut v: Vec<(usize, u32, String)> = Vec::new();
    fn sep(v: &mut Vec<(usize, u32, String)>) {
        v.push((0, MF_SEPARATOR, String::new()));
    }
    let row = |v: &mut Vec<(usize, u32, String)>, id, flags, text: &str| {
        v.push((id, MF_STRING | flags, text.to_string()));
    };
    if s.ui {
        row(&mut v, ID_UI, 0, tr("Arayüzü aç", "Open window"));
        row(&mut v, ID_PROCS, 0, tr("Süreçler", "Processes"));
        if s.ai {
            row(&mut v, ai::ID_REPORT, 0, tr("AI panosu", "AI dashboard"));
        }
    } else {
        // Arayüz yoksa ayarların tek yolu dosyalar
        row(&mut v, 0, MF_GRAYED, autostart::Ui::Missing.label());
        row(
            &mut v,
            ID_DIR,
            0,
            tr("Ayar klasörünü aç", "Open settings folder"),
        );
        row(
            &mut v,
            ID_RELOAD_ALL,
            0,
            tr("Ayarları yeniden yükle", "Reload settings"),
        );
        row(
            &mut v,
            ID_AUTO,
            check_flag(s.autostart),
            tr("Windows ile başlat", "Start with Windows"),
        );
        if s.ai {
            for (id, tr_text, en_text) in [
                (
                    ai::ID_HOOK_SET,
                    "Claude hook'larını kur",
                    "Install Claude hooks",
                ),
                (
                    ai::ID_HOOK_DEL,
                    "Claude hook'larını kaldır",
                    "Remove Claude hooks",
                ),
                (ai::ID_KEY_SAVE, "sessionKey kaydet…", "Save sessionKey…"),
                (ai::ID_KEY_DEL, "sessionKey sil", "Delete sessionKey"),
            ] {
                row(&mut v, id, 0, tr(tr_text, en_text));
            }
        }
        row(
            &mut v,
            ID_UPDATE_NOW,
            0,
            tr("GitHub'dan güncelle…", "Update from GitHub…"),
        );
        row(
            &mut v,
            ID_DIAG_REPORT,
            0,
            tr("Tanılama raporu…", "Diagnostics report…"),
        );
    }
    sep(&mut v);
    row(
        &mut v,
        ID_TB_SYS,
        check_flag(s.sys_on),
        tr("Taskbar: sistem göstergesi", "Taskbar: system meter"),
    );
    if s.ai {
        row(
            &mut v,
            ID_TB_AI,
            check_flag(s.ai_on),
            tr("Taskbar: AI göstergesi", "Taskbar: AI meter"),
        );
    }
    row(
        &mut v,
        ID_MUTE,
        check_flag(s.muted),
        tr("Alarmları 1 saat sustur", "Mute alarms for 1 hour"),
    );
    if s.alarms {
        row(
            &mut v,
            ID_ALARM_DISMISS,
            0,
            tr("Aktif alarmları kapat", "Dismiss active alarms"),
        );
    }
    if let Some(e) = s.ai_error.as_deref().filter(|_| s.ai) {
        sep(&mut v);
        row(&mut v, 0, MF_GRAYED, e);
        row(
            &mut v,
            ai::ID_NOW,
            0,
            tr("AI: şimdi yenile", "AI: refresh now"),
        );
    }
    sep(&mut v);
    if let Some(text) = &s.busy {
        row(&mut v, 0, MF_GRAYED, text);
    } else if let Some(tag) = s.update.as_ref().filter(|_| s.ui) {
        let text = format!("{} {tag}…", tr("Güncelle:", "Update to"));
        row(&mut v, ID_UPDATE_NOW, 0, &text);
    }
    if s.ui {
        row(&mut v, ID_SETTINGS, 0, tr("Ayarlar…", "Settings…"));
    }
    row(&mut v, ID_EXIT, 0, tr("Çıkış", "Exit"));
    v
}

fn menu_state() -> MenuState {
    // Dosyadan: menü her açılışta gerçek ayarı gösterir (bozuksa varsayılan = açık)
    let tb = lowmon_taskbar::Config::load(&lowmon_taskbar::config_path()).unwrap_or_default();
    let st = update::status();
    MenuState {
        ui: matches!(autostart::ui(), autostart::Ui::Ready(_)),
        ai: autostart::installed("Claude"),
        sys_on: tb.sys.enabled,
        ai_on: tb.ai.enabled,
        muted: muted(),
        autostart: autostart::enabled(),
        alarms: !lock(&ALARMS).is_empty(),
        busy: matches!(st, update::Status::Downloading | update::Status::Installing)
            .then(|| update::describe(&st, tr)),
        update: match &st {
            update::Status::Available(r) => Some(r.tag.clone()),
            _ => None,
        },
        ai_error: ai::error(),
    }
}

pub(super) fn menu(hwnd: HWND) {
    // SAFETY: menü bu fonksiyonda oluşturulup yok edilir.
    unsafe {
        let m = CreatePopupMenu();
        for (id, flags, text) in rows(&menu_state()) {
            AppendMenuW(m, flags, id, wide(&text).as_ptr());
        }
        // Kalın satır: simgeye sol tıkın yaptığı
        if let Some(id) = match prefs::left_click() {
            prefs::LeftClick::Open => Some(ID_UI),
            prefs::LeftClick::Processes => Some(ID_PROCS),
            prefs::LeftClick::Ai => Some(ai::ID_REPORT),
            prefs::LeftClick::Menu | prefs::LeftClick::None => None,
        } {
            SetMenuDefaultItem(m, id as u32, 0);
        }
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
        DestroyMenu(m);
        command(hwnd, cmd as usize);
    }
}

const CLICK: usize = lowmon_core::tray::cmd::CLICK;
const CLICK_LAST: usize = CLICK + prefs::LeftClick::ALL.len() - 1;

/// Menü öğesi ya da arayüzden gelen komut (ADR-0055, `WM_TRAY_CMD`): aynı kod yolu.
pub(super) fn command(hwnd: HWND, cmd: usize) {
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
            ID_PROCS => open_ui(hwnd, "--processes"),
            ID_SETTINGS => open_ui(hwnd, "--settings"),
            ID_RELOAD_ALL => {
                command(hwnd, ID_RELOAD);
                command(hwnd, ai::ID_RELOAD);
                command(hwnd, volume::ID_RELOAD);
            }
            ID_DIR => {
                if let Some(dir) = lowmon_deck::config_path().parent() {
                    open_folder(hwnd, dir);
                }
            }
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
            ai::ID_CODEX_HOOK_SET => ai::codex_hooks(hwnd, true),
            ai::ID_CODEX_HOOK_DEL => ai::codex_hooks(hwnd, false),
            ai::ID_VIEW_SIDE => ai::set_view(hwnd, lowmon_taskbar::AiMode::Side),
            ai::ID_VIEW_ROT => ai::set_view(hwnd, lowmon_taskbar::AiMode::Rotate),
            ai::ID_VIEW_LONG => ai::toggle_long(hwnd),
            ai::ID_OC_HOOK_SET => ai::oc_hooks(hwnd, true),
            ai::ID_OC_HOOK_DEL => ai::oc_hooks(hwnd, false),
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
            ID_DIAG_REPORT => {
                diag_open(hwnd);
            }
            ID_DIAG_SEND => diag_send(hwnd),
            ID_DIAG_DIR => open_folder(hwnd, &diag::dir()),
            id @ CLICK..=CLICK_LAST => {
                let _ = prefs::set(|p| p.left_click = prefs::LeftClick::ALL[id - CLICK]);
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

/// Raporu yazıp Notepad'de gösterir; olmazsa hatayı gösterir, `None`.
fn diag_open(hwnd: HWND) -> Option<std::path::PathBuf> {
    match diag::write_report() {
        Ok(path) => {
            open_notepad(hwnd, &path);
            Some(path)
        }
        Err(e) => {
            lowmon_deck::log::write(&format!("tanılama raporu yazılamadı: {e}"));
            msgbox(&e.to_string(), tr("Tanılama", "Diagnostics"), MB_ICONERROR);
            None
        }
    }
}

/// Rapor → Notepad'de göster → onayla → geliştiriciye yolla (ADR-0076). Hesap gerekmez.
fn diag_send(hwnd: HWND) {
    let title = tr("Tanılama raporu", "Diagnostics report");
    let Some(path) = diag_open(hwnd) else {
        return;
    };
    let ask = tr(
        "Rapor Not Defteri'nde açıldı. Token satırları çıkarıldı, kullanıcı adı, IP adresleri ve Claude hesap kimliği maskelendi; ayarlar ve son günlük satırları içinde.\n\nİstemediğiniz satırları silebilir, en üste sorunu yazabilirsiniz; sonra dosyayı kaydedin.\n\nRapor internetten geliştiriciye gönderilir, herkese açık yayımlanmaz. Gönderilsin mi?",
        "The report opened in Notepad. Token lines were removed, your user name, IP addresses and Claude account id masked; it contains settings and recent log lines.\n\nYou can delete lines you do not want to share and describe the problem at the top; then save the file.\n\nThe report is sent to the developer over the internet and is not published. Send it?",
    );
    if msgbox(ask, title, MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    std::thread::spawn(move || match diag::send(&path) {
        Ok(()) => {
            msgbox(
                tr("Rapor gönderildi, teşekkürler.", "Report sent, thank you."),
                title,
                MB_ICONINFORMATION,
            );
        }
        Err(e) => {
            lowmon_deck::log::write(&format!("tanılama raporu gönderilemedi: {e}"));
            let text = tr(
                "Rapor gönderilemedi. Dosyayı başka bir yolla iletebilirsiniz:",
                "The report could not be sent. You can share the file another way:",
            );
            msgbox(
                &format!("{text}\n{}\n\n{e}", path.display()),
                title,
                MB_ICONERROR,
            );
        }
    });
}

/// "Yerel ağda dinle": `deck.toml` `bind`'i loopback ↔ LAN IP, dinleyici yeniden açılır.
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

fn open_folder(hwnd: HWND, dir: &std::path::Path) {
    // SAFETY: NUL sonlu dizgeler çağrı boyunca yaşar.
    unsafe {
        ShellExecuteW(
            hwnd,
            wide("open").as_ptr(),
            wide(&dir.display().to_string()).as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        );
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

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(s: &MenuState) -> Vec<usize> {
        rows(s)
            .into_iter()
            .filter(|r| r.1 != MF_SEPARATOR)
            .map(|r| r.0)
            .collect()
    }

    #[test]
    fn quiet_menu_is_short() {
        let s = MenuState {
            ui: true,
            ai: true,
            sys_on: true,
            ..MenuState::default()
        };
        assert_eq!(
            ids(&s),
            [
                ID_UI,
                ID_PROCS,
                ai::ID_REPORT,
                ID_TB_SYS,
                ID_TB_AI,
                ID_MUTE,
                ID_SETTINGS,
                ID_EXIT
            ]
        );
        let sys = rows(&s).into_iter().find(|r| r.0 == ID_TB_SYS).unwrap();
        assert_eq!(sys.1, MF_STRING | MF_CHECKED);
    }

    #[test]
    fn conditional_rows() {
        let s = MenuState {
            ui: true,
            ai: true,
            alarms: true,
            update: Some("v9.9.9".into()),
            ai_error: Some("hata".into()),
            ..MenuState::default()
        };
        let got = ids(&s);
        for id in [ID_ALARM_DISMISS, ai::ID_NOW, ID_UPDATE_NOW] {
            assert!(got.contains(&id), "{id}");
        }
        // Arayüz ve AI yoksa: dosya yolu satırları, AI satırı yok
        let s = MenuState {
            ai_error: Some("hata".into()),
            ..MenuState::default()
        };
        let got = ids(&s);
        assert!(got.contains(&ID_DIR) && got.contains(&ID_DIAG_REPORT));
        // Arayüzsüz kurulum: dosyayla yapılamayanlar menüde kalır, güncelleme satırı tek
        for id in [ID_AUTO, ID_RELOAD_ALL, ID_UPDATE_NOW] {
            assert_eq!(got.iter().filter(|&&g| g == id).count(), 1, "{id}");
        }
        assert!(!got.contains(&ID_UI) && !got.contains(&ID_TB_AI) && !got.contains(&ai::ID_NOW));
    }
}
