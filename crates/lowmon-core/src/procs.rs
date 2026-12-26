//! Süreç anlık görüntüsü: tek `NtQuerySystemInformation(SystemProcessInformation)` çağrısı, süreç açmadan
//! (spek §4). lowmon-svc Top-N ve lowmon-deck Süreçler (ADR-0009) aynı kodu kullanır.
use windows_sys::{
    Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation},
    Win32::{
        Foundation::STATUS_INFO_LENGTH_MISMATCH,
        System::WindowsProgramming::SYSTEM_PROCESS_INFORMATION as Spi,
    },
};

/// `Reserved1` içindeki belgelenmemiş ama sabit alanlar (ntddk SYSTEM_PROCESS_INFORMATION).
const OFF_PRIVATE_WS: usize = 0;
const OFF_CREATE_TIME: usize = 24;
const OFF_USER_TIME: usize = 32;
const OFF_KERNEL_TIME: usize = 40;

/// Görüntüdeki bir süreç; `name` tampona bakar (String yalnız gerekince üretilir).
pub struct Proc<'a> {
    pub pid: u32,
    /// CreationTime (FILETIME, 100 ns); pid ile birlikte kimlik → PID yeniden kullanımı karışmaz.
    pub ctime: i64,
    /// Kullanıcı + çekirdek CPU zamanı, 100 ns.
    pub cpu_100ns: u64,
    /// Private working set, bayt.
    pub ws_bytes: u64,
    /// Başlangıçtan beri okunan + yazılan bayt (dosya ve aygıt; önbellekten okunan dahil).
    pub io_bytes: u64,
    /// `io_bytes`'ın yazılan kısmı.
    pub write_bytes: u64,
    /// UTF-16 görüntü adı; System gibi adsız süreçlerde boş.
    pub name: &'a [u16],
}

fn field(r: &[u8; 48], off: usize) -> u64 {
    u64::from_le_bytes(r[off..off + 8].try_into().unwrap_or_default())
}

/// `buf`'u doldurur. u64 → 8 bayt hizalı; gereken boyutun ×1.25'i ayrılır (boş tamponda çağrı boyutu
/// söyler), küçülmez. Hata → `false`.
pub fn snapshot(buf: &mut Vec<u64>) -> bool {
    loop {
        let mut len = 0u32;
        // SAFETY: buf bayt boyutuyla birlikte veriliyor.
        let st = unsafe {
            NtQuerySystemInformation(
                SystemProcessInformation,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                &mut len,
            )
        };
        if st != STATUS_INFO_LENGTH_MISMATCH {
            return st >= 0;
        }
        // Sabit bir ilk blok ya da geniş pay servisin belleğinde kalıcı yer tutar (heap geri vermez)
        // 4096 tabanı: boyut 0 bildirilirse boş tamponla döngüde kalınmasın
        *buf = vec![0; ((len as usize).max(buf.len() * 8).max(4096) * 5 / 4).div_ceil(8)];
    }
}

/// Başarılı `snapshot` sonrası `buf`'taki her süreç için `f` (pid 0 = Idle hariç).
pub fn each<'a>(buf: &'a [u64], mut f: impl FnMut(Proc<'a>)) {
    if buf.is_empty() {
        return;
    }
    let base = buf.as_ptr().cast::<u8>();
    let mut off = 0usize;
    loop {
        // SAFETY: çekirdek kayıtları 8 bayt hizalı yazar; off NextEntryOffset zinciriyle buffer içinde kalır.
        let p = unsafe { &*base.add(off).cast::<Spi>() };
        let pid = p.UniqueProcessId as usize as u32;
        if pid != 0 {
            let r = &p.Reserved1;
            let name = if p.ImageName.Buffer.is_null() {
                &[][..]
            } else {
                // SAFETY: ImageName.Buffer aynı buffer içinde, Length bayt cinsinden.
                unsafe {
                    std::slice::from_raw_parts(p.ImageName.Buffer, p.ImageName.Length as usize / 2)
                }
            };
            f(Proc {
                pid,
                ctime: field(r, OFF_CREATE_TIME) as i64,
                cpu_100ns: field(r, OFF_USER_TIME) + field(r, OFF_KERNEL_TIME),
                ws_bytes: field(r, OFF_PRIVATE_WS),
                // Reserved7 = IO_COUNTERS: [3] ReadTransferCount, [4] WriteTransferCount
                io_bytes: (p.Reserved7[3] as u64).saturating_add(p.Reserved7[4] as u64),
                write_bytes: p.Reserved7[4] as u64,
                name,
            });
        }
        if p.NextEntryOffset == 0 {
            break;
        }
        off += p.NextEntryOffset as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sees_own_process() {
        let mut buf = Vec::new();
        assert!(snapshot(&mut buf));
        let me = std::process::id();
        let mut found = false;
        each(&buf, |p| {
            if p.pid == me {
                found = String::from_utf16_lossy(p.name).contains("lowmon_core") && p.ctime > 0;
            }
        });
        assert!(found);
    }

    #[test]
    fn own_io_grows() {
        let io = |buf: &mut Vec<u64>| {
            assert!(snapshot(buf));
            let mut v = 0;
            each(buf, |p| {
                if p.pid == std::process::id() {
                    v = p.io_bytes;
                }
            });
            v
        };
        let mut buf = Vec::new();
        let before = io(&mut buf);
        let f = std::env::temp_dir().join(format!("lowmon-core-io-{}", std::process::id()));
        std::fs::write(&f, vec![7u8; 1 << 20]).unwrap();
        std::fs::remove_file(&f).unwrap();
        assert!(io(&mut buf) >= before + (1 << 20));
    }
}
