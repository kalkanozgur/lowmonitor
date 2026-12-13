//! AMD Zen CPU °C (Tctl): PawnIO sürücüsüyle SMN okuması, paylaşılan belleğe yazılır (ADR-0061).
//! Servis LocalService: PawnIO aygıt DACL'ına `NT SERVICE\LowMonitor` eklenmiş olmalı (yoksa erişim
//! reddi → özellik kapalı). Tray değeri `Global\LowMonitorCpuTemp`'ten okur.
//! Okuma yalnız istenince: tray her okumada `Global\LowMonitorCpuTempReq` olayını kurar, servis olay
//! kurulmamışsa IOCTL yapmaz (gösterge kapalı ya da ACPI termal bölge varsa hiç okunmaz).
//! PawnIO kurulu değilse ya da işlemci AMD Family 17h–1Ah değilse `open` `None` döner, servis aynen çalışır.
use crate::security::wide;
use std::ptr;
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
        INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0,
    },
    Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, SYNCHRONIZE,
    },
    System::{
        IO::DeviceIoControl,
        Memory::{
            CreateFileMappingW, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
            PAGE_READWRITE, UnmapViewOfFile,
        },
        SystemInformation::GetTickCount64,
        Threading::{
            CreateEventW, CreateMutexExW, MUTEX_MODIFY_STATE, ReleaseMutex, WaitForSingleObject,
        },
    },
};

/// PawnIO.Modules 0.2.12 `AMDFamily17.bin` (imzalı, LGPL-2.1; lisans `assets/AMDFamily17.COPYING`).
const MODULE: &[u8] = include_bytes!("../assets/AMDFamily17.bin");
/// `pawnio_um.h`: CTL_CODE(0xA1B2, 0x821 / 0x841, METHOD_BUFFERED, FILE_ANY_ACCESS)
const IOCTL_LOAD: u32 = 0xA1B2_2084;
const IOCTL_EXECUTE: u32 = 0xA1B2_2104;
/// THM_TCON_CUR_TMP
const SMN_TCTL: u64 = 0x0005_9800;
/// Aynı ad `lowmon-sensors` (tray) tarafında.
const SHM_NAME: &str = r"Global\LowMonitorCpuTemp";
/// SYSTEM tam, oturum açmış kullanıcılar salt okur.
const SHM_SDDL: &str = "D:P(A;;GA;;;SY)(A;;GR;;;AU)";
/// Tray'in "değer isteniyor" olayı (otomatik sıfırlanır). Aynı ad `lowmon-sensors` tarafında.
const REQ_NAME: &str = r"Global\LowMonitorCpuTempReq";
/// Kullanıcılar yalnız kurabilir (EVENT_MODIFY_STATE); bellek onlara salt okunur kalır.
const REQ_SDDL: &str = "D:P(A;;GA;;;SY)(A;;0x00000002;;;AU)";
/// Donanım araçlarının ortak mutex'i. Servis ilk oluşturursa varsayılan DACL'ı diğer araçları (HWiNFO,
/// LHM) dışarıda bırakırdı: herkese SYNCHRONIZE | MUTEX_MODIFY_STATE.
const PCI_NAME: &str = r"Global\Access_PCI";
const PCI_SDDL: &str = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x00100001;;;WD)";

/// SDDL'den kurulan güvenlik tanımıyla `f`'yi çağırır; tanım dönüşte bırakılır. SDDL çevrilemezse `None`.
fn with_sddl<T>(sddl: &str, f: impl FnOnce(&SECURITY_ATTRIBUTES) -> T) -> Option<T> {
    let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: SDDL NUL sonlu; `sd` yalnız `f` süresince kullanılır, sonra LocalFree ile bırakılır.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(sddl).as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            ptr::null_mut(),
        ) == 0
        {
            return None;
        }
        let out = f(&SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        });
        LocalFree(sd);
        Some(out)
    }
}

/// Adlı nesneyi `create` ile oluşturur. Ad zaten alınmışsa (DACL'ı bizim değil) tutamaç kapatılır, `None`.
fn create_new(sddl: &str, create: impl FnOnce(&SECURITY_ATTRIBUTES) -> HANDLE) -> Option<HANDLE> {
    // SAFETY: son hata `create`'in hemen ardından okunur; tutamaç bu blokta açıldı.
    with_sddl(sddl, |sa| unsafe {
        let h = create(sa);
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        if !h.is_null() && exists {
            CloseHandle(h);
            return None;
        }
        (!h.is_null()).then_some(h)
    })?
}

fn create_shm(name: &str) -> Option<HANDLE> {
    // SAFETY: ad NUL sonlu, `sa` çağrı boyunca geçerli; sayfa dosyası destekli 16 bayt.
    create_new(SHM_SDDL, |sa| unsafe {
        CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            sa,
            PAGE_READWRITE,
            0,
            16,
            wide(name).as_ptr(),
        )
    })
}

fn create_req(name: &str) -> Option<HANDLE> {
    // SAFETY: ad NUL sonlu, `sa` çağrı boyunca geçerli; otomatik sıfırlanan, başta kurulmamış olay.
    create_new(REQ_SDDL, |sa| unsafe {
        CreateEventW(sa, 0, 0, wide(name).as_ptr())
    })
}

