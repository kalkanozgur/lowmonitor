//! İşlemci paketinin gücü (W): Windows'un enerji sayacı arayüzü (EMI v2, RAPL "PKG" kanalı; ADR-0100).
//! PDH yok, yükseltme gerekmez. Sayaç birikimlidir: güç, iki okuma arasındaki farktan.
use std::ptr;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CR_SUCCESS,
};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Power::{
    EMI_VERSION_V2, GUID_DEVICE_ENERGY_METER, IOCTL_EMI_GET_MEASUREMENT, IOCTL_EMI_GET_METADATA,
    IOCTL_EMI_GET_METADATA_SIZE, IOCTL_EMI_GET_VERSION,
};

pub struct CpuPower {
    dev: HANDLE,
    channel: usize,
    /// Ölçüm yanıtı: kanal başına (enerji pWh, zaman 100 ns)
    buf: Vec<u8>,
    last: Option<(u64, u64)>,
}

impl CpuPower {
    /// PKG kanalı olan ilk enerji sayacı; yoksa `None`.
    pub fn open() -> Option<Self> {
        interfaces().into_iter().find_map(|path| {
            // SAFETY: yol NUL sonlu; tutamaç `Drop`'ta kapanır.
            let dev = unsafe {
                CreateFileW(
                    path.as_ptr(),
                    GENERIC_READ,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    ptr::null(),
                    OPEN_EXISTING,
                    0,
                    ptr::null_mut(),
                )
            };
            if dev == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut me = Self {
                dev,
                channel: 0,
                buf: Vec::new(),
                last: None,
            };
            let mut version = [0u8; 2];
            me.query(IOCTL_EMI_GET_VERSION, &mut version)?;
            if u32::from(u16::from_le_bytes(version)) != EMI_VERSION_V2 {
                return None;
            }
            let mut size = [0u8; 4];
            me.query(IOCTL_EMI_GET_METADATA_SIZE, &mut size)?;
            let mut meta = vec![0u8; u32::from_le_bytes(size).min(1 << 16) as usize];
            let n = me.query(IOCTL_EMI_GET_METADATA, &mut meta)?;
            let count;
            (me.channel, count) = package_channel(&meta[..n])?;
            me.buf = vec![0; count * 16];
            me.read(); // başlangıç noktası
            Some(me)
        })
    }

    /// Önceki okumadan bu yana ortalama güç, W.
    pub fn read(&mut self) -> Option<f32> {
        let mut buf = std::mem::take(&mut self.buf);
        let n = self.query(IOCTL_EMI_GET_MEASUREMENT, &mut buf);
        let at = |i: usize| Some(u64::from_le_bytes(buf.get(i..i + 8)?.try_into().ok()?));
        let now = n
            .filter(|n| *n >= (self.channel + 1) * 16)
            .and_then(|_| Some((at(self.channel * 16)?, at(self.channel * 16 + 8)?)));
        self.buf = buf;
        let prev = std::mem::replace(&mut self.last, now);
        watts(prev?, now?)
    }

    fn query(&self, code: u32, out: &mut [u8]) -> Option<usize> {
        let mut ret = 0u32;
        // SAFETY: açık tutamaç; çıkış tamponu boyutuyla veriliyor, giriş yok.
        let ok = unsafe {
            DeviceIoControl(
                self.dev,
                code,
                ptr::null(),
                0,
                out.as_mut_ptr().cast(),
                out.len() as u32,
                &mut ret,
                ptr::null_mut(),
            )
        };
        (ok != 0).then_some(ret as usize)
    }
}

impl Drop for CpuPower {
    fn drop(&mut self) {
        // SAFETY: `open`'da alınan tutamaç, bir kez kapanır.
        unsafe { CloseHandle(self.dev) };
    }
}

