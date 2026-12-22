//! Claude Code / Antigravity hook'larını kurma, kaldırma, yenileme (ADR-0034, ADR-0066).
use super::*;

pub(super) fn claude_settings() -> std::path::PathBuf {
    lowmon_ai::claude_dir().join("settings.json")
}

#[derive(Clone, Copy)]
enum HookTarget {
    Claude,
    Antigravity,
}

fn hook_exe() -> Result<std::path::PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("lowmon-hook.exe");
    if !exe.exists() {
        return Err(format!("{} yok", exe.display()));
    }
    Ok(exe)
}

/// JSON hook dosyasına bizim girdileri yazar / siler; `when(metin)` `false` ise dokunmaz (`Ok(false)`).
fn write_hooks(
    target: HookTarget,
    path: &std::path::Path,
    install: bool,
    when: impl FnOnce(&str) -> bool,
) -> Result<bool, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    if !when(&text) {
        return Ok(false);
    }
    let out = if install {
        let exe = hook_exe()?;
        match target {
            HookTarget::Claude => {
                lowmon_ai::hooks::install(&text, &lowmon_ai::hooks::command(&exe))?
            }
            HookTarget::Antigravity => {
                lowmon_ai::hooks::ag_install(&text, &lowmon_ai::hooks::ag_command(&exe))?
            }
        }
    } else {
        let res = match target {
            HookTarget::Claude => lowmon_ai::hooks::uninstall(&text)?,
            HookTarget::Antigravity => lowmon_ai::hooks::ag_uninstall(&text)?,
        };
        match res {
            Some(t) => t,
            None => return Ok(false),
        }
    };
    let bak = path.with_extension("json.lowmon-backup");
    if !text.is_empty() && !bak.exists() {
        std::fs::write(&bak, &text).map_err(|e| e.to_string())?;
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    lowmon_ai::win::write_atomic(path, out.as_bytes()).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Açılışta: hook'lar kuruluysa ama olay listesi eskiyse (ADR-0051 / ADR-0066) kendi girdilerimizi yeniler, sessiz.
pub(super) fn upgrade_hooks() {
    for (target, path, outdated) in [
        (
            HookTarget::Claude,
            claude_settings(),
            lowmon_ai::hooks::outdated as fn(&str) -> bool,
        ),
        (
            HookTarget::Antigravity,
            lowmon_ai::hooks::ag_config_path(),
            lowmon_ai::hooks::ag_outdated as fn(&str) -> bool,
        ),
    ] {
        match write_hooks(target, &path, true, outdated) {
            Ok(true) => log(&format!(
                "hook olay listesi güncellendi: {}",
                path.display()
            )),
            Ok(false) => {}
            Err(e) => log(&format!("hook güncellenemedi: {e}")),
        }
    }
}

fn install_hooks(hwnd: HWND, target: HookTarget, install: bool) {
    let path = match target {
        HookTarget::Claude => claude_settings(),
        HookTarget::Antigravity => lowmon_ai::hooks::ag_config_path(),
    };
    let r = write_hooks(target, &path, install, |_| true);
    let name = match target {
        HookTarget::Claude => "Claude Code",
        HookTarget::Antigravity => "Antigravity",
    };
    match r {
        Ok(changed) => {
            log(&format!(
                "{name} hook {}: {}",
                if install { "kuruldu" } else { "kaldırıldı" },
                path.display()
            ));
            let off = install && !test_bubble();
            let m = match (target, install, changed) {
                (HookTarget::Claude, true, _) if off => tr(
                    "Claude Code hook'ları kuruldu. Açık Claude Code oturumları yeniden başlatılınca etkin olur.\n\nEtkinlik balonu kapalı ya da AI bloğu gizli (taskbar.toml [ai] bubble / enabled).",
                    "Claude Code hooks installed. Restart open Claude Code sessions to activate them.\n\nThe activity bubble is off or the AI block is hidden (taskbar.toml [ai] bubble / enabled).",
                ).into(),
                (HookTarget::Claude, true, _) => tr(
                    "Claude Code hook'ları kuruldu. Açık Claude Code oturumları yeniden başlatılınca etkin olur.\n\nAI bloğunun üstündeki deneme balonu olayların görüneceği yer.",
                    "Claude Code hooks installed. Restart open Claude Code sessions to activate them.\n\nThe test bubble above the AI block is where events will appear.",
                ).into(),
                (HookTarget::Antigravity, true, _) if off => tr(
                    "Antigravity hook'ları kuruldu. Yeni tur / araç çağrılarında etkin olur.\n\nEtkinlik balonu kapalı ya da AI bloğu gizli (taskbar.toml [ai] bubble / enabled).",
                    "Antigravity hooks installed. Active on new turns / tool calls.\n\nThe activity bubble is off or the AI block is hidden (taskbar.toml [ai] bubble / enabled).",
                ).into(),
                (HookTarget::Antigravity, true, _) => tr(
                    "Antigravity hook'ları kuruldu. Yeni tur / araç çağrılarında etkin olur.\n\nAI bloğunun üstündeki deneme balonu olayların görüneceği yer.",
                    "Antigravity hooks installed. Active on new turns / tool calls.\n\nThe test bubble above the AI block is where events will appear.",
                ).into(),
                (_, false, true) => format!(
                    "{name} {}",
                    tr("hook'ları kaldırıldı.", "hooks removed.")
                ),
                (_, false, false) => tr(
                    "Kurulu LowMonitor hook'u yok.",
                    "No LowMonitor hooks installed.",
                ).into(),
            };
            message(hwnd, &m, MB_ICONINFORMATION);
        }
        Err(e) => {
            log(&format!("{name} hook ayarı yazılamadı: {e}"));
            message(
                hwnd,
                &format!(
                    "{name} {}\n{}\n\n{e}",
                    tr("ayarı değiştirilmedi:", "settings were not changed:"),
                    path.display()
                ),
                MB_ICONERROR,
            );
        }
    }
}

/// Claude Code hook'larını kur / kaldır (ADR-0034 Parça 4).
pub fn hooks(hwnd: HWND, install: bool) {
    install_hooks(hwnd, HookTarget::Claude, install);
}

/// Antigravity hook'larını kur / kaldır (`~/.gemini/config/hooks.json`, ADR-0066).
pub fn ag_hooks(hwnd: HWND, install: bool) {
    install_hooks(hwnd, HookTarget::Antigravity, install);
}
