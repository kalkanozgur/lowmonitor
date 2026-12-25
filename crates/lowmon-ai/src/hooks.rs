//! Claude Code hook kurulumu (ADR-0034 Parça 4): `~/.claude/settings.json`'a `lowmon-hook`
//! girdilerini ekler / siler. Yalnız komutu `lowmon-hook.exe` olan işleyicilere dokunulur;
//! kullanıcının diğer ayarları ve anahtar sırası korunur (`serde_json` `preserve_order`).
use serde_json::{Map, Value, json};

/// Kurulan olaylar; `Notification` yalnız izin / boşta / soru istemleri (`auth_success` vb. değil).
/// `Interrupt` (Esc, izin reddi) Claude Code ≥ 2.1.335; eskisi yalnız o girdiyi atlar (ADR-0074).
const EVENTS: [(&str, Option<&str>); 9] = [
    ("UserPromptSubmit", None),
    ("PreToolUse", None),
    ("PostToolUse", None),
    ("PostToolUseFailure", None),
    (
        "Notification",
        Some("permission_prompt|idle_prompt|elicitation_dialog"),
    ),
    ("Stop", None),
    ("StopFailure", None),
    ("Interrupt", None),
    ("SessionEnd", None),
];

const EXE: &str = "lowmon-hook.exe";

/// Hook komutu: ileri eğik çizgili, tırnaksız yol. `args` ile birlikte exe doğrudan başlar; kabuk biçiminde
/// Claude Code olay başına iki `bash.exe` açıyordu (~35 ms CPU, ADR-0074).
pub fn command(exe: &std::path::Path) -> String {
    exe.to_string_lossy().replace('\\', "/")
}

fn ours(h: &Value) -> bool {
    h.get("command")
        .and_then(Value::as_str)
        .is_some_and(|c| c.to_ascii_lowercase().contains(EXE))
}

/// Boş metin `{}` sayılır; kök nesne değilse ya da JSON geçersizse dokunulmaz.
fn parse(text: &str) -> Result<Map<String, Value>, String> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str(text).map_err(|e| e.to_string())? {
        Value::Object(m) => Ok(m),
        _ => Err("kök JSON nesnesi değil".into()),
    }
}

fn to_text(root: &Map<String, Value>) -> String {
    let mut s = serde_json::to_string_pretty(root).unwrap_or_default();
    s.push('\n');
    s
}

/// Bizim işleyicileri siler; boşalan grup / olay / `hooks` anahtarı da gider. Değişti mi döner.
fn strip(root: &mut Map<String, Value>) -> bool {
    let Some(Value::Object(hooks)) = root.get_mut("hooks") else {
        return false;
    };
    let mut changed = false;
    for groups in hooks.values_mut() {
        let Value::Array(groups) = groups else {
            continue;
        };
        for g in groups.iter_mut() {
            if let Some(Value::Array(hs)) = g.get_mut("hooks") {
                let n = hs.len();
                hs.retain(|h| !ours(h));
                changed |= hs.len() != n;
            }
        }
        groups.retain(|g| !matches!(g.get("hooks"), Some(Value::Array(hs)) if hs.is_empty()));
    }
    if changed {
        hooks.retain(|_, v| !matches!(v, Value::Array(a) if a.is_empty()));
        if hooks.is_empty() {
            root.remove("hooks");
        }
    }
    changed
}

/// Kurulu mu: herhangi bir olayda bizim işleyici var mı.
pub fn installed(text: &str) -> bool {
    let Ok(mut root) = parse(text) else {
        return false;
    };
    strip(&mut root)
}

/// Kurulu ama eski mi (ADR-0051, ADR-0074): bizim işleyici bir yerde var, `EVENTS`'ten birinde `args`'lı hâli yok.
/// Tray açılışta buna bakıp kendi girdilerini yeniler; kurulmamışsa `false` (dokunulmaz).
pub fn outdated(text: &str) -> bool {
    let Ok(root) = parse(text) else {
        return false;
    };
    let has = |ev: &str| {
        root.get("hooks")
            .and_then(|h| h.get(ev))
            .and_then(Value::as_array)
            .is_some_and(|gs| {
                gs.iter().any(|g| {
                    g.get("hooks")
                        .and_then(Value::as_array)
                        .is_some_and(|hs| hs.iter().any(|h| ours(h) && h.get("args").is_some()))
                })
            })
    };
    installed(text) && EVENTS.iter().any(|(ev, _)| !has(ev))
}