/// Takılı enerji sayaçlarının aygıt yolları (NUL sonlu).
fn interfaces() -> Vec<Vec<u16>> {
    let mut len = 0u32;
    // SAFETY: GUID sabit; tampon az önce sorulan boyutta.
    let list = unsafe {
        if CM_Get_Device_Interface_List_SizeW(
            &mut len,
            &GUID_DEVICE_ENERGY_METER,
            ptr::null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        ) != CR_SUCCESS
        {
            return Vec::new();
        }
        let mut list = vec![0u16; len as usize];
        if CM_Get_Device_Interface_ListW(
            &GUID_DEVICE_ENERGY_METER,
            ptr::null(),
            list.as_mut_ptr(),
            len,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        ) != CR_SUCCESS
        {
            return Vec::new();
        }
        list
    };
    list.split(|c| *c == 0)
        .filter(|p| !p.is_empty())
        .map(|p| p.iter().copied().chain(Some(0)).collect())
        .collect()
}

/// EMI v2 meta verisi: (adı `_PKG` ile biten kanalın sırası, kanal sayısı).
/// Düzen (emi.h): OEM `[u16; 16]`, model `[u16; 16]`, sürüm u16, kanal sayısı u16; sonra kanal başına
/// birim i32 (0 = pWh), ad boyu u16 (bayt), ad.
fn package_channel(meta: &[u8]) -> Option<(usize, usize)> {
    let u16_at = |i: usize| Some(u16::from_le_bytes(meta.get(i..i + 2)?.try_into().ok()?));
    let count = usize::from(u16_at(66)?);
    let mut at = 68;
    for i in 0..count {
        let unit = meta.get(at..at + 4)?;
        let len = usize::from(u16_at(at + 4)?);
        let name: Vec<u16> = meta
            .get(at + 6..at + 6 + len)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .take_while(|c| *c != 0)
            .collect();
        if unit == [0; 4] && String::from_utf16_lossy(&name).ends_with("_PKG") {
            return Some((i, count));
        }
        at += 6 + len;
    }
    None
}

/// `(pWh, 100 ns)` farkından W. Sayaç geri giderse (uyku) ya da aralık 0,1 s altındaysa `None`.
fn watts(a: (u64, u64), b: (u64, u64)) -> Option<f32> {
    let (e, t) = (b.0.checked_sub(a.0)?, b.1.checked_sub(a.1)?);
    // 1 pWh = 3,6e-9 J; 100 ns = 1e-7 s
    (t >= 1_000_000).then(|| (e as f64 / t as f64 * 0.036) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_metadata() {
        let mut meta = vec![0u8; 66];
        meta.extend(2u16.to_le_bytes());
        for name in ["RAPL_Package0_Core0_CORE\0", "RAPL_Package0_PKG\0"] {
            let n: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            meta.extend(0i32.to_le_bytes());
            meta.extend((n.len() as u16).to_le_bytes());
            meta.extend(n);
        }
        assert_eq!(package_channel(&meta), Some((1, 2)));
        // Kesik veri ve boş yanıt
        assert_eq!(package_channel(&meta[..meta.len() - 4]), None);
        assert_eq!(package_channel(&[]), None);
    }

    #[test]
    fn energy_to_watts() {
        // 10 W × 2 s = 20 J = 20 / 3,6e-9 pWh
        let w = watts((0, 0), (5_555_555_556, 20_000_000)).unwrap();
        assert!((w - 10.0).abs() < 0.01, "{w}");
        assert_eq!(watts((5, 0), (4, 10)), None);
        assert_eq!(watts((5, 10), (6, 10)), None);
    }

    /// Gerçek donanım: `cargo test -p lowmon-sensors cpu_power -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cpu_power_live() {
        let t = std::time::Instant::now();
        let mut p = CpuPower::open().expect("enerji sayacı yok");
        println!("açılış {:?}", t.elapsed());
        for _ in 0..5 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let t = std::time::Instant::now();
            let w = p.read();
            println!("{w:?} W, {:?}", t.elapsed());
        }
    }
}
