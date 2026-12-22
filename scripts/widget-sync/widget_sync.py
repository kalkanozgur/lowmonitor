#!/usr/bin/env python3
"""widget-sync: HANDOFF.md open items -> Todoist project "HANDOFF" (one task per repo).

The Android Claude widget reads Todoist through the connector, so no Claude tokens are spent.
Stdlib only.

Env (user scope; read from HKCU\\Environment too, so a running Claude Code sees a newly set token):
  TODOIST_API_TOKEN      Todoist > Settings > Integrations > Developer (never commit)
  WIDGET_PROJECTS_ROOT   default: E:\\Documents\\Projects
Usage:
  python widget_sync.py            # full sync (Task Scheduler)
  python widget_sync.py --hook     # Claude Code hook: reads event JSON on stdin
  python widget_sync.py --dry-run  # print what would be written, no API calls
"""
import json, os, re, sys, tempfile, time, urllib.request
from pathlib import Path


def user_env(name: str) -> str:
    v = os.environ.get(name, "")
    if v or os.name != "nt":
        return v
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as k:
            return str(winreg.QueryValueEx(k, name)[0])
    except OSError:
        return ""


ROOT = Path(user_env("WIDGET_PROJECTS_ROOT") or r"E:\Documents\Projects")
TOKEN = user_env("TODOIST_API_TOKEN")
API = "https://api.todoist.com/api/v1"
TD_PROJECT = "HANDOFF"
STAMP = Path(tempfile.gettempdir()) / "widget-sync.last"
LOCK = Path(tempfile.gettempdir()) / "widget-sync.lock"
DEBOUNCE_S = 20
SKIP_DIRS = {".git", "node_modules", ".venv", "venv", "build", "dist", "__pycache__"}
# HANDOFF.md headings whose bullets count as open work (case-insensitive substring)
OPEN_HEADINGS = ("açık", "acik", "open", "sonraki", "sıradaki", "next", "todo", "yapılacak")
PER_PROJECT, MAX_LEN = 3, 140


def clip(s: str) -> str:
    s = re.sub(r"\s+", " ", s).strip()
    return s if len(s) <= MAX_LEN else s[: MAX_LEN - 1] + "…"


def find_handoffs(root: Path, depth: int = 4):
    out = []
    if not root.is_dir():  # an empty result would make push() delete every task
        raise RuntimeError(f"projects root not found: {root}")
    for dirpath, dirnames, filenames in os.walk(root):
        rel = Path(dirpath).relative_to(root)
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS and not d.startswith(".")]
        if len(rel.parts) >= depth:
            dirnames[:] = []
        if "HANDOFF.md" in filenames:
            out.append(Path(dirpath) / "HANDOFF.md")
    return out


def parse_handoff(text: str):
    items, in_open = [], False
    for line in text.splitlines():
        # a heading, or a line that starts with a **bold label** (HANDOFF "Devir" blocks use these)
        h = re.match(r"^#{1,6}\s+(.*)|^\*\*(.+?)\*\*", line)
        if h:
            in_open = any(k in (h.group(1) or h.group(2)).casefold() for k in OPEN_HEADINGS)
            continue
        if not in_open:
            continue
        m = re.match(r"^ ?(?:[-*+]|\d+[.)])\s+(\[( |x|X|~)\]\s+)?(.+)", line)
        if not m or (m.group(2) or "").lower() == "x":
            continue  # not a bullet, or done checkbox
        text_ = re.sub(r"`|\*\*|~~.*?~~", "", m.group(3)).strip()
        if text_.strip("()-. ").casefold() not in ("", "yok", "none"):
            items.append(clip(text_))
    return items


def build():
    """{repo name: [up to PER_PROJECT open items]}, most recently edited HANDOFF first."""
    out = {}
    for p in sorted(find_handoffs(ROOT), key=lambda p: p.stat().st_mtime, reverse=True):
        try:
            items = parse_handoff(p.read_text(encoding="utf-8", errors="replace"))
        except OSError:
            continue
        if items:
            out.setdefault(p.parent.name, items[:PER_PROJECT])
    return out


def call(method: str, path: str, body=None):
    req = urllib.request.Request(
        API + path, method=method,
        data=json.dumps(body).encode() if body is not None else None,
        headers={"Authorization": f"Bearer {TOKEN}", "Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=15) as r:
        raw = r.read()
    return json.loads(raw) if raw else None


def get_all(path: str):
    out, cursor = [], None
    while True:
        sep = "&" if "?" in path else "?"
        body = call("GET", path + sep + "limit=200" + (f"&cursor={cursor}" if cursor else ""))
        out += body.get("results", [])
        cursor = body.get("next_cursor")
        if not cursor:
            return out


def push(data: dict):
    if not TOKEN:
        raise RuntimeError("TODOIST_API_TOKEN not set")
    pid = next((p["id"] for p in get_all("/projects") if p.get("name") == TD_PROJECT), None)
    if pid is None:
        pid = call("POST", "/projects", {"name": TD_PROJECT})["id"]
    existing = {}
    for t in get_all(f"/tasks?project_id={pid}"):
        if t["content"] in existing:  # duplicate from an overlapping run
            call("DELETE", f"/tasks/{t['id']}")
        else:
            existing[t["content"]] = t
    for repo, items in data.items():
        desc = "\n".join(f"- {i}" for i in items)
        t = existing.pop(repo, None)
        if t is None:
            call("POST", "/tasks", {"content": repo, "description": desc, "project_id": pid})
        elif t.get("description") != desc:
            call("POST", f"/tasks/{t['id']}", {"description": desc})
    for t in existing.values():  # repo has no open items / HANDOFF gone
        call("DELETE", f"/tasks/{t['id']}")


def hook_wants_sync() -> bool:
    try:
        ev = json.load(sys.stdin.buffer)
    except Exception:
        return False
    if ev.get("hook_event_name", "") in ("SessionEnd", "Stop"):
        return True
    path = str((ev.get("tool_input") or {}).get("file_path", ""))
    return path.replace("\\", "/").endswith("/HANDOFF.md")


def main():
    args = set(sys.argv[1:])
    if "--hook" in args:
        if not hook_wants_sync():
            return
        if STAMP.exists() and time.time() - STAMP.stat().st_mtime < DEBOUNCE_S:
            return
    data = build()
    if "--dry-run" in args:
        sys.stdout.reconfigure(encoding="utf-8")
        print(json.dumps(data, ensure_ascii=False, indent=1))
        return
    try:  # one run at a time (hook + Task Scheduler can overlap); stale lock expires after 120 s
        fd = os.open(LOCK, os.O_CREAT | os.O_EXCL)
    except FileExistsError:
        if time.time() - LOCK.stat().st_mtime < 120:
            return
        LOCK.unlink()
        fd = os.open(LOCK, os.O_CREAT | os.O_EXCL)
    os.close(fd)
    try:
        push(data)
        STAMP.touch()
    finally:
        LOCK.unlink(missing_ok=True)


if __name__ == "__main__":
    try:
        main()
    except Exception as e:
        print(f"widget-sync: {e}", file=sys.stderr)
        sys.exit(0 if "--hook" in sys.argv else 1)  # never block Claude Code; let Task Scheduler see failures