/// Eski girdilerimizi silip güncel komutla yeniden ekler (tekrar çalıştırmak güvenli).
pub fn install(text: &str, cmd: &str) -> Result<String, String> {
    let mut root = parse(text)?;
    strip(&mut root);
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(hooks) = hooks else {
        return Err("\"hooks\" nesne değil".into());
    };
    for (ev, matcher) in EVENTS {
        let groups = hooks.entry(ev).or_insert_with(|| json!([]));
        let Value::Array(groups) = groups else {
            return Err(format!("\"hooks.{ev}\" dizi değil"));
        };
        let h = json!({ "type": "command", "command": cmd, "args": [], "async": true });
        groups.push(match matcher {
            Some(m) => json!({ "matcher": m, "hooks": [h] }),
            None => json!({ "hooks": [h] }),
        });
    }
    Ok(to_text(&root))
}

/// Bizim girdileri siler; bizden başka bir şey yoksa `None` (dosyaya yazılmaz).
pub fn uninstall(text: &str) -> Result<Option<String>, String> {
    let mut root = parse(text)?;
    Ok(strip(&mut root).then(|| to_text(&root)))
}

// ---------------- Codex hooks.json (`~/.codex/hooks.json`, ADR-0079) ----------------

const CODEX_EVENTS: [&str; 7] = [
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PermissionRequest",
    "Stop",
    "Interrupt",
    "SessionEnd",
];

pub fn codex_config_path() -> std::path::PathBuf {
    crate::codex::home_dir().join("hooks.json")
}

/// Codex `args` tanımıyor ve komutu kullanıcının kabuğunda (PowerShell ya da cmd) çalıştırır:
/// PowerShell tırnakla başlayan komutu ayrıştıramaz. Boşluksuz yol tırnaksız yazılır; diğeri `cmd /c call`.
pub fn codex_command(exe: &std::path::Path) -> String {
    let p = exe.to_string_lossy();
    if p.chars()
        .all(|c| c.is_alphanumeric() || r"\:/._-~".contains(c))
    {
        format!("{p} codex")
    } else {
        format!("cmd /c call \"{p}\" codex")
    }
}

/// Claude ile aynı biçim: bizim eski girdiler silinir, başkalarınınki kalır. Kaldırma: [`uninstall`].
pub fn codex_install(text: &str, cmd: &str) -> Result<String, String> {
    let mut root = parse(text)?;
    strip(&mut root);
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(hooks) = hooks else {
        return Err("\"hooks\" nesne değil".into());
    };
    for ev in CODEX_EVENTS {
        let Value::Array(groups) = hooks.entry(ev).or_insert_with(|| json!([])) else {
            return Err(format!("\"hooks.{ev}\" dizi değil"));
        };
        // `SessionEnd` her zaman eşzamanlı
        let h = json!({ "type": "command", "command": cmd, "async": ev != "SessionEnd" });
        groups.push(json!({ "hooks": [h] }));
    }
    Ok(to_text(&root))
}

// ---------------- OpenCode eklentisi (`~/.config/opencode/plugins/lowmon.js`, ADR-0081) ----------------

pub fn oc_plugin_path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
        .join(".config")
        .join("opencode")
        .join("plugins")
        .join("lowmon.js")
}

/// Eklenti metni: oturum meşgul / boşta / izin / hata olaylarını `lowmon-hook.exe opencode`'a yollar.
/// Alt oturumlar (`parentID`) sayılmaz. `spawnSync`: `opencode run` boşta olayından hemen sonra kapanır.
pub fn oc_plugin(exe: &std::path::Path) -> String {
    let exe = Value::from(command(exe)).to_string();
    include_str!("opencode-plugin.js").replace("\"__EXE__\"", &exe)
}

