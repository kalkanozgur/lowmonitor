//! Olaylar sekmesi: liste, süzgeç, açıklama metinleri.
use super::*;

/// Olaylar sekmesi kancaları (filtre, arama, yenile).
pub(super) fn events_init(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Events>();
    g.set_rows(ModelRc::new(VecModel::<EventRow>::default()));
    g.set_active(ModelRc::new(VecModel::<ActiveAlarm>::default()));
    let w = ui.as_weak();
    g.on_filter_changed(move || {
        if let Some(ui) = w.upgrade() {
            events_rebuild(&ui, offset);
        }
    });
    let w = ui.as_weak();
    g.on_dismiss(move || {
        let id = lowmon_core::tray::cmd::ALARM_DISMISS as i32;
        w.upgrade().inspect(|ui| ui.invoke_tray_cmd(id));
    });
    g.on_refresh(|| {
        QUERY
            .with(|q| q.borrow().as_ref().map(|f| f()))
            .unwrap_or_default()
    });
}

/// Satırları ve aktif alarm kartlarını günlükten yeniden kurar (yalnız olay gelince / filtre değişince).
pub(super) fn events_rebuild(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Events>();
    let (filter, query) = (g.get_filter(), g.get_query());
    let now = now_ms();
    let today = &fmt_time(now, offset)[..10];
    // Bugünse "14:32", değilse "12-11 14:32"
    let hm = |ms: u64| {
        let t = fmt_time(ms, offset);
        if &t[..10] == today {
            t[11..16].to_string()
        } else {
            t[5..16].to_string()
        }
    };
    let dur = |ms: u64| events::duration(ms, tr);
    // Günlükte Geçmiş sorgusundan eski olaylar da var; sekme son 24 sa + süren alarmlar
    let since = now.saturating_sub(24 * 3_600_000);
    let entries: Vec<events::Entry> = EVLOG
        .with_borrow(events::Log::entries)
        .into_iter()
        .filter(|e| e.kind == 0 || e.end_ms.or(e.start_ms).unwrap_or(0) >= since)
        .collect();
    let rows: Vec<EventRow> = entries
        .iter()
        .filter_map(|e| {
            let desc = event_desc(&e.item);
            if !events::matches(e, filter, &desc, &query) {
                return None;
            }
            let (time, span) = match (e.kind, e.start_ms, e.end_ms) {
                (0, Some(st), _) => (
                    hm(st),
                    format!(
                        "{} · {}",
                        tr("sürüyor", "ongoing"),
                        dur(now.saturating_sub(st))
                    ),
                ),
                (1, Some(st), Some(en)) => (
                    hm(st),
                    format!("→ {} · {}", hm(en), dur(en.saturating_sub(st))),
                ),
                (1, None, Some(en)) => (hm(en), tr("temizlendi", "cleared").into()),
                (_, st, en) => (hm(st.or(en).unwrap_or(0)), String::new()),
            };
            Some(EventRow {
                time: time.into(),
                span: span.into(),
                kind: e.kind as i32,
                name: e.item.name.as_str().into(),
                desc: desc.into(),
                value: fmt_event_value(&e.item).into(),
            })
        })
        .collect();
    // Aktif liste deck'ten (`alarms`); açılışı günlükteyse değer + başlangıç oradan
    let active: Vec<ActiveAlarm> = ui
        .get_alarms()
        .split(", ")
        .filter(|n| !n.is_empty())
        .map(|n| {
            let open = entries.iter().find(|e| e.kind == 0 && e.item.name == n);
            let fallback = EventItem {
                kind: events::RAISE,
                name: n.into(),
                ..Default::default()
            };
            let item = open.map_or(&fallback, |e| &e.item);
            ActiveAlarm {
                name: n.into(),
                desc: event_desc(item).into(),
                value: open
                    .map(|e| fmt_event_value(&e.item))
                    .unwrap_or_default()
                    .into(),
                since: open
                    .and_then(|e| e.start_ms)
                    .map(|st| {
                        format!(
                            "{} {} · {}",
                            tr("Başlangıç", "Since"),
                            hm(st),
                            dur(now.saturating_sub(st))
                        )
                    })
                    .unwrap_or_default()
                    .into(),
            }
        })
        .collect();
    set_vec(g.get_rows(), rows, |v| g.set_rows(v));
    set_vec(g.get_active(), active, |v| g.set_active(v));
}

/// Olayın okunur açıklaması. Sistem adları `lowmon-svc` `main.rs` (`sys.push` / `start_events`) ile aynı.
pub(super) fn event_desc(e: &EventItem) -> String {
    let t = |a: &'static str, b: &'static str| tr(a, b).to_string();
    match (e.kind, e.name.as_str()) {
        (2, "service_start") => t("Servis başladı", "Service started"),
        (2, "config_invalid") => t(
            "config.toml hatalı; varsayılan ayarlar kullanılıyor",
            "config.toml invalid; using defaults",
        ),
        (2, "pipe_unavailable") => t(
            "Pipe açılamadı; tray ve arayüz servise bağlanamaz",
            "Pipe unavailable; tray and UI cannot connect",
        ),
        (2, "integrity") => t(
            "Kayıt dosyasında bozuk bölüm bulundu, atlandı (önceki kapanış temiz değil)",
            "Corrupt log section found and skipped (unclean shutdown)",
        ),
        (2, "retention_ok") => format!(
            "{} ({})",
            tr("Eski kayıtlar temizlendi", "Old logs pruned"),
            e.value
        ),
        (2, "retention_error") => t("Eski kayıtlar temizlenemedi", "Pruning old logs failed"),
        (2, "control_pause") => t("Kayıt duraklatıldı", "Recording paused"),
        (2, "control_resume") => t("Kayıt sürdürüldü", "Recording resumed"),
        (2, "control_reload") if e.value != 0 => t("Ayarlar yeniden yüklendi", "Settings reloaded"),
        (2, "control_reload") => t(
            "Ayarlar yeniden yüklenemedi (config.toml hatalı)",
            "Settings reload failed (config.toml invalid)",
        ),
        (2, "write_error") => t("Kayıt dosyasına yazılamadı", "Log write failed"),
        (2, _) => String::new(),
        (k, name) => {
            // shortcut: metrik kural adından tahmin (kural tanımı config.toml'da, kullanıcıya kapalı); alarm tanımı UI'a gelirse oradan
            let what = match name.split(['_', '.']).next().unwrap_or("") {
                "cpu" => tr("CPU kullanımı", "CPU usage"),
                "ram" | "mem" => tr("Bellek kullanımı", "Memory usage"),
                "disk" => tr("Disk", "Disk"),
                "net" => tr("Ağ", "Network"),
                _ => tr("Ölçüm", "Metric"),
            };
            let state = if k == 0 {
                tr("eşiği aştı", "crossed threshold")
            } else {
                tr("normale döndü", "back to normal")
            };
            format!("{what} {state}")
        }
    }
}

/// Alarm değeri × 100 gelir (LM); sistem olayının değeri kod → gösterilmez.
// shortcut: birim addan tahmin (cpu_/ram_ → %); LM yeni alarm türü eklerse birim buraya
pub(super) fn fmt_event_value(e: &EventItem) -> String {
    if e.kind == 2 {
        return String::new();
    }
    let unit = if e.name.starts_with("cpu") || e.name.starts_with("ram") {
        "%"
    } else {
        ""
    };
    format!("{:.1}{unit}", e.value as f64 / 100.0)
}
