//! Claude Code / Antigravity hook'larını kurma, kaldırma, yenileme (ADR-0034, ADR-0066).
use super::*;

#[derive(Clone, Copy)]
enum HookTarget {
    Claude,
    Antigravity,
    Codex,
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
            HookTarget::Codex => {
                lowmon_ai::hooks::codex_install(&text, &lowmon_ai::hooks::codex_command(&exe))?
            }
        }
    } else {
        let res = match target {
            HookTarget::Claude | HookTarget::Codex => lowmon_ai::hooks::uninstall(&text)?,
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
    // Sembolik bağ (dotfiles deposu) düz dosyayla değişmesin: hedefi yazılır
    let real = path.is_symlink().then(|| std::fs::canonicalize(path).ok());
    let target = real.flatten().unwrap_or_else(|| path.into());
    lowmon_ai::win::write_atomic(&target, out.as_bytes()).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Hedefin ayar dosyaları; Claude'da ek girişler (`~/.claude-<ad>`) de.
fn files(target: HookTarget, installing: bool) -> Vec<std::path::PathBuf> {
    match target {
        HookTarget::Claude => lowmon_ai::settings_files(installing),
        HookTarget::Antigravity => vec![lowmon_ai::hooks::ag_config_path()],
        HookTarget::Codex => vec![lowmon_ai::hooks::codex_config_path()],
    }
}

/// Claude hook'u herhangi bir girişte kurulu mu (menü ve arayüzde "kaldır" açık).
pub(super) fn claude_hooks_on() -> bool {
    files(HookTarget::Claude, false)
        .iter()
        .any(|p| std::fs::read_to_string(p).is_ok_and(|t| lowmon_ai::hooks::installed(&t)))
}

/// Açılışta: hook'lar kuruluysa ama eskiyse (ADR-0051 / ADR-0066 / ADR-0074) kendi girdilerimizi yeniler, sessiz.
/// Girdimiz olmayan dosyaya dokunulmaz.
pub(super) fn upgrade_hooks() {
    for (target, outdated) in [
        (
            HookTarget::Claude,
            lowmon_ai::hooks::outdated as fn(&str) -> bool,
        ),
        (
            HookTarget::Antigravity,
            lowmon_ai::hooks::ag_outdated as fn(&str) -> bool,
        ),
    ] {
        for path in files(target, false) {
            match write_hooks(target, &path, true, outdated) {
                Ok(true) => log(&format!("hook güncellendi: {}", path.display())),
                Ok(false) => {}
                Err(e) => log(&format!("hook güncellenemedi: {}: {e}", path.display())),
            }
        }
    }
}

/// Dosyaların hepsine yazar (biri olmazsa sıradakine geçer): değişen dosya var mı, ilk hata.
fn write_all(target: HookTarget, install: bool) -> (bool, Option<(std::path::PathBuf, String)>) {
    let (mut changed, mut err) = (false, None);
    for path in files(target, install) {
        match write_hooks(target, &path, install, |_| true) {
            Ok(true) => {
                changed = true;
                log(&format!(
                    "hook {}: {}",
                    if install { "kuruldu" } else { "kaldırıldı" },
                    path.display()
                ));
            }
            Ok(false) => {}
            Err(e) => {
                log(&format!("hook ayarı yazılamadı: {}: {e}", path.display()));
                err.get_or_insert((path, e));
            }
        }
    }
    (changed, err)
}

/// `--hooks off` (kaldırma programı): silinen exe'yi çağıran girdi kalmasın; pencere açmaz.
pub fn remove_hooks() -> bool {
    [
        HookTarget::Claude,
        HookTarget::Antigravity,
        HookTarget::Codex,
    ]
    .map(|t| write_all(t, false).1.is_none())
    .iter()
    .all(|ok| *ok)
}

fn install_hooks(hwnd: HWND, target: HookTarget, install: bool) {
    let (changed, err) = write_all(target, install);
    let name = match target {
        HookTarget::Claude => "Claude Code",
        HookTarget::Antigravity => "Antigravity",
        HookTarget::Codex => "Codex",
    };
    match err {
        None => {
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
                (HookTarget::Codex, true, _) => tr(
                    "Codex hook'ları kuruldu. Codex yeni hook'ları onaylanana kadar çalıştırmaz: Codex'te Settings > Hooks (CLI: /hooks) içinden lowmon-hook girdilerine güven verin.",
                    "Codex hooks installed. Codex skips new hooks until trusted: review the lowmon-hook entries in Codex under Settings > Hooks (CLI: /hooks).",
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
        Some((path, e)) => {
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

/// Codex hook'larını kur / kaldır (`~/.codex/hooks.json`, ADR-0079).
pub fn codex_hooks(hwnd: HWND, install: bool) {
    install_hooks(hwnd, HookTarget::Codex, install);
}

/// Antigravity hook'larını kur / kaldır (`~/.gemini/config/hooks.json`, ADR-0066).
pub fn ag_hooks(hwnd: HWND, install: bool) {
    install_hooks(hwnd, HookTarget::Antigravity, install);
}