/// Ortak mutex: varsa açar (yalnız gereken haklarla), yoksa `PCI_SDDL` ile oluşturur. Açılamazsa NULL.
fn open_pci_mutex(name: &str) -> HANDLE {
    // SAFETY: ad NUL sonlu, `sa` çağrı boyunca geçerli.
    with_sddl(PCI_SDDL, |sa| unsafe {
        CreateMutexExW(sa, wide(name).as_ptr(), 0, SYNCHRONIZE | MUTEX_MODIFY_STATE)
    })
    .unwrap_or(ptr::null_mut())
}

/// Son çağrıdan beri olay kuruldu mu (kontrol olayı sıfırlar).
fn requested(req: HANDLE) -> bool {
    // SAFETY: tutamaç açık; 0 ms, beklemez.
    unsafe { WaitForSingleObject(req, 0) == WAIT_OBJECT_0 }
}

/// Ham THM_TCON_CUR_TMP → Tctl °C (LibreHardwareMonitor `Amd17Cpu.cs` ile aynı).
fn tctl_c(raw: u32) -> f32 {
    let offset = raw & 0x8_0000 != 0 || raw & 0x3_0000 == 0x3_0000;
    (raw >> 21) as f32 * 0.125 - if offset { 49.0 } else { 0.0 }
}

pub struct CpuTemp {
    dev: HANDLE,
    /// Diğer donanım araçlarıyla (LHM, HWiNFO) PCI dizin/veri çiftine sırayla erişim.
    pci: HANDLE,
    shm: HANDLE,
    req: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl CpuTemp {
    pub fn open() -> Option<Self> {
        // SAFETY: yollar NUL sonlu; her başarısızlıkta o ana kadar açılan tutamaçlar `Drop` ile kapanır
        // (alanlar baştan geçersiz değerle kurulur).
        unsafe {
            let mut t = Self {
                dev: INVALID_HANDLE_VALUE,
                pci: ptr::null_mut(),
                shm: ptr::null_mut(),
                req: ptr::null_mut(),
                view: MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: ptr::null_mut(),
                },
            };
            t.dev = CreateFileW(
                wide(r"\\?\GLOBALROOT\Device\PawnIO").as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            );
            if t.dev == INVALID_HANDLE_VALUE {
                return None;
            }
            // modül AMD Family 17h–1Ah dışında yüklenmeyi reddeder
            if !t.ioctl(IOCTL_LOAD, MODULE, &mut []) {
                return None;
            }
            // shortcut: mutex'i başka araç kısıtlı DACL'la oluşturduysa LocalService açamaz; o zaman
            // mutex'siz okunur (çakışmada tek okuma bozulur, aralık süzgecine takılır).
            t.pci = open_pci_mutex(PCI_NAME);
            t.shm = create_shm(SHM_NAME)?;
            t.req = create_req(REQ_NAME)?;
            t.view = MapViewOfFile(t.shm, FILE_MAP_WRITE, 0, 0, 16);
            (!t.view.Value.is_null()).then_some(t)
        }
    }

    /// METHOD_BUFFERED IOCTL; çıktı `out` boyunca.
    fn ioctl(&self, code: u32, input: &[u8], out: &mut [u8]) -> bool {
        let mut ret = 0u32;
        // SAFETY: tamponlar boyutlarıyla veriliyor; tutamaç açık.
        unsafe {
            DeviceIoControl(
                self.dev,
                code,
                input.as_ptr().cast(),
                input.len() as u32,
                out.as_mut_ptr().cast(),
                out.len() as u32,
                &mut ret,
                ptr::null_mut(),
            ) != 0
                && ret as usize == out.len()
        }
    }

    fn read_raw(&self) -> Option<u32> {
        // giriş: 32 baytlık NUL dolgulu işlev adı + u64 argümanlar; çıkış: u64 değerler
        let mut input = [0u8; 40];
        input[..14].copy_from_slice(b"ioctl_read_smn");
        input[32..].copy_from_slice(&SMN_TCTL.to_le_bytes());
        let mut out = [0u8; 8];
        // SAFETY: mutex tutamacı açık; alındıysa aynı blokta bırakılır.
        unsafe {
            let locked = !self.pci.is_null();
            if locked && WaitForSingleObject(self.pci, 10) > 0x80 {
                return None; // WAIT_OBJECT_0 / WAIT_ABANDONED dışı: zaman aşımı ya da hata
            }
            let ok = self.ioctl(IOCTL_EXECUTE, &input, &mut out);
            if locked {
                ReleaseMutex(self.pci);
            }
            ok.then(|| u64::from_le_bytes(out) as u32)
        }
    }

