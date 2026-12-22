//! Güncelleme: elle denetim, onay kutusu, zamanlayıcı.
use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION;

/// Yeni sürüm varsa onay (UAC uyarısıyla) → indir + doğrula; yoksa denetler.
pub(super) fn update_now(hwnd: HWND) {
    match update::status() {
        update::Status::Available(r) => confirm_update(hwnd, r),
        _ => update::start_check(hwnd, WM_UPDATE, true),
    }
}

fn confirm_update(hwnd: HWND, r: update::Release) {
    let text = format!(
        "{} {} ({} MB)\n\n{}",
        tr("LowMonitor", "LowMonitor"),
        r.tag,
        r.size.div_ceil(1 << 20),
        tr(
            "GitHub'dan indirilecek, SHA-256 özeti doğrulanıp kurulum başlatılacak. Kurulum yönetici onayı (UAC) isteyecek; LowMonitor kapanıp yeniden açılır. Devam edilsin mi?",
            "It will be downloaded from GitHub, its SHA-256 verified, and setup started. Setup asks for administrator approval (UAC); LowMonitor closes and reopens. Continue?",
        )
    );
    if msgbox(
        &text,
        tr("LowMonitor güncelleme", "LowMonitor update"),
        MB_YESNO | MB_ICONQUESTION,
    ) == IDYES
    {
        update::start_download(hwnd, WM_UPDATE_DL, r);
    }
}

/// `update::start_check` bitti.
pub(super) fn on_update(hwnd: HWND, manual: bool) {
    let title = tr("LowMonitor güncelleme", "LowMonitor update");
    match update::status() {
        update::Status::Available(r) if manual => confirm_update(hwnd, r),
        update::Status::Available(r) => {
            // Güncelleme bilgisi alarm değil: tercihten bağımsız, 1 saatlik sessize almadan da etkilenmez
            let text = format!(
                "{} {} {}",
                r.tag,
                tr(
                    "mevcut. Sağ tık → Güncelleme.",
                    "available. Right-click → Update."
                ),
                ""
            );
            *lock(&BALLOON) = Some((true, text.trim().to_string()));
            notify(hwnd, NIM_MODIFY);
        }
        update::Status::UpToDate if manual => {
            msgbox(
                &format!("{} {}", tr("Güncel sürüm:", "Up to date:"), update::VERSION),
                title,
                MB_ICONINFORMATION,
            );
        }
        update::Status::Failed(e) if manual => {
            msgbox(&e, title, MB_ICONERROR);
        }
        _ => {}
    }
}

/// Otomatik denetim zamanlayıcısını tercihe göre kurar / kaldırır.
pub(super) fn schedule_update(hwnd: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};
    // SAFETY: kendi penceremiz ve zamanlayıcımız.
    unsafe {
        if prefs::update_check() {
            SetTimer(hwnd, TIMER_UPDATE, UPDATE_FIRST_MS, None);
        } else {
            KillTimer(hwnd, TIMER_UPDATE);
        }
    }
}
