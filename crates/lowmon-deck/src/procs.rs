//! Süreçler (LM spek §9.4, §10): CPU delta, sıralama, korumalı süreçler, tarama ve sonlandırma.
//! lowmon-ui Süreçler sekmesi ve LowDeck telefonu (ADR-0009) aynı kodu kullanır.
//! Tarama `scan` (NtQuerySystemInformation, LM `topn.rs` ile aynı yöntem); izleyici varken 2 s'de bir.

use std::collections::HashMap;

/// Tarama aralığı: yalnız Süreçler sekmesi açık ve pencere küçültülmemişken.
pub const SCAN_MS: u64 = 2000;

/// Ham tarama kaydı.
#[derive(Debug, Clone)]
pub struct RawProc {
    pub pid: u32,
    /// CreationTime (FILETIME, 100 ns); pid ile birlikte kimlik → PID yeniden kullanımı karışmaz.
    pub ctime: i64,
    /// Kullanıcı + çekirdek CPU zamanı, 100 ns.
    pub cpu_100ns: u64,
    /// Private working set, bayt.
    pub ws_bytes: u64,
    /// Okunan + yazılan toplam bayt.
    pub io_bytes: u64,
    /// `io_bytes`'ın yazılan kısmı.
    pub write_bytes: u64,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub pid: u32,
    pub ctime: i64,
    pub name: String,
    /// Sistem kapasitesinin 0.01 %'u (10000 = tüm çekirdekler dolu).
    pub cpu: u16,
    pub ws_mb: u32,
    /// Disk ve aygıt G/Ç'si, KB/s (yumuşatılmış).
    pub io_kbps: u32,
    /// Başlangıçtan beri okunan + yazılan ve yalnız yazılan bayt.
    pub io_total: u64,
    pub written: u64,
    /// GPU, 0.01 % biriminde; `None` = süreç açılamadı. Yalnız arayüz doldurur (ADR-0089).
    pub gpu: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Cpu,
    Ram,
}

/// CPU yumuşatma (EMA, α = 0,3 ≈ son 3 örnek): gösterilen değer ve sıralama bununla → liste zıplamaz.
pub fn ema(prev: Option<u32>, v: u32) -> u32 {
    prev.map_or(v, |p| {
        let d = v as i64 - p as i64;
        // Tam sayı bölmesi küçük farkı yutar: her örnekte en az 1 ilerle (yoksa "3 KB/s" takılı kalır)
        let step = match d * 3 / 10 {
            0 => d.signum(),
            s => s,
        };
        (p as i64 + step) as u32
    })
}

/// Önceki örnek: sayaçlar ve yumuşatılmış değerler.
struct Prev {
    cpu_100ns: u64,
    io_bytes: u64,
    smooth: Option<(u32, u32)>,
}

/// Önceki taramanın sayaçları ve yumuşatılmış CPU / G/Ç; ölen süreçler her taramada düşer.
#[derive(Default)]
pub struct Tracker {
    prev: HashMap<(u32, i64), Prev>,
    prev_ms: Option<u64>,
}

impl Tracker {
    /// İlk taramada (ya da uzun aradan sonra `reset` ile) CPU 0 gösterilir; liste yine hemen dolar.
    pub fn update(
        &mut self,
        now_ms: u64,
        ncpu: u64,
        procs: Vec<RawProc>,
        sort: SortBy,
    ) -> Vec<Row> {
        let elapsed_ms = self.prev_ms.map_or(0, |p| now_ms.saturating_sub(p));
        let cap_100ns = elapsed_ms * 10_000 * ncpu.max(1);
        let mut next = HashMap::with_capacity(procs.len());
        let mut rows: Vec<Row> = procs
            .into_iter()
            .map(|p| {
                let key = (p.pid, p.ctime);
                // İlk ölçüm yumuşatılmaz (0'dan başlamasın); ilk taramada değer yok → None
                let smooth = match self.prev.get(&key) {
                    Some(old) if cap_100ns > 0 => {
                        let cpu = (p.cpu_100ns.saturating_sub(old.cpu_100ns))
                            .saturating_mul(10_000)
                            / cap_100ns;
                        let io = (p.io_bytes.saturating_sub(old.io_bytes)).saturating_mul(1000)
                            / elapsed_ms
                            / 1024;
                        Some((
                            ema(old.smooth.map(|s| s.0), cpu.min(10_000) as u32),
                            ema(old.smooth.map(|s| s.1), io.min(u32::MAX as u64) as u32),
                        ))
                    }
                    _ => None,
                };
                next.insert(
                    key,
                    Prev {
                        cpu_100ns: p.cpu_100ns,
                        io_bytes: p.io_bytes,
                        smooth,
                    },
                );
                let (cpu, io_kbps) = smooth.unwrap_or_default();
                Row {
                    pid: p.pid,
                    ctime: p.ctime,
                    name: p.name,
                    cpu: cpu as u16,
                    ws_mb: (p.ws_bytes >> 20) as u32,
                    io_kbps,
                    io_total: p.io_bytes,
                    written: p.write_bytes,
                    gpu: None,
                }
            })
            .collect();
        self.prev = next;
        self.prev_ms = Some(now_ms);
        sort_rows(&mut rows, sort);
        rows
    }

