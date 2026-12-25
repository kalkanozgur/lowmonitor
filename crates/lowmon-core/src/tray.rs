//! Arayüz ↔ tray (ADR-0055): komut mesajı + istek üzerine yazılan durum dosyası.
//! Komut ID'leri tray menüsüyle aynı (tek kaynak burası; tray sabitleri buradan alır).

/// UI → tray: wParam = komut ID'si (`cmd`); menüdeki öğeyle aynı kod yolu. İzin listesi: `remote_allowed`.
pub const WM_TRAY_CMD: u32 = 0x8000 + 13;
/// UI → tray (SendMessageTimeout): durumu `status_path()`'e yaz, dönüşte dosya hazır.
pub const WM_TRAY_STATUS: u32 = 0x8000 + 14;

pub mod cmd {
    pub const UI: usize = 1;
    pub const MUTE: usize = 2;
    pub const EXIT: usize = 3;
    pub const AUTO: usize = 4;
    pub const DECK_CFG: usize = 5;
    pub const DECK_RELOAD: usize = 6;
    pub const DECK_LOG: usize = 7;
    pub const FIREWALL: usize = 8;
    pub const TB_SYS: usize = 9;
    pub const TB_AI: usize = 10;
    pub const AI_NOW: usize = 20;
    pub const AI_CFG: usize = 21;
    pub const AI_RELOAD: usize = 22;
    pub const KEY_SAVE: usize = 23;
    pub const KEY_DEL: usize = 24;
    pub const AI_REPORT: usize = 25;
    pub const HOOK_SET: usize = 26;
    pub const HOOK_DEL: usize = 27;
    pub const VIEW_SIDE: usize = 28;
    pub const VIEW_ROT: usize = 29;
    pub const UPDATE_NOW: usize = 30;
    pub const UPDATE_NOTES: usize = 31;
    pub const UPDATE_AUTO: usize = 32;
    pub const BALLOONS: usize = 33;
    pub const LAN: usize = 34;
    pub const DIAG_REPORT: usize = 35;
    pub const DIAG_DIR: usize = 36;
    pub const AG_HOOK_SET: usize = 38;
    pub const AG_HOOK_DEL: usize = 39;
    pub const VOL_ENABLED: usize = 40;
    pub const VOL_CFG: usize = 41;
    pub const VOL_RELOAD: usize = 42;
    pub const DIAG_SEND: usize = 43;
    pub const CODEX_HOOK_SET: usize = 44;
    pub const CODEX_HOOK_DEL: usize = 45;
    pub const VIEW_LONG: usize = 46;
    pub const OC_HOOK_SET: usize = 47;
    pub const OC_HOOK_DEL: usize = 48;
    /// + sol tık seçimi (arayüz, süreçler, AI, menü, hiçbiri; ADR-0087)
    pub const CLICK: usize = 90;
    /// Aktif alarmları kapat (ADR-0056)
    pub const ALARM_DISMISS: usize = 80;
    /// + sağlayıcı sırası (Claude, Codex, Gemini)
    pub const PROV: usize = 50;
    /// + `SYS_CELLS` sırası
    pub const CELL: usize = 60;
    /// + `SIZES` sırası
    pub const SIZE: usize = 70;
}

/// Uzaktan tetiklenebilen komutlar: çıkış ve arayüzü açma hariç hepsi (arayüz zaten açık).
pub fn remote_allowed(id: usize) -> bool {
    !matches!(id, 0 | cmd::UI | cmd::EXIT | cmd::AI_REPORT) && id < 100
}

/// `%LOCALAPPDATA%\LowMonitor\tray-status.txt`
pub fn status_path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("LowMonitor")
        .join("tray-status.txt")
}

/// `anahtar\tdeğer` satırları; değerdeki sekme / satır sonu boşluğa çevrilir.
pub fn format_status(items: &[(&str, String)]) -> String {
    items
        .iter()
        .map(|(k, v)| format!("{k}\t{}\n", v.replace(['\t', '\n', '\r'], " ")))
        .collect()
}

pub fn parse_status(text: &str) -> std::collections::HashMap<String, String> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_roundtrip_and_allowlist() {
        let t = format_status(&[("ai", "org x\tok\nline".into()), ("mute", "1".into())]);
        let m = parse_status(&t);
        assert_eq!(m["ai"], "org x ok line");
        assert_eq!(m["mute"], "1");
        assert!(remote_allowed(cmd::AUTO) && remote_allowed(cmd::CELL + 3));
        assert!(!remote_allowed(cmd::EXIT) && !remote_allowed(cmd::UI) && !remote_allowed(0));
    }
}
