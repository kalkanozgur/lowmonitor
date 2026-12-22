//! Antigravity (Gemini) kotası: arka planda okuma, havuz filtresi (ADR-0064).
use super::*;

pub(super) struct GeminiCache {
    pub(super) groups: Vec<lowmon_ai::antigravity::QuotaGroup>,
    pub(super) last_fetch: i64,
    fetching: bool,
    pub(super) last_err: String,
}

pub(super) static GEMINI: std::sync::Mutex<GeminiCache> = std::sync::Mutex::new(GeminiCache {
    groups: Vec::new(),
    last_fetch: 0,
    fetching: false,
    last_err: String::new(),
});

fn is_gemini_pool(name: &str) -> bool {
    name.to_ascii_lowercase().contains("gemini")
}

pub(super) fn filter_gemini_groups(
    groups: Vec<lowmon_ai::antigravity::QuotaGroup>,
    show_gemini: bool,
    show_claude_gpt: bool,
) -> Vec<lowmon_ai::antigravity::QuotaGroup> {
    if !show_gemini && !show_claude_gpt {
        return groups;
    }
    groups
        .into_iter()
        .filter(|g| {
            if is_gemini_pool(&g.name) {
                show_gemini
            } else {
                show_claude_gpt
            }
        })
        .collect()
}

pub(super) fn gemini_groups() -> Vec<lowmon_ai::antigravity::QuotaGroup> {
    let raw = GEMINI.lock().map(|g| g.groups.clone()).unwrap_or_default();
    let (show_g, show_c) = AG_POOLS.get();
    filter_gemini_groups(raw, show_g, show_c)
}

pub(super) fn gemini_len() -> usize {
    gemini_groups().len()
}

pub(super) fn poll_gemini(now: i64, refresh_sec: u64) {
    let interval = (refresh_sec as i64).clamp(15, 60);
    let should_fetch = {
        let Ok(mut g) = GEMINI.lock() else { return };
        if g.fetching || (g.last_fetch != 0 && (now - g.last_fetch).abs() < interval) {
            false
        } else {
            g.fetching = true;
            g.last_fetch = now;
            true
        }
    };
    if !should_fetch {
        return;
    }
    let owner = OWNER.get();
    std::thread::spawn(move || {
        let res = lowmon_ai::antigravity::fetch_groups(refresh_sec);
        let fetched_at = self::now();
        if let Ok(mut g) = GEMINI.lock() {
            match res {
                Ok(groups) => {
                    g.groups = groups;
                    g.last_err.clear();
                }
                Err(e) => {
                    if g.last_err != e {
                        log(&format!("antigravity: {e}"));
                    }
                    g.last_err = e;
                }
            }
            g.last_fetch = fetched_at;
            g.fetching = false;
        }
        if owner != 0 {
            // SAFETY: pencere yok olduysa PostMessage yalnız başarısız döner.
            unsafe { PostMessageW(owner as HWND, WM_AI, 0, 0) };
        }
    });
}
