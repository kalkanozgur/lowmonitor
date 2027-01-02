# LowMonitor
Very low-overhead resource monitoring, logging and intervention tool for Windows (Rust, `x86_64-pc-windows-msvc`), with a desktop UI, taskbar meters, AI usage tracking (Claude, Codex, Antigravity, OpenCode) and a phone companion ([LowDeck](https://github.com/kalkanozgur/lowdeck)).
Spec: [docs/spesifikasyon.md](docs/spesifikasyon.md) (Turkish, single source of truth) · Code map: [docs/referans/repo-haritasi.md](docs/referans/repo-haritasi.md) (Turkish)

Türkçe: [README.tr.md](README.tr.md)

| Field | Value |
|---|---|
| Status | Released: **v1.8.0** (2026-12-28), in daily use. This page describes `main`; what is not in a release yet is under Unreleased in the [CHANGELOG](CHANGELOG.md) and in the dev build |
| Modules | software (Rust workspace) + Inno Setup installer |
| Started | 2026-11-14 |
| Budget | CPU < 0.05 % total, Private WS / Bytes < 3 MB (24 h) |

## Install
1. Download `LowMonitor-Setup-<version>.exe` from [GitHub Releases](https://github.com/kalkanozgur/lowmonitor/releases/latest).
2. Pick a profile (Basic, Claude user, With phone, Full) and answer a few plain questions; the component list is under Advanced. Parts you leave out are greyed out in the app.
3. Later updates: Settings ▸ Update & diagnostics ▸ "Update from GitHub…", or the tray menu when a new version was found (SHA-256 verified, starts setup after you confirm).

Dev builds: the [`dev` pre-release](https://github.com/kalkanozgur/lowmonitor/releases/tag/dev) is rebuilt from `main` after every merge; the tray never offers it as an update. Each pull request gets its own setup, `lowmonitor-pr<number>-<author>`, under Artifacts on its `dev` run.

User settings: `%APPDATA%\LowMonitor\` (`tray.toml`, `taskbar.toml`, `ai.toml`, `deck.toml`, `lowvolume.toml`, `net.toml`); service settings: `%ProgramData%\LowMonitor\config.toml`. Most of them are also on the app's Settings page.

## Features
### Desktop UI
- Windows 11 style (system theme and accent colour); tabs: Live, History, Processes, AI, Settings; events behind the bell at the top right. The AI tab is one dashboard for Claude, Codex, Antigravity and OpenCode: quota cards, spend over time, projects, models, a day × hour heatmap and the costliest sessions; click a chart column, project or model to filter, click a session for its details, and see on each quota bar whether you are ahead of the window (read from local files only)
- Processes: grouped table with a details panel and a two-step kill; per-process I/O and GPU next to CPU and memory, plus each process's live network speed, total bytes written and each app's network use over the last 24 hours, with system totals on top (including memory moved to disk, battery and CPU power); Live and History chart the discrete and integrated GPU separately
- A left click on the tray icon opens Processes (or the window, the AI dashboard, the menu, or nothing: Settings > General); a click on the taskbar system meter opens Live
- The tray icon is shown next to the clock on first run (unless you hid it) and its context menu follows the dark / light theme (undocumented Windows behaviour)
- Tray icon: four cells each for CPU (left) and RAM (right, split down the middle); white, yellow from 60%, orange from 75%, one solid red block from 90%; violet centre line while an AI agent works; hollow frames with a red cross when the service is unreachable
- Connection problems and active alarms show as short notices next to the bell, without moving the page; if the tray is closed, "Start" opens it. Live and History show placeholders until their data arrives, and keep the last graph dimmed when it stops
- `Ctrl+1…6` tabs, `Ctrl+F` search, `Esc` back; window size, last tab and the order of the History cards (drag a card by its title) are remembered
- Live and historical graphs (CPU, RAM, disk, network, GPU, temperatures); click a Live card to open it large in History
- The right-click menu is short and flat: open window, Processes, AI dashboard, the two taskbar meters, mute / dismiss alarms, update when there is one, Settings, exit. Every other setting is on the Settings page

### Taskbar
- System grid (CPU / GPU / MEM / ↑, °C / disk busy % / ↓; disk temperature can be dragged back in); cells and size are customisable (Settings ▸ Taskbar meters, `taskbar.toml` `[sys]`)
- Five-tone meter with per-core load bars; on hybrid laptops the GPU column follows the busy GPU
- AI usage meter (two short lines per provider; optional Claude Code, Antigravity and Codex activity hooks, set up automatically for the shown providers; a temporary icon while OpenCode works): Claude, Codex from its local session file (no token, no network), and Antigravity model pools from its local loopback RPC while Antigravity runs, or from `agy usage` while the Antigravity CLI runs (and once after an Antigravity `Stop` hook); when both are closed the last value stays, dimmed as it ages (ADR-0064, ADR-0065, ADR-0066, ADR-0077; Gemini CLI is not read); `S` = session window (≤ 12 h), `W` = week (≥ 1 day); a Codex window that has reset since the last local record shows `↻`; side-by-side or rotating view (`taskbar.toml` `[ai]`, per-pool toggles `antigravity_gemini` / `antigravity_claude_gpt`)
- Each meter can be toggled from the tray menu; follows the taskbar across monitors
- Mouse wheel over the taskbar changes the system volume ([lowvolume](https://github.com/kalkanozgur/lowvolume), ADR-0039; can be turned off)

### AI usage and activity
- Claude usage: 5 h session and weekly limit, colour by pace (orange warning, red critical, grey stale)
- **Several accounts:** the meter follows the account of the session you last typed in. Sign in a second account once with `$env:CLAUDE_CONFIG_DIR = "$env:USERPROFILE\.claude-work"; claude` → `/login`
- **All accounts at once** (optional, Settings ▸ AI usage ▸ "Show all Claude accounts"): one taskbar block per account with a letter badge; the bubble and the working colour show on the block of the account that is working, and the bubble carries the same letter in its corner
- **AI dashboard:** filter by provider and range (24 h / 7 d / 30 d); with Claude selected you can filter by account, and the pencil button renames an account (`ai.toml` `[account_names]`; the badge follows the new name)
- **Live tab:** token rate (tokens/min), today's total and estimated time until the session / weekly limit is reached, plus every provider's quota cards
- Activity bubble above the meter (needs the activity hooks: installed automatically for the providers you show, extra Claude sign-ins included, or by hand in Settings ▸ AI usage; Codex asks you to trust its hook once): project, safe summary (Bash/`run_command` summary, file name), a `Claude.Input` alarm when Claude waits for you
- State colours on the logo: Claude and Codex working yellow/white blink, Antigravity working 4-colour logo wave (4 redraws/s), waiting orange, error red, done green; done/error bubbles stay until clicked
- Session counters above each AI icon: working (yellow), waiting for you (orange), finished and not yet clicked (green)
- System meter layout: drag and drop (or click two) cells in Settings ▸ Taskbar meters
- Click the bubble (or the meter while it shows) when Claude is waiting, done or failed to bring that session forward (Claude desktop: `claude://code/continue`); sessions still working have their own bubble, which lets clicks through
- **Session panel:** rest the mouse on the AI block to list every open session and the three latest finished ones with state, plan step, elapsed time and subagents. Click a row to open that session
- The bubble is hidden while a full-screen app covers the monitor of its taskbar block (games, presentations, full-screen video)
- A finished Claude turn that still has background commands or agents says so (`Done · 1 in background` plus the task description)
- **Detailed bubble** (optional, Settings ▸ Taskbar meters ▸ "Detailed bubble"): while Claude thinks it still shows the plan step (`Step 2/5 · …`) and the last tool; the step types in, and a long one scrolls twice and stops; also running subagents, how long a tool has been running, and which tool waits for permission
- Animations stop when nobody has used the PC for 5 minutes (ADR-0075)
- **Bubble transparency** (Settings ▸ Taskbar meters): adjustable background; hovering the bubble while Claude works makes it see-through so you can read what is under it. Waiting, error and done bubbles stay solid

### Alarms and events
- Alarm rules → events, tray balloons, phone alarm band
- Optional UAC / firewall prompt alarms (`[events] uac = true`, ETW, notification only)
- Temperature alarms (`Temp.CPU/GPU/Disk`) from `taskbar.toml` thresholds

### Phone (LowDeck)
- Discovery, auto-reconnect when the PC IP changes (DHCP), screen blackout that wakes on alarms
- Audio, media, keyboard / mouse lock (sends the shortcut of the separate cat-lock app, which must be running); sleep, or shut down / restart the PC (these two with a 10 s cancellable countdown; no UAC; `deck.toml` `power = false` turns it off)

### Updates and privacy
- The tray checks GitHub at startup and every 24 h; only new MAJOR.MINOR releases are announced, patch releases appear when you press "Update from GitHub…"; can be turned off
- Privacy / network switches on the Settings page (alarm balloons, phone server on the LAN, update check); notifications and update check are off by default
- Diagnostics report: opens in Notepad and goes to the developer only if you confirm; no GitHub account needed, reports are not public; token lines are removed, user name, IP addresses and Claude account id masked (ADR-0076)
- English / Turkish UI (`ai.toml` `language`)

## Components
| Process / crate | Role |
|---|---|
| `lowmon-svc` | Windows service (LocalService): CPU / RAM / disk / network / Top-N collector, encrypted + hash-chained log, retention, alarms, named pipe `\\.\pipe\LowMonitor` |
| `lowmon-tray` | User session: tray icon, taskbar meters, AI usage, volume wheel, phone server (`lowmon-deck`), sensor thread |
| `lowmon-ui` | Desktop UI (Slint, charts drawn with tiny-skia); data from the tray over loopback, per-process network speed straight from the service |
| `lowmon-net` | Optional LAN HTTP / WebSocket API (`/v1/info`, live JSON), token auth |
| `lowmon-deck` | Phone / UI server inside the tray: TCP 47810 + UDP 47811 discovery, audio / media / lock / power, processes, history, AI report |
| `lowmon-taskbar` | Meter blocks embedded in the taskbar (system grid + one block per AI provider / account), per monitor |
| `lowmon-ai` | Claude usage (OAuth / sessionKey, several accounts), Codex usage, Antigravity quota, CSV history, token ledger of all four providers, activity and hook setup for Claude Code, Codex, Antigravity and OpenCode |
| `lowmon-sensors` | GPU % / °C (D3DKMT), disk % / °C, CPU power (W), CPU °C (ACPI thermal zone; when the board has none, AMD Tctl read by the service via the optional PawnIO driver, then HWiNFO shared memory). Tctl reads higher than the real die temperature on some Ryzens: +20 °C on Zen 1 X models (e.g. 1700X, 1800X), +10 °C on the 2700X |
| `lowmon-core`, `lowmon-proto` | Record format, crypto, config; pipe protocol and metric types |
| `tools/lwm-dump`, `tools/lowmon-hook` | Log export / inspection; hook command for Claude Code, Codex, Antigravity and OpenCode |
| `tools/lowmon-launch` | `LowMonitor.exe` Start menu launcher: opens the tray if it is not running (or replaces a hung one), otherwise the UI |

## Folder structure
```
lowmonitor/
├─ Cargo.toml              # workspace, shared dependency versions
├─ crates/                 # lowmon-core, -proto, -svc, -tray, -ui, -net, -deck, -taskbar, -ai, -sensors
├─ tools/                  # lwm-dump, lowmon-hook, lowmon-launch
├─ installer/              # Inno Setup script (lowmonitor.iss)
├─ infra/diag-worker/      # receives diagnostics reports (Cloudflare Worker)
├─ assets/                 # app icon
├─ scripts/                # install.ps1 (developer install), soak.ps1, make-icon.ps1
├─ .githooks/pre-push      # local quality gate
├─ .github/workflows/      # ci and dev (every PR), release, audit (weekly)
└─ docs/
   ├─ spesifikasyon.md     # single source of truth
   ├─ gereksinimler.md
   ├─ devlog/YYYY-MM-DD.md
   ├─ kararlar/ADR-*.md    # decisions (summary: spec §14)
   ├─ olcumler/            # performance measurements
   ├─ rules/               # module rules (Rust, PowerShell, research)
   ├─ destek/              # read-only diagnostics script for a remote PC
   └─ referans/            # code map (repo-haritasi.md), research and review notes
```

## Build from source
```powershell
cargo build --release --workspace
cargo build --profile release-ui -p lowmon-ui
```
Developer install / update from an **administrator PowerShell** (copies to `C:\Program Files\LowMonitor`, installs the service, firewall rules, tray autostart; data in `%ProgramData%\LowMonitor` is kept):
```powershell
pwsh -File scripts\install.ps1 -Src target\release -UiSrc target\release-ui
```

## Development flow
| Stage | Where | What |
|---|---|---|
| Build + test | Local | `cargo build`, `cargo test --workspace` |
| Before push | Local hook | `fmt --check` + `clippy -D warnings` + `test` |
| Change | GitHub | branch → PR → squash merge (ADR-0021); no direct push to main |
| PR check | GitHub Actions | `fmt`, `clippy`, `test`, `cargo-deny` (ADR-0063); must pass before merge |
| Dev build | GitHub Actions | setup for every PR (artifact); after each merge the `dev` pre-release is rebuilt |
| Release | GitHub Actions | "Run workflow" on main with the version, or push a `vX.Y.Z` tag (ADR-0062) → release build, setup and exes attached to the GitHub Release with SHA-256 |

Enable the hook once after cloning:
```powershell
git config core.hooksPath .githooks
```

## AI agent handoff
Start with `AGENTS.md`: it lists what to read (`CLAUDE.md` for the rules, `HANDOFF.md` for current state and next steps, `docs/referans/repo-haritasi.md` for where things are in the code).

## License
MIT or Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)).

`lowmon-ui` is built with [Slint](https://slint.dev) ([Royalty-free 2.0](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md) license; attribution required):

<a href="https://slint.dev"><img alt="Made with Slint" src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg" height="60"></a>