    /// Sekme kapanınca: bir sonraki açılışta eski delta ile yanlış CPU gösterilmesin.
    pub fn reset(&mut self) {
        self.prev.clear();
        self.prev_ms = None;
    }
}

pub fn sort_rows<R: std::borrow::Borrow<Row>>(rows: &mut [R], sort: SortBy) {
    rows.sort_by(|a, b| {
        let (a, b) = (a.borrow(), b.borrow());
        match sort {
            SortBy::Cpu => b.cpu.cmp(&a.cpu).then(b.ws_mb.cmp(&a.ws_mb)),
            SortBy::Ram => b.ws_mb.cmp(&a.ws_mb).then(b.cpu.cmp(&a.cpu)),
        }
    });
}

/// Arama: `f` küçük harf; boş → hepsi. Ad içerir ya da PID içerir.
pub fn matches(r: &Row, f: &str) -> bool {
    f.is_empty() || r.name.to_lowercase().contains(f) || r.pid.to_string().contains(f)
}

/// Sonlandırılamaz (spek §10 yasak liste): sistemi düşürür ya da oturumu kapatır.
pub fn protected(pid: u32, name: &str) -> bool {
    const DENY: [&str; 8] = [
        "csrss.exe",
        "wininit.exe",
        "smss.exe",
        "lsass.exe",
        "services.exe",
        "winlogon.exe",
        "system",
        "registry",
    ];
    pid == 0
        || pid == 4
        || pid == std::process::id()
        || DENY.iter().any(|d| name.eq_ignore_ascii_case(d))
}

/// Sonlandırma sonuç kodları (yükseltilmiş kopyanın `--kill` çıkışı ve LowDeck `KillResult.code`).
pub mod exit {
    pub const OK: i32 = 0;
    pub const FAILED: i32 = 1;
    /// Süreç yok ya da PID başka sürece geçmiş (CreationTime uyuşmuyor).
    pub const GONE: i32 = 2;
    pub const PROTECTED: i32 = 3;
    pub const DENIED: i32 = 5;
    /// UAC reddedildi / yükseltilmiş kopya başlatılamadı (ana kopyada üretilir).
    pub const CANCELLED: i32 = 1223;
}

#[cfg(windows)]
pub use sys::{kill, scan};

