# LowMonitor
Very low-overhead resource monitoring, logging and intervention tool for Windows (Rust, `x86_64-pc-windows-msvc`), with a desktop UI, taskbar meters, Claude usage tracking and a phone companion ([LowDeck](https://github.com/kalkanozgur/lowdeck)).
Spec: [docs/spesifikasyon.md](docs/spesifikasyon.md) (Turkish, single source of truth)

Türkçe: [README.tr.md](README.tr.md)

| Field | Value |
|---|---|
| Status | Prototype: M0/M3 done, M1–M6 code largely done; final acceptance soak pending |
| Modules | software (Rust workspace) |
| Started | 2026-11-14 |
| Budget | CPU < 0.05 % total, Private WS / Bytes < 3 MB (24 h) |

## Components
| Process / crate | Role |
|---|---|
| `lowmon-svc` | Windows service (SYSTEM): CPU / RAM / disk / network / Top-N collector, encrypted + hash-chained log, retention, alarms, named pipe `\\.\pipe\LowMonitor` |
| `lowmon-tray` | User session: tray icon, taskbar meters, Claude usage, phone server (`lowmon-deck`), sensor thread |
| `lowmon-ui` | Desktop UI (Slint): Live, Events, History, Processes, AI, Settings; data from the tray over loopback |
| `lowmon-net` | Optional LAN HTTP / WebSocket API (`/v1/info`, live JSON), token auth |
| `lowmon-deck` | Phone / UI server inside the tray: TCP 47810 + UDP 47811 discovery, audio / media / lock / power (sleep, shut down, restart), processes, history, AI report |
| `lowmon-taskbar` | Two-block meter embedded in the taskbar (system grid + AI), per monitor |
| `lowmon-ai` | Claude subscription usage (5 h session + week), OAuth / sessionKey, CSV history, Claude Code activity |
| `lowmon-sensors` | GPU % / °C (D3DKMT), disk °C, CPU °C (ACPI thermal zone; HWiNFO shared memory when the board has none) |
| `lowmon-core`, `lowmon-proto` | Record format, crypto, config; pipe protocol and metric types |
| `tools/lwm-dump`, `tools/lowmon-hook` | Log export / inspection; Claude Code hook command |
| `tools/lowmon-launch` | `LowMonitor.exe` Start menu launcher: opens the tray if it is not running (or replaces a hung one), otherwise the UI; `lowmon-net` if LAN is on; app icon in `assets/` |

## Features
- Windows 11 style desktop UI (system theme and accent colour); the tray menu settings are also on its Settings page; mouse wheel moves through the menu; `Ctrl+1…6` tabs, `Ctrl+F` search, `Esc` back; window size and last tab are remembered
- AI token spend: today, this week, rate over the last hour; chart per model
- Live and historical graphs (CPU, RAM, disk, network, GPU, temperatures), Top-N processes, process kill
- Alarm rules → events, tray balloons, phone alarm band; optional UAC / firewall prompt alarms (`[events] uac = true`, ETW, notification only); tray temperature alarms (`Temp.CPU/GPU/Disk`) from `taskbar.toml` thresholds
- Taskbar: system grid (CPU / GPU / MEM / ↑, °C / ↓) and Claude usage meter; each can be toggled from the tray menu
- AI usage on the taskbar: Claude, and Codex from its local session file (no token, no network); window length decides `S` (≤ 12 h) or `W` (≥ 1 day); side-by-side or rotating view and providers from the tray menu (`taskbar.toml` `[ai]`); Gemini is not supported yet
- Update from GitHub: the tray checks at startup and every 24 hours (announces only new MAJOR.MINOR releases such as v1.5 or v1.6; patch releases appear via the manual "Check for updates"; can be turned off), Update > Update from GitHub downloads, verifies the SHA-256 and starts setup after you confirm
- Privacy/network switches in the tray menu (alarm balloons, phone server on the local network, update check); the installer asks plain questions on a fresh install (profiles: Basic, Claude user, With phone, Full); notifications and update check are off by default
- Claude Code activity bubble over the AI meter (hooks installed from the tray menu)
- Claude Code activity bubble: project, safe summary (Bash description, file name), `Claude.Input` alarm when Claude waits for you; click the bubble when Claude is waiting, done or failed (or the AI meter while it shows; clicks pass through while working) to bring that session's window forward; `[ai] bubble_pt` sets its font size
- Claude state colours on the taskbar logo (working: yellow/white blink, waiting: orange, error: red, done: green); done/error bubbles fade after 30 s; clicking the AI meter opens the session (Claude desktop: `claude://code/continue`)
- Customisable system meter: tray > Indicators > System meter cells (CPU/GPU usage and °C, memory, disk °C, network ↑/↓) and Size (8 / 9 / 10.5 / 12 pt); stored in `taskbar.toml` (`[sys] show_*`, `font_pt`)
- Two Claude accounts: the meter follows the account of the session you last typed in. Sign in the second account once with `$env:CLAUDE_CONFIG_DIR = "$env:USERPROFILE\.claude-work"; claude` → `/login`
- All Claude accounts at once (optional, Settings ▸ AI usage): one taskbar block per account with a letter badge; the bubble rises from the working account's block; the Claude tab filters token spend by account, and accounts can be renamed
- Live tab: token rate, today's total and estimated time to the usage limit
- Phone (LowDeck): discovery, auto-reconnect when the PC IP changes, screen blackout that wakes on alarms; sleep / shut down / restart the PC (10 s cancellable countdown, no UAC; `deck.toml` `power = false` turns it off)
- Tray follows IP changes (DHCP) and re-binds the phone listener automatically
- English / Turkish UI (`ai.toml` `language`)

## Folder structure
```
lowmonitor/
├─ Cargo.toml              # workspace, shared dependency versions
├─ crates/                 # lowmon-core, -proto, -svc, -tray, -ui, -net, -deck, -taskbar, -ai, -sensors
├─ tools/                  # lwm-dump, lowmon-hook
├─ scripts/                # install.ps1, soak.ps1
├─ .githooks/pre-push      # local quality gate
├─ .github/workflows/      # release build on v* tags only
└─ docs/
   ├─ spesifikasyon.md     # single source of truth
   ├─ gereksinimler.md
   ├─ devlog/YYYY-MM.md
   ├─ kararlar/ADR-*.md    # decisions (latest: ADR-0035)
   ├─ olcumler/            # performance measurements
   └─ referans/
```

## Quick start
Build (repo root):
```powershell
cargo build --release --workspace
cargo build --profile release-ui -p lowmon-ui
```
Install / update from an **administrator PowerShell** (copies to `C:\Program Files\LowMonitor`, installs the service, firewall rules, tray autostart; data in `%ProgramData%\LowMonitor` is kept):
```powershell
pwsh -File scripts\install.ps1 -Src target\release -UiSrc target\release-ui
```
Install: download `LowMonitor-Setup-<version>.exe` from GitHub Releases (pick a profile and answer a few questions; the component list is under Advanced; parts you leave out are greyed out in the app). Developer path: `scripts\install.ps1`.

User settings: `%APPDATA%\LowMonitor\` (`deck.toml`, `taskbar.toml`, `ai.toml`, `net.toml`); service settings: `%ProgramData%\LowMonitor\config.toml`.

## Development flow
| Stage | Where | What |
|---|---|---|
| Build + test | Local | `cargo build`, `cargo test --workspace` |
| Before push | Local hook | `fmt --check` + `clippy -D warnings` + `test` |
| Change | GitHub | branch → PR → squash merge (ADR-0021); no direct push to main |
| Release | GitHub Actions | `git tag vX.Y.Z && git push --tags` → release build, exes attached to the GitHub Release |

Enable the hook once after cloning:
```powershell
git config core.hooksPath .githooks
```

## AI agent handoff
See `HANDOFF.md` for current state and next steps. Rules live in `CLAUDE.md`.

## License
MIT or Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)).

`lowmon-ui` is built with [Slint](https://slint.dev) ([Royalty-free 2.0](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md) license; attribution required):

<a href="https://slint.dev"><img alt="Made with Slint" src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg" height="60"></a>
