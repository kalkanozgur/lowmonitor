//! Ayarlar sekmesi: form, tray durumu, servis ayarları.
use super::*;
use lowmon_taskbar::{SYS_CELLS, SysCell};

/// Formu dosyalardan doldurur; `note` başarı iletisi (okuma hatası varsa o gösterilir).
pub(super) fn settings_load(ui: &MainWindow, note: Option<String>) {
    let (f, errs) = settings::load();
    ST_BASE.with(|b| *b.borrow_mut() = f.clone());
    ui.set_st(f);
    set_sys_order(ui);
    ui.set_st_dirty(false);
    ui.set_st_invalid("".into());
    ui.set_st_error(!errs.is_empty());
    ui.set_st_status(
        if errs.is_empty() {
            note.unwrap_or_default()
        } else {
            errs.join(" · ")
        }
        .into(),
    );
}

fn sys_order() -> [SysCell; 9] {
    lowmon_taskbar::Config::load(&lowmon_taskbar::config_path())
        .unwrap_or_default()
        .sys
        .order
}

fn set_sys_order(ui: &MainWindow) {
    let v: Vec<i32> = sys_order()
        .iter()
        .map(|c| SYS_CELLS.iter().position(|x| x == c).unwrap_or(0) as i32)
        .collect();
    ui.set_sys_order(ModelRc::new(VecModel::from(v)));
}

/// Hücre sırasını hemen yazar (tray hücre anahtarları gibi, Kaydet beklemez) ve tray'e bildirir.
fn write_sys_order(ui: &MainWindow, v: settings::Val) {
    let r = settings::write(
        &lowmon_taskbar::config_path(),
        &[(&["sys", "order"], v)],
        |s| lowmon_taskbar::Config::parse(s).map(|_| ()),
    );
    match r {
        Ok(()) => {
            #[cfg(windows)]
            win::tray_reload(1);
        }
        Err(e) => {
            ui.set_st_error(true);
            ui.set_st_status(e.into());
        }
    }
    set_sys_order(ui);
}

/// Formda kaydedilmemiş değişiklik yok.
pub(super) fn settings_clean(ui: &MainWindow) -> bool {
    ST_BASE.with_borrow(|b| *b == ui.get_st())
}

/// Form değişti: kaydedilmemiş / geçersiz göstergesi.
fn settings_edited(ui: &MainWindow) {
    let dirty = !settings_clean(ui);
    let invalid = if dirty {
        ui.set_st_error(false); // önceki kayıt hatası eskidi
        ST_BASE
            .with_borrow(|b| settings::diff(b, &ui.get_st()).err())
            .unwrap_or_default()
    } else {
        String::new()
    };
    ui.set_st_dirty(dirty);
    ui.set_st_invalid(invalid.into());
}

/// Tray'in şu an dinlediği telefon portu (taze sorulur; tray kapalıysa `None`).
fn tray_port() -> Option<u16> {
    #[cfg(windows)]
    return win::tray_status()?.get("phone_port")?.parse().ok();
    #[cfg(not(windows))]
    None
}

/// Tray durumu → form (ADR-0055). `None` = tray kapalı.
pub(super) fn tray_state(m: Option<&std::collections::HashMap<String, String>>) -> TrayState {
    let Some(m) = m else {
        return TrayState {
            vol_enabled: -1,
            ..Default::default()
        };
    };
    let s = |k: &str| -> slint::SharedString { m.get(k).map_or("", |v| v).into() };
    let b = |k: &str| m.get(k).is_some_and(|v| v == "1");
    let list = |k: &str| -> ModelRc<bool> {
        let v: Vec<bool> = m
            .get(k)
            .map(|v| v.split(',').map(|x| x == "1").collect())
            .unwrap_or_default();
        ModelRc::new(VecModel::from(v))
    };
    let names: Vec<slint::SharedString> = lowmon_taskbar::Provider::ALL
        .iter()
        .map(|p| p.name().into())
        .collect();
    TrayState {
        running: true,
        autostart: b("autostart"),
        balloons: b("balloons"),
        mute: b("mute"),
        left_click: m
            .get("left_click")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        update: s("update"),
        update_busy: b("update_busy"),
        update_avail: b("update_avail"),
        update_check: b("update_check"),
        no_phone: b("no_phone"),
        no_ai: b("no_ai"),
        phone: s("phone"),
        phone_listening: b("phone_listening"),
        lan: b("lan"),
        ai_status: s("ai_status"),
        ag_status: s("ag_status"),
        ai_hint: s("ai_hint"),
        ai_side: b("ai_view_side"),
        ai_long: b("ai_long"),
        prov_names: ModelRc::new(VecModel::from(names)),
        providers: list("ai_providers"),
        ai_key: b("ai_key"),
        ai_hooks: b("ai_hooks"),
        ag_hooks: b("ag_hooks"),
        codex_hooks: b("codex_hooks"),
        oc_hooks: b("oc_hooks"),
        vol_status: s("vol_status"),
        vol_enabled: m
            .get("vol_enabled")
            .and_then(|v| v.parse().ok())
            .unwrap_or(-1),
        cells: list("cells"),
    }
}

