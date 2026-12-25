//! Arayüz Ayarlar sekmesi için durum dosyası (ADR-0055).
use super::*;

/// Arayüz Ayarlar'ı için durum dosyası (ADR-0055); `WM_TRAY_STATUS` ile istenir. Token yazılmaz.
pub(super) fn write_status() {
    let mut v: Vec<(&'static str, String)> = Vec::new();
    let b = |x: bool| u8::from(x).to_string();
    v.push(("autostart", b(autostart::enabled())));
    v.push(("balloons", b(prefs::balloons())));
    v.push(("left_click", (prefs::left_click() as u8).to_string()));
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
    // Arayüz: tray'in kendi portuna dönüş "başka program kullanıyor" sayılmasın
    let port = DECK.with_borrow(|d| Some(d.as_ref()?.config()?.port.to_string()));
    v.push(("phone_port", port.unwrap_or_default()));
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
