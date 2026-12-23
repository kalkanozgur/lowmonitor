//! Tray menüsü ve komutları.
use super::*;
use windows_sys::Win32::{
    Foundation::POINT,
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, DestroyMenu, DestroyWindow, GetCursorPos, HMENU,
            MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, SW_HIDE, SW_SHOWNORMAL,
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

pub(super) fn menu(hwnd: HWND) {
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
            ID_DIAG_REPORT => {
                diag_open(hwnd);
            }
            ID_DIAG_SEND => diag_send(hwnd),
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
                ID_DIAG_SEND,
                tr(
                    "Raporu geliştiriciye gönder…",
                    "Send report to the developer…",
                ),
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

/// Raporu yazıp Notepad'de gösterir; olmazsa hatayı gösterir, `None`.
fn diag_open(hwnd: HWND) -> Option<(std::path::PathBuf, String)> {
    match diag::write_report() {
        Ok(r) => {
            open_notepad(hwnd, &r.0);
            Some(r)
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
    let Some((path, _)) = diag_open(hwnd) else {
        return;
    };
    let ask = tr(
        "Rapor Not Defteri'nde açıldı. Token satırları çıkarıldı, kullanıcı adı maskelendi; ayarlar, IP adresleri ve son günlük satırları içinde.\n\nİstemediğiniz satırları silebilir, en üste sorunu yazabilirsiniz; sonra dosyayı kaydedin.\n\nRapor internetten geliştiriciye gönderilir, herkese açık yayımlanmaz. Gönderilsin mi?",
        "The report opened in Notepad. Token lines were removed and your user name masked; it contains settings, IP addresses and recent log lines.\n\nYou can delete lines you do not want to share and describe the problem at the top; then save the file.\n\nThe report is sent to the developer over the internet and is not published. Send it?",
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

/// Rapor → Notepad'de göster + panoya kopyala → onayla → tarayıcıda hazır başlıklı issue sayfası.
/// Rapor URL'ye girmez; gönderme kullanıcının kendi GitHub hesabıyla, kendi yapıştırmasıyla olur.
fn diag_issue(hwnd: HWND) {
    let title = tr("Tanılama raporu", "Diagnostics report");
    let Some((path, text)) = diag_open(hwnd) else {
        return;
    };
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
