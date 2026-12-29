//! Taşınmış ajan klasörü (`.claude` vb. junction ile başka sürücüde) ve kurucudan kalan engel.
//! Inno Setup 6.7 kendini RedirectionGuard ile açar; başlattığı tray bunu devralır ve yönetici olmadan
//! kurulmuş junction'ları izleyemez (os error 448): hook yazılamaz, Claude girişi okunamaz.
//! Engel süreçten kaldırılamaz, bu yüzden tray kendini bir kez Gezgin üzerinden yeniden başlatır.
//! Klasörü taşınmamış kullanıcıda 448 hiç gelmez, burada iş yapılmaz.
use lowmon_ai::win::wide;
use std::{io, path::Path, ptr, time::Duration};
use windows_sys::Win32::{
    Foundation::ERROR_UNTRUSTED_MOUNT_POINT,
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

/// Yeniden başlatılan kopya da engelliyse (ör. sistem ilkesi) bu süre içinde bir daha denemez: döngü olmaz.
const ONCE: Duration = Duration::from_secs(120);

fn untrusted(e: &io::Error) -> bool {
    e.raw_os_error() == Some(ERROR_UNTRUSTED_MOUNT_POINT as i32)
}

fn blocked(p: &Path) -> bool {
    std::fs::metadata(p).is_err_and(|e| untrusted(&e))
}

/// Damga `ONCE`'tan yeni mi (saat geri alındıysa da yeni sayılır).
fn recent(stamp: &Path) -> bool {
    std::fs::metadata(stamp)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().map_or(true, |d| d < ONCE))
}

/// `true`: yeni kopya Gezgin'den başlatıldı, bu kopya çıkmalı.
pub fn relaunch() -> bool {
    let Some(dir) = lowmon_ai::agent_dirs().into_iter().find(|p| blocked(p)) else {
        return false;
    };
    let log = |m: &str| lowmon_deck::log::write(&format!("{}: {m}", dir.display()));
    let stamp = lowmon_ai::data_dir().join("relaunch");
    if recent(&stamp) {
        log("bağlantı izlenemiyor (448), yeniden başlatma da çözmedi");
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    // Damga yazılamazsa döngü önlenemez: bu kopya engelli hâliyle devam eder
    let stamped =
        std::fs::create_dir_all(lowmon_ai::data_dir()).and_then(|()| std::fs::write(&stamp, ""));
    if let Err(e) = stamped {
        log(&format!("yeniden başlatma damgası yazılamadı: {e}"));
        return false;
    }
    let params = wide(&format!("\"{}\"", exe.display()));
    // SAFETY: NUL sonlu dizgeler çağrı boyunca yaşar; dönüş değeri yalnız sayı olarak okunur.
    let r = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            wide("open").as_ptr(),
            wide("explorer.exe").as_ptr(),
            params.as_ptr(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if r <= 32 {
        log(&format!("Gezgin üzerinden başlatılamadı ({r})"));
        return false;
    }
    log("kurucudan kalan bağlantı engeli (448), Gezgin üzerinden yeniden başlatılıyor");
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_untrusted_mount_point_blocks() {
        assert!(untrusted(&io::Error::from_raw_os_error(448)));
        // Olmayan klasör (2, 3) ve izin hatası (5) yeniden başlatma nedeni değil
        for code in [2, 3, 5] {
            assert!(!untrusted(&io::Error::from_raw_os_error(code)));
        }
        let dir = std::env::temp_dir();
        assert!(!blocked(&dir));
        assert!(!blocked(&dir.join("lowmon-yok").join("alt")));
    }

    #[test]
    fn relaunches_once() {
        let stamp = std::env::temp_dir().join(format!("lowmon-relaunch-{}", std::process::id()));
        assert!(!recent(&stamp));
        std::fs::write(&stamp, "").unwrap();
        assert!(recent(&stamp));
        let old = std::time::SystemTime::now() - ONCE * 2;
        let f = std::fs::File::options().write(true).open(&stamp).unwrap();
        f.set_modified(old).unwrap();
        drop(f);
        assert!(!recent(&stamp));
        std::fs::remove_file(&stamp).unwrap();
    }
}
