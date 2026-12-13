//! AMD Zen CPU °C (Tctl): PawnIO sürücüsüyle SMN okuması, paylaşılan belleğe yazılır (ADR-0061).
//! Servis LocalService: PawnIO aygıt DACL'ına `NT SERVICE\LowMonitor` eklenmiş olmalı (yoksa erişim
//! reddi → özellik kapalı). Tray değeri `Global\LowMonitorCpuTemp`'ten okur.
//! PawnIO kurulu değilse ya da işlemci AMD Family 17h–1Ah değilse `open` `None` döner, servis aynen çalışır.
use crate::security::wide;
use std::ptr;
use windows_sys::Win32::{
    Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE},
    Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
    System::{
        IO::DeviceIoControl,
        Memory::{
            CreateFileMappingW, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
            PAGE_READWRITE, UnmapViewOfFile,
        },
        SystemInformation::GetTickCount64,
        Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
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
            // shortcut: mutex'i yönetici olarak çalışan başka araç oluşturduysa LocalService açamayabilir;
            // o zaman mutex'siz okunur (çakışmada tek okuma bozulur, aralık süzgecine takılır).
            t.pci = CreateMutexW(ptr::null(), 0, wide(r"Global\Access_PCI").as_ptr());
            let mut sd = ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide(SHM_SDDL).as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                ptr::null_mut(),
            ) == 0
            {
                return None;
            }
            let sa = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd,
                bInheritHandle: 0,
            };
            t.shm = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                &sa,
                PAGE_READWRITE,
                0,
                16,
                wide(SHM_NAME).as_ptr(),
            );
            windows_sys::Win32::Foundation::LocalFree(sd);
            if t.shm.is_null() {
                return None;
            }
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

    /// Belleğe [tick ms: u64][°C: f32] yazar; okunamazsa °C NaN (tray `None` gösterir).
    pub fn update(&mut self) {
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
            for h in [self.shm, self.pci] {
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
}
