//! Claude Code / Antigravity hook'larını kurma, kaldırma, yenileme (ADR-0034, ADR-0066).
use super::*;

#[derive(Clone, Copy)]
enum HookTarget {
    Claude,
    Antigravity,
    Codex,
    OpenCode,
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
    // Eklenti dosyası bütünüyle bizim: yazılır / silinir, birleştirme ve yedek yok
    if matches!(target, HookTarget::OpenCode) {
        let old = std::fs::read_to_string(path).unwrap_or_default();
        if !when(&old) {
            return Ok(false);
        }
        if !install {
            return match std::fs::remove_file(path) {
                Ok(()) => Ok(true),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(e) => Err(e.to_string()),
            };
        }
        let new = lowmon_ai::hooks::oc_plugin(&hook_exe()?);
        if new == old {
            return Ok(false);
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        lowmon_ai::win::write_atomic(path, new.as_bytes()).map_err(|e| e.to_string())?;
        return Ok(true);
    }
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
            HookTarget::OpenCode => return Ok(false),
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
            HookTarget::OpenCode => None,
        };
        match res {
            Some(t) => t,
            None => return Ok(false),
        }
    };
    if out == text {
        return Ok(false);
    }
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
        HookTarget::OpenCode => vec![lowmon_ai::hooks::oc_plugin_path()],
    }
}

/// Claude hook'u herhangi bir girişte kurulu mu (menü ve arayüzde "kaldır" açık).
pub(super) fn claude_hooks_on() -> bool {
    files(HookTarget::Claude, false)
        .iter()
        .any(|p| std::fs::read_to_string(p).is_ok_and(|t| lowmon_ai::hooks::installed(&t)))
}

/// Otomatik kurulum durumu (ADR-0080): 1. satır son kurulum yapan exe'nin damgası, 2. satır kullanıcının
/// menüden kaldırdıkları (virgüllü sağlayıcı anahtarı).
fn state_path() -> std::path::PathBuf {
    lowmon_ai::data_dir().join("hooks.tsv")
}

pub(super) fn parse_state(text: &str) -> (String, Vec<String>) {
    let mut l = text.lines();
    let marker = l.next().unwrap_or_default().to_owned();
    let off = l.next().unwrap_or_default().split(',');
    (
        marker,
        off.filter(|s| !s.is_empty()).map(str::to_owned).collect(),
    )
}

fn state() -> (String, Vec<String>) {
    parse_state(&std::fs::read_to_string(state_path()).unwrap_or_default())
}

fn save_state(marker: &str, off: &[String]) {
    let _ = std::fs::create_dir_all(lowmon_ai::data_dir());
    let text = format!("{marker}\n{}\n", off.join(","));
    if let Err(e) = lowmon_ai::win::write_atomic(&state_path(), text.as_bytes()) {
        log(&format!("hooks.tsv yazılamadı: {e}"));
    }
}

/// Exe yolu + değişme zamanı: kurulum, güncelleme ve dev/kurulu geçişi yeni damga verir.
fn marker() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let t = exe.metadata().ok()?.modified().ok()?;
    let secs = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{secs} {}", exe.display()))
}

fn target_of(p: Provider) -> HookTarget {
    match p {
        Provider::Claude => HookTarget::Claude,
        Provider::Gemini => HookTarget::Antigravity,
        Provider::Codex => HookTarget::Codex,
        Provider::OpenCode => HookTarget::OpenCode,
    }
}

/// Ajan bu kullanıcıda var mı: olmayan ajan için ayar klasörü yaratılmaz.
fn present(target: HookTarget) -> bool {
    let dir = |p: std::path::PathBuf, up: usize| p.ancestors().nth(up).is_some_and(|d| d.is_dir());
    match target {
        HookTarget::Claude => files(target, false).into_iter().any(|p| dir(p, 1)),
        HookTarget::Antigravity => dir(lowmon_ai::hooks::ag_config_path(), 2),
        HookTarget::Codex => dir(lowmon_ai::hooks::codex_config_path(), 1),
        HookTarget::OpenCode => dir(lowmon_ai::hooks::oc_plugin_path(), 2),
    }
}

/// Seçili (gösterilen, kaldırılmamış, kurulu) sağlayıcıların hook'larını yazar.
fn install_selected(providers: &[Provider], off: &[String]) {
    let mut codex = false;
    for &p in providers {
        let target = target_of(p);
        if off.iter().any(|k| k == p.key()) || !present(target) {
            continue;
        }
        let (changed, _) = write_all(target, true);
        codex |= changed && p == Provider::Codex;
    }
    // Codex yeni / değişen hook'u kullanıcı güvenene kadar atlar; onayı biz veremeyiz
    if codex {
        *crate::BALLOON.lock().unwrap_or_else(|e| e.into_inner()) = Some((
            true,
            tr(
                "Codex hook'ları kuruldu: Codex'te Settings > Hooks içinden onaylayın.",
                "Codex hooks installed: trust them in Codex under Settings > Hooks.",
            )
            .into(),
        ));
    }
}

/// Açılışta (ADR-0080): yeni kurulan / güncellenen exe'nin ilk açılışında seçili hook'lar kurulur; sonraki
/// açılışlarda yalnız kurulu ama eskiler yenilenir (ADR-0074).
pub(super) fn sync_hooks(providers: &[Provider]) {
    let (old, off) = state();
    if let Some(now) = marker()
        && now != old
        && crate::autostart::installed("Claude")
    {
        // OpenCode barda seçilen bir sağlayıcı değil: ajan varsa kurulur
        let all: Vec<Provider> = providers
            .iter()
            .copied()
            .chain([Provider::OpenCode])
            .collect();
        install_selected(&all, &off);
        save_state(&now, &off);
        return;
    }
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

/// Sağlayıcı menüden açılınca hook'u da kurulur (daha önce kaldırılmadıysa).
pub(super) fn provider_added(p: Provider) {
    install_selected(&[p], &state().1);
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
        HookTarget::OpenCode,
    ]
    .map(|t| write_all(t, false).1.is_none())
    .iter()
    .all(|ok| *ok)
}

fn install_hooks(hwnd: HWND, target: HookTarget, install: bool) {
    let (changed, err) = write_all(target, install);
    // Menüden kaldırılan otomatik kurulmaz; yeniden işaretlenince listeden çıkar
    let key = Provider::ALL
        .into_iter()
        .chain([Provider::OpenCode])
        .find(|&p| target_of(p) as u8 == target as u8)
        .map_or("", Provider::key);
    let (m, mut off) = state();
    off.retain(|k| k != key);
    if !install {
        off.push(key.into());
    }
    save_state(&m, &off);
    let name = match target {
        HookTarget::Claude => "Claude Code",
        HookTarget::Antigravity => "Antigravity",
        HookTarget::Codex => "Codex",
        HookTarget::OpenCode => "OpenCode",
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
                (HookTarget::OpenCode, true, _) => tr(
                    "OpenCode eklentisi kuruldu. Yeni OpenCode oturumlarında etkin olur.",
                    "OpenCode plugin installed. Active in new OpenCode sessions.",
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

/// OpenCode eklentisini kur / kaldır (ADR-0081).
pub fn oc_hooks(hwnd: HWND, install: bool) {
    install_hooks(hwnd, HookTarget::OpenCode, install);
}

/// Antigravity hook'larını kur / kaldır (`~/.gemini/config/hooks.json`, ADR-0066).
pub fn ag_hooks(hwnd: HWND, install: bool) {
    install_hooks(hwnd, HookTarget::Antigravity, install);
}