    /// Son çağrıdan beri tray değer istediyse okur ve belleğe [tick ms: u64][°C: f32] yazar; istemediyse
    /// sürücüye dokunmaz. Okunamazsa °C NaN (tray `None` gösterir).
    pub fn update(&mut self) {
        if !requested(self.req) {
            return;
        }
        let c = self.read_raw().map_or(f32::NAN, tctl_c);
        // SAFETY: görünüm 16 bayt, yazılabilir, bu nesneye ait; tray yalnız okur.
        unsafe {
            let p = self.view.Value.cast::<u8>();
            ptr::write_volatile(p.add(8).cast::<f32>(), c);
            ptr::write_volatile(p.cast::<u64>(), GetTickCount64());
        }
    }
}

impl Drop for CpuTemp {
    fn drop(&mut self) {
        // SAFETY: tutamaçlar `open`'da alındı, başka yerde kapatılmaz; geçersiz olanlar atlanır.
        unsafe {
            if !self.view.Value.is_null() {
                UnmapViewOfFile(self.view);
            }
            for h in [self.req, self.shm, self.pci] {
                if !h.is_null() {
                    CloseHandle(h);
                }
            }
            if self.dev != INVALID_HANDLE_VALUE {
                CloseHandle(self.dev);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tctl() {
        // 61,5 °C: 492 × 0,125, ofset yok
        assert_eq!(tctl_c(492 << 21), 61.5);
        // RANGE_SEL (bit 19): -49
        assert_eq!(tctl_c((800 << 21) | 0x8_0000), 51.0);
        // TJ_SEL 17:16 = 11: -49; tek bit yetmez
        assert_eq!(tctl_c((800 << 21) | 0x3_0000), 51.0);
        assert_eq!(tctl_c((800 << 21) | 0x1_0000), 100.0);
    }

    #[test]
    fn ioctl_codes() {
        let ctl = |f: u32| (0xA1B2 << 16) | (f << 2); // METHOD_BUFFERED, FILE_ANY_ACCESS = 0
        assert_eq!((ctl(0x821), ctl(0x841)), (IOCTL_LOAD, IOCTL_EXECUTE));
    }

    use windows_sys::Win32::System::{
        Memory::{FILE_MAP_READ, OpenFileMappingW},
        Threading::{EVENT_MODIFY_STATE, OpenEventW, OpenMutexW, SetEvent},
    };

    /// Global ad ayrıcalık ister; testler aynı kodu `Local\` adlarıyla sınar.
    fn name(n: &str) -> String {
        format!(r"Local\LowMonitorTest{n}{}", std::process::id())
    }

    #[test]
    fn taken_names_are_refused() {
        for (n, create) in [
            ("Shm", create_shm as fn(&str) -> Option<HANDLE>),
            ("Req", create_req),
        ] {
            let n = name(n);
            let h = create(&n).unwrap();
            assert!(create(&n).is_none());
            // SAFETY: tutamaç bu testte açıldı.
            unsafe { CloseHandle(h) };
            // reddedilen ikinci deneme tutamaç sızdırmadı: ad yeniden boş
            let h = create(&n).unwrap();
            // SAFETY: aynı.
            unsafe { CloseHandle(h) };
        }
    }

    #[test]
    fn request_is_consumed_once() {
        let n = name("ReqOnce");
        let req = create_req(&n).unwrap();
        assert!(!requested(req));
        // SAFETY: tray'in yaptığı: yalnız kurma hakkıyla aç, kur, kapat.
        unsafe {
            let h = OpenEventW(EVENT_MODIFY_STATE, 0, wide(&n).as_ptr());
            assert!(!h.is_null());
            SetEvent(h);
            CloseHandle(h);
        }
        assert!(requested(req));
        assert!(!requested(req));
        // SAFETY: tutamaç bu testte açıldı.
        unsafe { CloseHandle(req) };
    }

    #[test]
    fn users_cannot_write_temp() {
        let n = name("ShmRo");
        let shm = create_shm(&n).unwrap();
        // SAFETY: ad NUL sonlu; açılan tutamaçlar kapatılır.
        unsafe {
            let r = OpenFileMappingW(FILE_MAP_READ, 0, wide(&n).as_ptr());
            let w = OpenFileMappingW(FILE_MAP_WRITE, 0, wide(&n).as_ptr());
            assert!(!r.is_null() && w.is_null());
            CloseHandle(r);
            CloseHandle(shm);
        }
    }

    #[test]
    fn pci_mutex_is_shared() {
        let n = name("Pci");
        let ours = open_pci_mutex(&n);
        // SAFETY: ad NUL sonlu; açılan tutamaçlar kapatılır.
        unsafe {
            let other = OpenMutexW(SYNCHRONIZE | MUTEX_MODIFY_STATE, 0, wide(&n).as_ptr());
            assert!(!ours.is_null() && !other.is_null());
            assert_eq!(WaitForSingleObject(ours, 0), WAIT_OBJECT_0);
            assert_ne!(ReleaseMutex(ours), 0);
            CloseHandle(other);
            CloseHandle(ours);
        }
        // var olan mutex de açılır
        let (a, b) = (open_pci_mutex(&n), open_pci_mutex(&n));
        assert!(!a.is_null() && !b.is_null());
        // SAFETY: tutamaçlar bu testte açıldı.
        unsafe {
            CloseHandle(a);
            CloseHandle(b);
        }
    }
}