// ---------------- Antigravity hooks.json (`~/.gemini/config/hooks.json`, ADR-0066) ----------------

const AG_NAME: &str = "lowmonitor";
const AG_FLAT_EVENTS: [&str; 2] = ["PreInvocation", "Stop"];
const AG_TOOL_EVENTS: [&str; 2] = ["PreToolUse", "PostToolUse"];
const AG_PRE_TOOL_MATCHER: &str = "ask_question";

/// Antigravity `hooks.json` yolu: `%USERPROFILE%\.gemini\config\hooks.json`.
pub fn ag_config_path() -> std::path::PathBuf {
    let base = std::env::var_os("GEMINI_CLI_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
                .join(".gemini")
        });
    base.join("config").join("hooks.json")
}

/// Windows `cmd /c` ile çalışan tırnaklı komut yolu.
pub fn ag_command(exe: &std::path::Path) -> String {
    format!("\"{}\"", exe.to_string_lossy())
}

fn ag_has_event(entry: &Map<String, Value>, ev: &str, grouped: bool) -> bool {
    let Some(Value::Array(arr)) = entry.get(ev) else {
        return false;
    };
    if grouped {
        arr.iter().any(|g| {
            g.get("hooks")
                .and_then(Value::as_array)
                .is_some_and(|hs| hs.iter().any(ours))
        })
    } else {
        arr.iter().any(ours)
    }
}

/// Antigravity `hooks.json` içinde `lowmon-hook.exe` kurulu mu?
pub fn ag_installed(text: &str) -> bool {
    let Ok(root) = parse(text) else {
        return false;
    };
    let Some(Value::Object(entry)) = root.get(AG_NAME) else {
        return false;
    };
    AG_FLAT_EVENTS
        .iter()
        .any(|ev| ag_has_event(entry, ev, false))
        || AG_TOOL_EVENTS
            .iter()
            .any(|ev| ag_has_event(entry, ev, true))
}

fn ag_pre_tool_current(entry: &Map<String, Value>) -> bool {
    let Some(Value::Array(arr)) = entry.get("PreToolUse") else {
        return false;
    };
    let mut has_match = false;
    for g in arr {
        let has_ours = g
            .get("hooks")
            .and_then(Value::as_array)
            .is_some_and(|hs| hs.iter().any(ours));
        if has_ours {
            if g.get("matcher").and_then(Value::as_str) != Some(AG_PRE_TOOL_MATCHER) {
                return false;
            }
            has_match = true;
        }
    }
    has_match
}

/// Kurulu ama olay listesi veya `PreToolUse` matcher'ı eski ise `true` (açılışta sessiz yenileme).
pub fn ag_outdated(text: &str) -> bool {
    let Ok(root) = parse(text) else {
        return false;
    };
    let Some(Value::Object(entry)) = root.get(AG_NAME) else {
        return false;
    };
    ag_installed(text)
        && (!AG_FLAT_EVENTS
            .iter()
            .all(|ev| ag_has_event(entry, ev, false))
            || !AG_TOOL_EVENTS
                .iter()
                .all(|ev| ag_has_event(entry, ev, true))
            || !ag_pre_tool_current(entry))
}

/// Diğer hook adlarına dokunmadan `"lowmonitor"` girdisini yazar.
pub fn ag_install(text: &str, cmd: &str) -> Result<String, String> {
    let mut root = parse(text)?;
    let h = json!({ "type": "command", "command": cmd, "timeout": 5 });
    root.insert(
        AG_NAME.into(),
        json!({
            "PreInvocation": [h],
            "PreToolUse": [{ "matcher": AG_PRE_TOOL_MATCHER, "hooks": [h] }],
            "PostToolUse": [{ "matcher": "*", "hooks": [h] }],
            "Stop": [h],
        }),
    );
    Ok(to_text(&root))
}

