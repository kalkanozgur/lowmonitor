//! Tray menüsü ve durum metinleri.
use super::*;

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
    out.push(("ai_long", u8::from(LONG.get()).to_string()));
    let codex = std::fs::read_to_string(lowmon_ai::hooks::codex_config_path())
        .is_ok_and(|t| lowmon_ai::hooks::installed(&t));
    out.push(("codex_hooks", u8::from(codex).to_string()));
    let oc = lowmon_ai::hooks::oc_plugin_path().exists();
    out.push(("oc_hooks", u8::from(oc).to_string()));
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

/// Menüdeki hata satırı: ayar ya da sorgu hatası varsa (yoksa satır yok).
pub fn error() -> Option<String> {
    let st = AI.with_borrow(|a| a.as_ref().map(|(_, r)| r.state()).unwrap_or_default());
    CFG_ERR.with_borrow(|e| {
        (e.is_some() || !st.error.is_empty()).then(|| status(&st, now(), e.as_deref()))
    })
}