#[cfg(windows)]
mod sys {
    use super::{RawProc, exit};
    use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, FILETIME, HANDLE};
    use windows::Win32::System::Threading::{
        GetProcessTimes, IsProcessCritical, OpenProcess, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
        TerminateProcess,
    };

    /// Tek sistem çağrısıyla tüm süreçler (`lowmon_core::procs`, LM Top-N ile ortak). `buf` yeniden kullanılır.
    pub fn scan(buf: &mut Vec<u64>) -> Vec<RawProc> {
        let mut out = Vec::with_capacity(400);
        if lowmon_core::procs::snapshot(buf) {
            lowmon_core::procs::each(buf, |p| {
                out.push(RawProc {
                    pid: p.pid,
                    ctime: p.ctime,
                    cpu_100ns: p.cpu_100ns,
                    ws_bytes: p.ws_bytes,
                    io_bytes: p.io_bytes,
                    write_bytes: p.write_bytes,
                    name: String::from_utf16_lossy(p.name),
                })
            });
        }
        out
    }

    /// Handle'ı kapsam sonunda kapatır.
    struct Owned(HANDLE);
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: OpenProcess'ten alınan geçerli handle, bir kez kapatılır.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    fn file_name(h: HANDLE) -> String {
        let mut buf = [0u16; 512];
        let mut n = buf.len() as u32;
        // SAFETY: buf ve n eşleşiyor; fonksiyon n'e yazılan karakter sayısını koyar.
        let ok = unsafe {
            QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut n,
            )
        };
        if ok.is_err() {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..n as usize]);
        full.rsplit('\\').next().unwrap_or_default().to_string()
    }

    /// Spek §10 akışı: aç → CreationTime eşleşmesi (PID reuse) → yasak liste → TerminateProcess. Dönüş `exit::*`.
    pub fn kill(pid: u32, ctime: i64) -> i32 {
        // SAFETY: yalnız sayı argümanları; dönen handle Owned ile kapatılır.
        let h = match unsafe {
            OpenProcess(
                PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            )
        } {
            Ok(h) => Owned(h),
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => return exit::DENIED,
            Err(_) => return exit::GONE, // ERROR_INVALID_PARAMETER: süreç yok
        };
        let (mut c, mut x, mut k, mut u) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        // SAFETY: h geçerli; çıktılar yerel.
        if unsafe { GetProcessTimes(h.0, &mut c, &mut x, &mut k, &mut u) }.is_err() {
            return exit::FAILED;
        }
        let created = ((c.dwHighDateTime as u64) << 32 | c.dwLowDateTime as u64) as i64;
        if created != ctime {
            return exit::GONE;
        }
        if super::protected(pid, &file_name(h.0)) {
            return exit::PROTECTED;
        }
        // Windows'un kritik işaretlediği süreç (ör. bazı svchost'lar) kapanırsa mavi ekran
        let mut critical = windows::core::BOOL(0);
        // SAFETY: h geçerli ve sorgu hakkı var; çıktı yerel.
        if unsafe { IsProcessCritical(h.0, &mut critical) }.is_ok() && critical.as_bool() {
            return exit::PROTECTED;
        }
        // SAFETY: h PROCESS_TERMINATE hakkıyla açıldı.
        match unsafe { TerminateProcess(h.0, 1) } {
            Ok(()) => exit::OK,
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => exit::DENIED,
            Err(_) => exit::FAILED,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, ctime: i64, cpu_100ns: u64, ws_mb: u64) -> RawProc {
        RawProc {
            pid,
            ctime,
            cpu_100ns,
            ws_bytes: ws_mb << 20,
            // CPU sayacıyla aynı hızda büyüsün: testte G/Ç hızı elle hesaplanır
            io_bytes: cpu_100ns,
            write_bytes: 0,
            name: format!("p{pid}.exe"),
        }
    }

    #[test]
    fn cpu_delta_and_reuse() {
        let mut t = Tracker::default();
        // İlk tarama: CPU 0, RAM'e göre değil CPU'ya göre (eşitlikte RAM) sıralı
        let r = t.update(
            1_000,
            4,
            vec![p(10, 1, 0, 50), p(11, 1, 0, 80)],
            SortBy::Cpu,
        );
        assert_eq!(
            r.iter().map(|r| (r.pid, r.cpu)).collect::<Vec<_>>(),
            [(11, 0), (10, 0)]
        );
        // 2 s, 4 çekirdek → kapasite 80 000 000 × 100 ns; pid 10: 20 000 000 → %25
        // pid 11 yeniden kullanılmış (ctime farklı) → CPU 0
        let r = t.update(
            3_000,
            4,
            vec![p(10, 1, 20_000_000, 50), p(11, 2, 70_000_000, 80)],
            SortBy::Cpu,
        );
        assert_eq!((r[0].pid, r[0].cpu, r[0].ws_mb), (10, 2_500, 50));
        assert_eq!(r[0].io_kbps, 20_000_000 / 2 / 1024);
        assert_eq!((r[1].pid, r[1].cpu), (11, 0));
        let r = t.update(
            5_000,
            4,
            vec![p(10, 1, 20_000_000, 50), p(11, 2, 70_000_000, 80)],
            SortBy::Ram,
        );
        assert_eq!(r[0].pid, 11);
        t.reset();
        let r = t.update(9_000, 4, vec![p(10, 1, 99_000_000, 50)], SortBy::Cpu);
        assert_eq!(r[0].cpu, 0);
    }

    #[test]
    fn ema_smooths() {
        assert_eq!(ema(None, 500), 500);
        assert_eq!(ema(Some(1000), 0), 700);
        assert_eq!(ema(Some(0), 1000), 300);
        assert_eq!(ema(Some(10_000), 10_000), 10_000);
        assert_eq!(
            (ema(Some(3), 0), ema(Some(1), 0), ema(Some(0), 2)),
            (2, 0, 1)
        );
    }

    #[test]
    fn cpu_clamped() {
        let mut t = Tracker::default();
        t.update(0, 1, vec![p(1, 1, 0, 0)], SortBy::Cpu);
        let r = t.update(1_000, 1, vec![p(1, 1, u64::MAX, 0)], SortBy::Cpu);
        assert_eq!(r[0].cpu, 10_000);
    }

    #[test]
    fn search() {
        let r = Row {
            pid: 1234,
            ctime: 0,
            name: "Notepad.exe".into(),
            ..Default::default()
        };
        assert!(matches(&r, ""));
        assert!(matches(&r, "note"));
        assert!(matches(&r, "23"));
        assert!(!matches(&r, "chrome"));
    }

    #[test]
    fn deny_list() {
        assert!(protected(4, "System"));
        assert!(protected(0, "Idle"));
        assert!(protected(700, "LSASS.EXE"));
        assert!(protected(std::process::id(), "x.exe"));
        assert!(!protected(1234, "notepad.exe"));
    }
}