/// `"lowmonitor"` girdisini siler; zaten yoksa `None`.
pub fn ag_uninstall(text: &str) -> Result<Option<String>, String> {
    let mut root = parse(text)?;
    let is_ours = matches!(root.get(AG_NAME), Some(Value::Object(_))) && ag_installed(text);
    if !is_ours {
        return Ok(None);
    }
    root.remove(AG_NAME);
    Ok(Some(to_text(&root)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: &str = "C:/Program Files/LowMonitor/lowmon-hook.exe";

    #[test]
    fn codex_install_keeps_others_and_uninstalls() {
        let src = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"orca.cmd"}]}]}}"#;
        let cmd = codex_command(std::path::Path::new(r"C:\x\lowmon-hook.exe"));
        let once = codex_install(src, &cmd).unwrap();
        assert_eq!(codex_install(&once, &cmd).unwrap(), once);
        assert!(once.contains("orca.cmd") && installed(&once));
        let off = uninstall(&once).unwrap().unwrap();
        assert!(off.contains("orca.cmd") && !installed(&off));
    }

    #[test]
    fn codex_command_never_starts_with_a_quote() {
        let cmd = |p| codex_command(std::path::Path::new(p));
        assert_eq!(cmd(r"C:\x\lowmon-hook.exe"), r"C:\x\lowmon-hook.exe codex");
        assert_eq!(
            cmd(r"C:\Program Files\LowMonitor\lowmon-hook.exe"),
            r#"cmd /c call "C:\Program Files\LowMonitor\lowmon-hook.exe" codex"#
        );
    }

    #[test]
    fn oc_plugin_quotes_exe_path() {
        let js = oc_plugin(std::path::Path::new(
            r"C:\Program Files\LowMonitor\lowmon-hook.exe",
        ));
        assert!(js.contains(&format!("const EXE = \"{CMD}\"")));
    }

    #[test]
    fn command_uses_forward_slashes() {
        let p = std::path::Path::new(r"C:\Program Files\LowMonitor\lowmon-hook.exe");
        assert_eq!(command(p), CMD);
    }

    #[test]
    fn install_keeps_user_settings_and_order() {
        let src = r#"{
  "model": "opus",
  "hooks": {
    "Stop": [{ "hooks": [{ "type": "command", "command": "say done" }] }]
  },
  "env": { "A": "1" }
}"#;
        let out = install(src, CMD).unwrap();
        assert!(installed(&out));
        // kullanıcı anahtarları ve sırası yerinde
        let keys: Vec<_> = parse(&out).unwrap().keys().cloned().collect();
        assert_eq!(keys, ["model", "hooks", "env"]);
        let v: Value = serde_json::from_str(&out).unwrap();
        let stop = v["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2);
        assert_eq!(stop[0]["hooks"][0]["command"], "say done");
        assert_eq!(stop[1]["hooks"][0]["async"], true);
        assert_eq!(stop[1]["hooks"][0]["args"], json!([]));
        assert_eq!(
            v["hooks"]["Notification"][0]["matcher"],
            "permission_prompt|idle_prompt|elicitation_dialog"
        );
        assert_eq!(v["hooks"].as_object().unwrap().len(), 9);
        assert!(!outdated(&out));
    }

    #[test]
    fn outdated_only_when_ours_and_missing() {
        assert!(!outdated(""));
        assert!(!outdated(
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"say"}]}]}}"#
        ));
        // eski sürümün kurulumu: StopFailure yok
        let old = format!(
            r#"{{"hooks":{{"Stop":[{{"hooks":[{{"type":"command","command":{}}}]}}]}}}}"#,
            serde_json::to_string(CMD).unwrap()
        );
        assert!(outdated(&old));
        let new = install(&old, CMD).unwrap();
        assert!(!outdated(&new));
        // bütün olaylar var ama kabuk biçiminde (`args` yok)
        let mut shell: Value = serde_json::from_str(&new).unwrap();
        for groups in shell["hooks"].as_object_mut().unwrap().values_mut() {
            let h = groups[0]["hooks"][0].as_object_mut().unwrap();
            h.remove("args");
            h["command"] = format!("\"{CMD}\"").into();
        }
        assert!(outdated(&shell.to_string()));
        assert_eq!(install(&shell.to_string(), CMD).unwrap(), new);
    }

    #[test]
    fn install_is_idempotent() {
        let once = install("", CMD).unwrap();
        assert_eq!(install(&once, CMD).unwrap(), once);
    }

    #[test]
    fn uninstall_restores() {
        let src = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"say done"}]}]}}"#;
        let out = uninstall(&install(src, CMD).unwrap()).unwrap().unwrap();
        assert!(!installed(&out));
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v, serde_json::from_str::<Value>(src).unwrap());
        // yalnız bizimkiler varsa `hooks` anahtarı da gider
        let out = uninstall(&install("{\"x\":1}", CMD).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&out).unwrap(),
            json!({"x": 1})
        );
        // bizden bir şey yoksa yazılmaz
        assert_eq!(uninstall(src).unwrap(), None);
    }

    #[test]
    fn invalid_is_untouched() {
        assert!(install("{ bozuk", CMD).is_err());
        assert!(install("[]", CMD).is_err());
        assert!(install(r#"{"hooks":[]}"#, CMD).is_err());
        assert!(uninstall("{ bozuk").is_err());
        assert!(!installed("{ bozuk"));
    }

    #[test]
    fn ag_install_preserves_other_hooks_and_uninstalls() {
        let src = r#"{
  "lint-checker": {
    "PostToolUse": [{ "matcher": "run_command", "hooks": [{ "type": "command", "command": "lint.cmd" }] }]
  }
}"#;
        let cmd = ag_command(std::path::Path::new(
            r"C:\Program Files\LowMonitor\lowmon-hook.exe",
        ));
        let out = ag_install(src, &cmd).unwrap();
        assert!(ag_installed(&out));
        assert!(!ag_outdated(&out));
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(
            v["lint-checker"]["PostToolUse"][0]["matcher"],
            "run_command"
        );
        assert_eq!(v["lowmonitor"]["PreToolUse"][0]["matcher"], "ask_question");
        assert_eq!(v["lowmonitor"]["PostToolUse"][0]["matcher"], "*");
        assert_eq!(v["lowmonitor"]["Stop"][0]["timeout"], 5);
        // Tekrar kurulum idempotent
        assert_eq!(ag_install(&out, &cmd).unwrap(), out);
        let back = ag_uninstall(&out).unwrap().unwrap();
        assert!(!ag_installed(&back));
        assert_eq!(
            serde_json::from_str::<Value>(&back).unwrap(),
            serde_json::from_str::<Value>(src).unwrap()
        );
        assert_eq!(ag_uninstall(src).unwrap(), None);
    }

    #[test]
    fn ag_outdated_detects_missing_event() {
        let partial = r#"{"lowmonitor":{"Stop":[{"type":"command","command":"\"C:\\x\\lowmon-hook.exe\""}]}}"#;
        assert!(ag_installed(partial));
        assert!(ag_outdated(partial));
        assert!(!ag_outdated(""));
    }

    #[test]
    fn ag_outdated_detects_wildcard_pre_tool() {
        let cmd =
            serde_json::to_string(r#""C:\Program Files\LowMonitor\lowmon-hook.exe""#).unwrap();
        let old = format!(
            r#"{{
  "lowmonitor": {{
    "PreInvocation": [{{ "type": "command", "command": {cmd}, "timeout": 5 }}],
    "PreToolUse": [{{ "matcher": "*", "hooks": [{{ "type": "command", "command": {cmd}, "timeout": 5 }}] }}],
    "PostToolUse": [{{ "matcher": "*", "hooks": [{{ "type": "command", "command": {cmd}, "timeout": 5 }}] }}],
    "Stop": [{{ "type": "command", "command": {cmd}, "timeout": 5 }}]
  }}
}}"#
        );
        assert!(ag_installed(&old));
        assert!(ag_outdated(&old));
        let upgraded =
            ag_install(&old, r#""C:\Program Files\LowMonitor\lowmon-hook.exe""#).unwrap();
        assert!(!ag_outdated(&upgraded));
    }
}