/// Tray durumunu arka planda ister; güncelleme sürerken saniyede bir yineler (yeni istek eskisini bitirir).
/// `reload`: komut ayar dosyasını değiştirmiş olabilir (LAN → `bind`); form temizse yeniden okunur.
pub(super) fn tray_refresh(ui: &MainWindow, delay_ms: u64, reload: bool) {
    #[cfg(windows)]
    {
        use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
        static GEN: AtomicU32 = AtomicU32::new(0);
        let mine = GEN.fetch_add(1, Relaxed) + 1;
        let w = ui.as_weak();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            let mut reload = reload;
            loop {
                let m = win::tray_status();
                let busy = m
                    .as_ref()
                    .is_some_and(|m| m.get("update_busy").is_some_and(|v| v == "1"));
                let first = std::mem::take(&mut reload);
                let r = w.upgrade_in_event_loop(move |ui| {
                    ui.set_tray(tray_state(m.as_ref()));
                    if first && settings_clean(&ui) {
                        settings_load(&ui, None);
                    }
                });
                if r.is_err() || !busy {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
                if GEN.load(Relaxed) != mine {
                    return;
                }
            }
        });
    }
    #[cfg(not(windows))]
    let _ = (ui, delay_ms, reload);
}

/// Servis config.toml → form. Okunamazsa kayıt kapalı (`SVC_BASE = None`).
pub(super) fn svc_load(ui: &MainWindow, note: Option<String>) {
    match settings::svc_load(&settings::svc_config_path()) {
        Ok(f) => {
            SVC_BASE.with(|b| *b.borrow_mut() = Some(f.clone()));
            ui.set_svc(f);
            ui.set_svc_error(false);
            ui.set_svc_status(note.unwrap_or_default().into());
        }
        Err(e) => {
            SVC_BASE.with(|b| *b.borrow_mut() = None);
            ui.set_svc_error(true);
            ui.set_svc_status(format!("config.toml: {e}").into());
        }
    }
}

pub(super) fn svc_init(ui: &MainWindow) {
    let w = ui.as_weak();
    ui.on_svc_load(move || {
        if let Some(ui) = w.upgrade() {
            svc_load(&ui, None);
        }
    });
    let w = ui.as_weak();
    ui.on_svc_save(move || {
        let Some(ui) = w.upgrade() else { return };
        let Some(old) = SVC_BASE.with(|b| b.borrow().clone()) else {
            return svc_load(&ui, None);
        };
        match settings::svc_save(&settings::svc_config_path(), &old, &ui.get_svc()) {
            Ok(false) => {
                ui.set_svc_error(false);
                ui.set_svc_status(tr("Değişiklik yok", "No changes").into());
            }
            Ok(true) => {
                svc_load(&ui, Some(tr("Kaydedildi; servis yeniden yükleniyor…", "Saved; reloading service…").into()));
                #[cfg(windows)]
                {
                    let w = ui.as_weak();
                    std::thread::spawn(move || {
                        let r = win::reload_service();
                        let _ = w.upgrade_in_event_loop(move |ui| {
                            ui.set_svc_error(r.is_err());
                            ui.set_svc_status(match r {
                                Ok(()) => tr("Kaydedildi, servis yeniden yükledi", "Saved, service reloaded").into(),
                                Err(e) => format!(
                                    "{} ({e})",
                                    tr("Kaydedildi ama servis yeniden yüklemedi; servis yeniden başlayınca okunur", "Saved but service did not reload; read on service restart")
                                )
                                .into(),
                            });
                        });
                    });
                }
            }
            Err(e) => {
                ui.set_svc_error(true);
                ui.set_svc_status(e.into());
            }
        }
    });
    svc_load(ui, None);
}

