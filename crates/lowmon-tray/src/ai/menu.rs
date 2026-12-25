//! Tray menüsü ve durum metinleri.
use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, HMENU, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING,
};

/// Tooltip için "%33/%68" (oturum/hafta); veri yoksa None.
pub fn short() -> Option<String> {
    AI.with_borrow(|a| {
        let (cfg, run) = a.as_ref()?;
        short_text(&run.state(), cfg.language)
    })
}

/// Sorgu hatası varsa yalnız "⚠ hata" (issue #101; yüzdeler zaten eski, tooltip 127 karakterde kesilir).
fn short_text(st: &State, lang: text::Lang) -> Option<String> {
    if !st.error.is_empty() {
        return Some(format!("⚠ {}", clip(&st.error, 40)));
    }
    short_of(st.snapshot.as_ref()?, lang)
}

/// Sorgu hatası Claude Code girişinden kaynaklanıyorsa çözüm ipucu (issue #101): tray, CLI açıkken
/// token'ı bilerek yenilemez (`fetch.rs` `may_refresh`); kullanıcı `claude` ile yeniletmeli.
pub fn hint(err: &str) -> Option<&'static str> {
    use text::Msg::*;
    let l = text::lang();
    [OAuthNoLogin, OAuthExpired, OAuthDenied, RefreshPrefix]
        .into_iter()
        .any(|m| err.contains(text::t(l, m)))
        .then(|| {
            tr(
                "Çözüm: terminalde `claude` çalıştırın, sonra Şimdi yenile",
                "Fix: run `claude` in a terminal, then Refresh now",
            )
        })
}

pub(super) fn short_of(s: &lowmon_ai::api::Snapshot, lang: text::Lang) -> Option<String> {
    let p = |w: &Option<lowmon_ai::api::Window>| {
        w.map_or("–".into(), |w| text::pct(lang, w.utilization))
    };
    (s.five_hour.is_some() || s.seven_day.is_some())
        .then(|| format!("{}/{}", p(&s.five_hour), p(&s.seven_day)))
}

pub(super) fn clip(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        s.chars().take(n - 1).chain(['…']).collect()
    } else {
        s.to_owned()
    }
}

/// Menüdeki durum satırı.
pub fn status(st: &State, now: i64, cfg_err: Option<&str>) -> String {
    if let Some(e) = cfg_err {
        return clip(&format!("{}: {e}", tr("Ayar hatası", "Config error")), 80);
    }
    if !st.error.is_empty() {
        return clip(&format!("{}: {}", tr("Hata", "Error"), st.error), 80);
    }
    let closed = if st.active {
        ""
    } else {
        tr(" · Claude kapalı", " · Claude closed")
    };
    if st.fetched_at == 0 {
        return if st.active {
            tr("Sorgulanıyor…", "Querying…").into()
        } else {
            tr("Claude kapalı · sorgu yok", "Claude closed · not querying").into()
        };
    }
    format!(
        "{} · {} {}{closed}",
        st.source,
        (now - st.fetched_at).max(0) / 60,
        tr("dk önce", "min ago")
    )
}

/// Antigravity durum satırı (`Ayarlar ▸ AI kullanımı ▸ Antigravity`).
fn ag_status_line(now: i64) -> String {
    let Ok(g) = GEMINI.lock() else {
        return String::new();
    };
    if !g.last_err.is_empty() {
        return clip(&format!("{}: {}", tr("Hata", "Error"), g.last_err), 80);
    }
    if g.groups.is_empty() {
        return tr(
            "Antigravity / agy kapalı · sorgu yok",
            "Antigravity / agy closed · not querying",
        )
        .into();
    }
    let src = match g.groups[0].source {
        "agy" => "agy CLI",
        _ => tr("yerel RPC", "local RPC"),
    };
    let mins = (now - g.groups[0].fetched_at).max(0) / 60;
    format!(
        "{src} · {} {} · {mins} {}",
        g.groups.len(),
        tr("havuz", "pools"),
        tr("dk önce", "min ago")
    )
}

