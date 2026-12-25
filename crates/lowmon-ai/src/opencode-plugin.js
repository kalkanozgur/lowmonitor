// LowMonitor etkinlik eklentisi (tray yazar; tray menüsünden kaldırılır).
import { spawnSync } from "node:child_process"

const EXE = "__EXE__"

export const LowMonitor = async ({ directory }) => {
  const subs = new Set()
  const busy = new Set()
  const send = (name, id) => {
    try {
      const input = JSON.stringify({ hook_event_name: name, session_id: id, cwd: directory })
      spawnSync(EXE, ["opencode"], { input, timeout: 2000, windowsHide: true })
    } catch {}
  }
  return {
    event: async ({ event }) => {
      const p = event.properties ?? {}
      if (event.type === "session.created" && p.info?.parentID) subs.add(p.info.id)
      const id = p.sessionID
      if (!id || subs.has(id)) return
      if (event.type === "session.status") {
        const on = p.status?.type !== "idle"
        if (on === busy.has(id)) return
        if (on) busy.add(id)
        else busy.delete(id)
        send(on ? "UserPromptSubmit" : "Stop", id)
      } else if (event.type === "permission.asked" || event.type === "permission.updated") {
        send("PermissionRequest", id)
      } else if (event.type === "permission.replied") {
        send("PostToolUse", id)
      } else if (event.type === "session.error") {
        busy.delete(id) // ardından gelen "boşta" hatayı silmesin
        send("StopFailure", id)
      }
    },
  }
}