pub(super) fn settings_init(ui: &MainWindow, offset: i64) {
    ui.set_tray(tray_state(None));
    let w = ui.as_weak();
    ui.on_st_edited(move || {
        w.upgrade().inspect(settings_edited);
    });
    let w = ui.as_weak();
    ui.on_tray_cmd(move |id| {
        let Some(ui) = w.upgrade() else { return };
        #[cfg(windows)]
        win::tray_cmd(id as usize);
        #[cfg(not(windows))]
        let _ = id;
        tray_refresh(&ui, 500, true); // komut kuyrukta: tray işledikten sonra sor
    });
    let w = ui.as_weak();
    ui.on_service_elevate(move || {
        #[cfg(windows)]
        {
            let w = w.clone();
            std::thread::spawn(move || {
                let code = win::service_settings_elevated();
                if code == procs::exit::OK || code == procs::exit::CANCELLED {
                    return;
                }
                let _ = w.upgrade_in_event_loop(move |ui| {
                    ui.set_st_error(true);
                    ui.set_st_status(
                        format!(
                            "{} ({code})",
                            tr(
                                "Yükseltilmiş kopya açılamadı",
                                "Could not start elevated copy"
                            )
                        )
                        .into(),
                    );
                });
            });
        }
        #[cfg(not(windows))]
        let _ = &w;
    });
    let w = ui.as_weak();
    ui.on_sys_swap(move |a, b| {
        let Some(ui) = w.upgrade() else { return };
        let mut o = sys_order();
        let (a, b) = (a as usize, b as usize);
        if a < o.len() && b < o.len() {
            o.swap(a, b);
            write_sys_order(&ui, settings::Val::Str(lowmon_taskbar::order_text(&o)));
        }
    });
    let w = ui.as_weak();
    ui.on_sys_reset(move || {
        if let Some(ui) = w.upgrade() {
            write_sys_order(&ui, settings::Val::Remove);
        }
    });
    let w = ui.as_weak();
    ui.on_settings_load(move || {
        if let Some(ui) = w.upgrade() {
            settings_load(&ui, None);
        }
    });
    let w = ui.as_weak();
    ui.on_settings_save(move || {
        let Some(ui) = w.upgrade() else { return };
        let old = ST_BASE.with(|b| b.borrow().clone());
        let new = ui.get_st();
        // Tray'in kendi dinlediği porta dönüş engellenmez
        let port = new.port.trim().parse().unwrap_or(0);
        let saved =
            if old.port != new.port && settings::port_busy(port) && tray_port() != Some(port) {
                Err(format!(
                    "port {port}: {}",
                    tr("başka bir program kullanıyor", "used by another program")
                ))
            } else {
                settings::save(&old, &new)
            };
        match saved {
            Ok(written) if written == [false; 3] => {
                ui.set_st_error(false);
                ui.set_st_status(tr("Değişiklik yok", "No changes").into());
            }
            Ok(written) => {
                if written[0] && old.lang != new.lang {
                    let l = if new.lang == 1 {
                        lowmon_ai::text::Lang::En
                    } else {
                        lowmon_ai::text::Lang::Tr
                    };
                    lowmon_ai::text::set_lang(l);
                    ui.global::<Lang>().set_english(new.lang == 1);
                }
                let bits = (written[0] || written[1]) as usize | (written[2] as usize) << 1;
                #[cfg(windows)]
                let sent = bits == 0 || win::tray_reload(bits);
                #[cfg(not(windows))]
                let sent = bits == 0;
                let note = if sent {
                    tr("Kaydedildi, tray'e bildirildi", "Saved, tray notified")
                } else {
                    tr(
                        "Kaydedildi (tray kapalı: açılışta okunur)",
                        "Saved (tray not running: read on start)",
                    )
                };
                settings_load(&ui, Some(note.into()));
                // Tray yeni portta dinleyecek; arayüz eskisini sonsuza dek denemesin
                if written[2]
                    && old.port != new.port
                    && let Some((port, token)) = target()
                {
                    let reason = tr("port değişti", "port changed").into();
                    apply(&ui, Event::Disconnected { reason }, offset);
                    start_client(&ui, port, token, offset);
                }
                tray_refresh(&ui, 500, false);
            }
            Err(e) => {
                ui.set_st_error(true);
                ui.set_st_status(e.into());
            }
        }
    });
}
