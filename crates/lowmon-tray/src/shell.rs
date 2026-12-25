//! Kabuk ayrıntıları (ADR-0090): tepsi simgesini saatin yanına alma ve menü teması.
//! İKİSİ DE BELGELENMEMİŞ DAVRANIŞ: Windows güncellemesiyle çalışmaz olabilir; o zaman sessizce etkisiz kalır.
use crate::wide;
use std::{ptr, thread, time::Duration};
use windows_sys::Win32::{
    Foundation::ERROR_FILE_NOT_FOUND,
    System::{
        LibraryLoader::{
            GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
        },
        Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
            RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW,
        },
        SystemInformation::OSVERSIONINFOW,
    },
};

const ICONS: &str = r"Control Panel\NotifyIconSettings";
const THEMES: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
/// Windows 10 1903; öncesinde aynı ordinaller başka işlevlerdir
const MIN_BUILD: u32 = 18362;

/// Kayıttaki `ExecutablePath` bizim exe mi? Bilinen klasörler `{GUID}\...` diye yazılır: GUID'den
/// sonrası yolun sonuyla karşılaştırılır.
fn same_exe(registered: &str, exe: &str) -> bool {
    let (registered, exe) = (registered.to_lowercase(), exe.to_lowercase());
    if !registered.starts_with('{') {
        return registered == exe;
    }
    registered
        .split_once('}')
        .is_some_and(|(_, tail)| tail.starts_with('\\') && exe.ends_with(tail))
}

/// Exe'mize ait anahtarlarda `IsPromoted` HİÇ YOKSA 1 yazar (kullanıcının 0'ına dokunulmaz).
/// Dönen: eşleşen anahtar bulundu mu.
fn promote_once(exe: &str) -> bool {
    let mut root: HKEY = ptr::null_mut();
    // SAFETY: NUL sonlu dizge; root çıkış parametresi.
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            wide(ICONS).as_ptr(),
            0,
            KEY_READ,
            &mut root,
        )
    } != 0
    {
        return false;
    }
    let mut found = false;
    for i in 0.. {
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        // SAFETY: name/len eşleşiyor; kullanılmayan çıkışlar NULL.
        let e = unsafe {
            RegEnumKeyExW(
                root,
                i,
                name.as_mut_ptr(),
                &mut len,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if e != 0 {
            break;
        }
        let mut path = [0u16; 1024];
        let mut size = size_of_val(&path) as u32;
        // SAFETY: name NUL sonlu (RegEnumKeyExW); path/size eşleşiyor.
        let e = unsafe {
            RegGetValueW(
                root,
                name.as_ptr(),
                wide("ExecutablePath").as_ptr(),
                RRF_RT_REG_SZ,
                ptr::null_mut(),
                path.as_mut_ptr().cast(),
                &mut size,
            )
        };
        let n = (size as usize / 2).saturating_sub(1);
        if e != 0 || !same_exe(&String::from_utf16_lossy(&path[..n]), exe) {
            continue;
        }
        found = true;
        let value = wide("IsPromoted");
        // SAFETY: yalnız varlık sorgusu (tampon NULL).
        let e = unsafe {
            RegGetValueW(
                root,
                name.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_DWORD,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if e == ERROR_FILE_NOT_FOUND {
            let one = 1u32;
            // SAFETY: 4 baytlık DWORD verisi; dizgeler NUL sonlu.
            unsafe {
                RegSetKeyValueW(
                    root,
                    name.as_ptr(),
                    value.as_ptr(),
                    REG_DWORD,
                    (&raw const one).cast(),
                    4,
                )
            };
        }
    }
    // SAFETY: kendi açtığımız anahtar.
    unsafe { RegCloseKey(root) };
    found
}

/// Anahtar simge eklendikten biraz sonra oluşur: arka planda 1 sn arayla en çok 10 deneme.
pub fn promote_icon() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let exe = exe.display().to_string();
    let _ = thread::Builder::new()
        .name("promote".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            for _ in 0..10 {
                thread::sleep(Duration::from_secs(1));
                if promote_once(&exe) {
                    break;
                }
            }
        });
}

fn build_number() -> u32 {
    // SAFETY: ntdll her süreçte yüklü; RtlGetVersion imzası sabit, yapı boyutu dolduruluyor.
    unsafe {
        let ntdll = GetModuleHandleW(wide("ntdll.dll").as_ptr());
        let Some(f) = GetProcAddress(ntdll, c"RtlGetVersion".as_ptr().cast()) else {
            return 0;
        };
        let f: unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32 = std::mem::transmute(f);
        let mut v: OSVERSIONINFOW = std::mem::zeroed();
        v.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
        if f(&mut v) == 0 { v.dwBuildNumber } else { 0 }
    }
}

/// Uygulama teması açık mı. Uygulamada ayrı tema ayarı yok: sistem değeri; okunamazsa açık (Windows varsayılanı).
fn apps_light() -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    // SAFETY: v/n geçerli; dizgeler NUL sonlu.
    let e = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(THEMES).as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&raw mut v).cast(),
            &mut n,
        )
    };
    e != 0 || v != 0
}

/// Sağ tık menüsünü temaya uydurur (`uxtheme` ordinal 135 `SetPreferredAppMode`, 136 `FlushMenuThemes`).
/// Açılışta ve tema değişince çağrılır; ordinaller yoksa menü açık renk kalır.
pub fn theme_menu() {
    if build_number() < MIN_BUILD {
        return;
    }
    const FORCE_DARK: i32 = 2;
    const FORCE_LIGHT: i32 = 3;
    // SAFETY: yalnız System32'den yükleme; ordinal imzaları 1903+ için bilinen biçimde. Kütüphane
    // süreç boyunca yüklü kalır (bir kez sayaç artışı önemsiz).
    unsafe {
        let ux = LoadLibraryExW(
            wide("uxtheme.dll").as_ptr(),
            ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if ux.is_null() {
            return;
        }
        let (Some(set), Some(flush)) = (
            GetProcAddress(ux, 135 as *const u8),
            GetProcAddress(ux, 136 as *const u8),
        ) else {
            return;
        };
        let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
        let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
        set(if apps_light() {
            FORCE_LIGHT
        } else {
            FORCE_DARK
        });
        flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_path_matching() {
        let exe = r"C:\Program Files\LowMonitor\lowmon-tray.exe";
        assert!(same_exe(exe, exe));
        assert!(same_exe(
            r"c:\program files\lowmonitor\LOWMON-TRAY.EXE",
            exe
        ));
        assert!(same_exe(
            r"{6D809377-6AF0-444B-8957-A3773F02200E}\LowMonitor\lowmon-tray.exe",
            exe
        ));
        assert!(!same_exe(r"D:\other\lowmon-tray.exe", exe));
        assert!(!same_exe(r"{GUID}\Other\lowmon-tray.exe", exe));
        // Klasör sınırı: "Monitor\..." eki "LowMonitor\..." ile eşleşmez
        assert!(!same_exe(r"{GUID}\Monitor\lowmon-tray.exe", exe));
        assert!(!same_exe("{GUID}", exe));
    }
}