/// Arayüz Ayarlar'ı için durum (ADR-0055): menüdeki satırların aynısı + işaretler.
pub fn ui_status(out: &mut Vec<(&'static str, String)>) {
    let st = AI.with_borrow(|a| a.as_ref().map(|(_, r)| r.state()).unwrap_or_default());
    let line = CFG_ERR.with_borrow(|e| status(&st, now(), e.as_deref()));
    let line = [vec![line], account_lines(&st)].concat().join(" | ");
    let acc = account();
    out.push((
        "ai_status",
        if acc.is_empty() {
            line
        } else {
            format!("org {}… · {line}", &acc[..8])
        },
    ));
    out.push(("ag_status", ag_status_line(now())));
    out.push(("ai_hint", hint(&st.error).unwrap_or_default().into()));
    out.push((
        "ai_view_side",
        u8::from(MODE.get() == AiMode::Side).to_string(),
    ));
    let provs = PROVIDERS.with_borrow(Vec::clone);
    let on: Vec<String> = Provider::ALL
        .iter()
        .map(|p| u8::from(provs.contains(p)).to_string())
        .collect();
    out.push(("ai_providers", on.join(",")));
    out.push(("ai_key", u8::from(session_file().exists()).to_string()));
    out.push(("ai_hooks", u8::from(claude_hooks_on()).to_string()));
    let ag_hooks = std::fs::read_to_string(lowmon_ai::hooks::ag_config_path())
        .is_ok_and(|t| lowmon_ai::hooks::ag_installed(&t));
    out.push(("ag_hooks", u8::from(ag_hooks).to_string()));
}

/// Hesap başına durum satırı (ADR-0059): "work · S 12% · W 30%" ya da hata.
pub(super) fn account_lines(st: &State) -> Vec<String> {
    st.accounts
        .iter()
        .map(|a| match (&a.snapshot, a.error.is_empty()) {
            (Some(s), true) => {
                let p = |w: Option<lowmon_ai::api::Window>| {
                    w.map_or("—".into(), |w| format!("{:.0}%", w.utilization))
                };
                format!("{} · S {} · W {}", a.label, p(s.five_hour), p(s.seven_day))
            }
            _ => format!("{} · {}", a.label, a.error.lines().next().unwrap_or("—")),
        })
        .collect()
}

/// "AI kullanımı ▸"; dönen menü üst menüyle birlikte yok edilir.
pub fn menu() -> HMENU {
    let st = AI.with_borrow(|a| a.as_ref().map(|(_, r)| r.state()).unwrap_or_default());
    let line = CFG_ERR.with_borrow(|e| status(&st, now(), e.as_deref()));
    // ADR-0052: hangi hesabın gösterildiği
    let acc = account();
    let line = if acc.is_empty() {
        line
    } else {
        format!("org {}… · {line}", &acc[..8])
    };
    // SAFETY: dizgeler çağrı boyunca yaşar; menü tutamacı çağırana devredilir.
    unsafe {
        let sub = CreatePopupMenu();
        AppendMenuW(sub, MF_STRING | MF_GRAYED, 0, crate::wide(&line).as_ptr());
        for l in account_lines(&st) {
            AppendMenuW(sub, MF_STRING | MF_GRAYED, 0, crate::wide(&l).as_ptr());
        }
        if let Some(h) = hint(&st.error) {
            AppendMenuW(sub, MF_STRING | MF_GRAYED, 0, crate::wide(h).as_ptr());
        }
        AppendMenuW(sub, MF_SEPARATOR, 0, ptr::null());
        for (id, t) in [
            (
                ID_REPORT,
                tr("Rapor (token dökümü)", "Report (token breakdown)"),
            ),
            (ID_NOW, tr("Şimdi yenile", "Refresh now")),
            (ID_CFG, tr("Ayar dosyasını aç", "Open config file")),
            (ID_RELOAD, tr("Ayarı yeniden yükle", "Reload config")),
        ] {
            AppendMenuW(sub, MF_STRING, id, crate::wide(t).as_ptr());
        }
        // ADR-0046: görünüm modu ve sağlayıcılar (taskbar.toml'a yazılır)
        AppendMenuW(sub, MF_SEPARATOR, 0, ptr::null());
        let side = MODE.get() == AiMode::Side;
        for (id, t, on) in [
            (
                ID_VIEW_SIDE,
                tr("Görünüm: yan yana", "View: side by side"),
                side,
            ),
            (
                ID_VIEW_ROT,
                tr("Görünüm: dönüşümlü", "View: rotating"),
                !side,
            ),
        ] {
            let f = MF_STRING | if on { MF_CHECKED } else { 0 };
            AppendMenuW(sub, f, id, crate::wide(t).as_ptr());
        }
        let provs = PROVIDERS.with_borrow(Vec::clone);
        for (i, p) in Provider::ALL.into_iter().enumerate() {
            let on = provs.contains(&p);
            // son açık sağlayıcı kapatılamaz
            let f = MF_STRING
                | if on { MF_CHECKED } else { 0 }
                | if on && provs.len() == 1 { MF_GRAYED } else { 0 };
            AppendMenuW(sub, f, ID_PROV + i, crate::wide(p.name()).as_ptr());
        }
        // sessionKey: OAuth olmazsa claude.ai çerezi (DPAPI, `session.bin`)
        AppendMenuW(sub, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(
            sub,
            MF_STRING,
            ID_KEY_SAVE,
            crate::wide(tr(
                "Panodan sessionKey kaydet",
                "Save sessionKey from clipboard",
            ))
            .as_ptr(),
        );
        let has = if session_file().exists() {
            0
        } else {
            MF_GRAYED
        };
        AppendMenuW(
            sub,
            MF_STRING | has,
            ID_KEY_DEL,
            crate::wide(tr("sessionKey'i sil", "Delete sessionKey")).as_ptr(),
        );
        // ADR-0034: etkinlik balonu için Claude Code hook'ları
        let on = claude_hooks_on();
        AppendMenuW(sub, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(
            sub,
            MF_STRING,
            ID_HOOK_SET,
            crate::wide(if on {
                tr(
                    "Claude Code hook'larını yeniden kur",
                    "Reinstall Claude Code hooks",
                )
            } else {
                tr("Claude Code hook'larını kur", "Install Claude Code hooks")
            })
            .as_ptr(),
        );
        AppendMenuW(
            sub,
            MF_STRING | if on { 0 } else { MF_GRAYED },
            ID_HOOK_DEL,
            crate::wide(tr(
                "Claude Code hook'larını kaldır",
                "Remove Claude Code hooks",
            ))
            .as_ptr(),
        );
        let ag_on = std::fs::read_to_string(lowmon_ai::hooks::ag_config_path())
            .is_ok_and(|t| lowmon_ai::hooks::ag_installed(&t));
        AppendMenuW(
            sub,
            MF_STRING,
            ID_AG_HOOK_SET,
            crate::wide(if ag_on {
                tr(
                    "Antigravity hook'larını yeniden kur",
                    "Reinstall Antigravity hooks",
                )
            } else {
                tr("Antigravity hook'larını kur", "Install Antigravity hooks")
            })
            .as_ptr(),
        );
        AppendMenuW(
            sub,
            MF_STRING | if ag_on { 0 } else { MF_GRAYED },
            ID_AG_HOOK_DEL,
            crate::wide(tr(
                "Antigravity hook'larını kaldır",
                "Remove Antigravity hooks",
            ))
            .as_ptr(),
        );
        let codex_on = std::fs::read_to_string(lowmon_ai::hooks::codex_config_path())
            .is_ok_and(|t| lowmon_ai::hooks::installed(&t));
        AppendMenuW(
            sub,
            MF_STRING,
            ID_CODEX_HOOK_SET,
            crate::wide(if codex_on {
                tr("Codex hook'larını yeniden kur", "Reinstall Codex hooks")
            } else {
                tr("Codex hook'larını kur", "Install Codex hooks")
            })
            .as_ptr(),
        );
        AppendMenuW(
            sub,
            MF_STRING | if codex_on { 0 } else { MF_GRAYED },
            ID_CODEX_HOOK_DEL,
            crate::wide(tr("Codex hook'larını kaldır", "Remove Codex hooks")).as_ptr(),
        );
        sub
    }
}
