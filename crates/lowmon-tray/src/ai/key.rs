//! sessionKey: panodan kaydetme, silme (DPAPI).
use super::*;
use windows_sys::Win32::System::{
    DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard},
    Memory::{GlobalLock, GlobalUnlock},
};

/// sessionKey (yalnız varsayılan hesap; org'lu hesaplar OAuth girişiyle, ADR-0052).
pub(super) fn session_file() -> std::path::PathBuf {
    lowmon_ai::data_dir().join("session.bin")
}

/// Panodaki metin (CF_UNICODETEXT); geçerli bir anahtar okunduysa pano temizlenir.
/// Dönen tampon sır içerebilir: çağıran sıfırlar.
fn take_clipboard_key(hwnd: HWND) -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: pano bu fonksiyonda açılıp kapanır; kilitli bellek NUL sonlu UTF-16.
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return None;
        }
        let mut buf: Vec<u16> = Vec::new();
        let h = GetClipboardData(CF_UNICODETEXT);
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let n = (0..).take_while(|&i| *p.add(i) != 0).count();
                buf.extend_from_slice(std::slice::from_raw_parts(p, n));
                GlobalUnlock(h);
            }
        }
        let text = String::from_utf16_lossy(&buf);
        lowmon_ai::win::wipe(&mut buf);
        let key = lowmon_ai::creds::parse_session_key(&text).map(str::to_owned);
        let mut text = text.into_bytes();
        lowmon_ai::win::wipe(&mut text);
        if key.is_some() {
            EmptyClipboard(); // sır panoda kalmasın
        }
        CloseClipboard();
        key
    }
}

/// "Panodan sessionKey kaydet" (C++ widget ile aynı akış).
pub fn save_key(hwnd: HWND) {
    let Some(key) = take_clipboard_key(hwnd) else {
        message(
            hwnd,
            tr(
                "Panoda sessionKey yok. claude.ai çerezlerinden sessionKey değerini (sk-ant-…) kopyalayıp tekrar deneyin.",
                "No sessionKey on the clipboard. Copy the sessionKey value (sk-ant-…) from the claude.ai cookies and try again.",
            ),
            MB_ICONWARNING,
        );
        return;
    };
    let r = lowmon_ai::fetch::save_session_key(&session_file(), &key);
    let mut key = key.into_bytes();
    lowmon_ai::win::wipe(&mut key);
    match r {
        Ok(()) => {
            message(
                hwnd,
                tr(
                    "sessionKey kaydedildi (DPAPI).",
                    "sessionKey saved (DPAPI).",
                ),
                MB_ICONINFORMATION,
            );
            refresh_now();
        }
        Err(e) => {
            log(&format!("sessionKey kaydedilemedi: {e}"));
            message(
                hwnd,
                &format!(
                    "{}: {e}",
                    tr("sessionKey kaydedilemedi", "Could not save sessionKey")
                ),
                MB_ICONERROR,
            );
        }
    }
}

/// "sessionKey'i sil"
pub fn delete_key() {
    if let Err(e) = std::fs::remove_file(session_file()) {
        log(&format!("sessionKey silinemedi: {e}"));
    }
    refresh_now();
}
