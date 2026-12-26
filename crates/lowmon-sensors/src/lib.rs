//! `lowmon-sensors`: servisin ölçmediği sensörler, tray içinde okunur (ADR-0033).
//! Üç bağımsız kaynak; biri yoksa / hata verirse o alan `None`, diğerleri çalışır:
//! - GPU % ve °C: D3DKMT (Görev Yöneticisi'nin yolu; üretici DLL'i yok). Hibrit sistemde ayrık GPU,
//!   en yoğun motorun kullanımı. NVML denendi: aynı değer, ama sürece +19,8 MiB (ölçüm 2026-11-17)
//! - disk %: `IOCTL_DISK_PERFORMANCE` boşta / sorgu süresi farkı, en meşgul disk (ADR-0085)
//! - disk °C: `IOCTL_STORAGE_QUERY_PROPERTY` + `StorageDeviceTemperatureProperty`, en sıcak disk
//! - CPU °C: ACPI termal bölge, PDH sayacı. Spek §1 "PDH yok" kuralına ADR-0033 istisnası:
//!   yalnız bu sayaç, yalnız tray. Çip sıcaklığı değil, kaba olabilir. Termal bölgesi olmayan kartlarda
//!   (çoğu AMD masaüstü) servisin PawnIO ile okuyup paylaşılan belleğe yazdığı Tctl'den (ADR-0061); o da
//!   yoksa HWiNFO açıksa ve "Shared Memory Support" etkinse onun belleğinden (ADR-0048)
//!
//! Yükseltme gerekmez. Yalnız okunurken maliyet var: çağıran gösterge kapalıyken `read` çağırmaz.
pub mod log;
#[cfg(windows)]
mod power;
#[cfg(windows)]
mod win;

/// Bir okuma; `None` = kaynak yok ya da okunamadı.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    pub gpu_pct: Option<u32>,
    pub gpu_c: Option<i32>,
    /// İkinci adaptörün (hibritte tümleşik) kullanımı %.
    pub gpu2_pct: Option<u32>,
    pub cpu_c: Option<i32>,
    pub disk_c: Option<i32>,
    /// En meşgul fiziksel diskin aktif süresi, 0..100
    pub disk_pct: Option<u32>,
}

/// Açılacak kaynaklar (ölçümde ve ayarda tek tek kapatılabilsin).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sources {
    pub gpu: bool,
    pub cpu_temp: bool,
    pub disk_temp: bool,
    pub disk_pct: bool,
}

impl Default for Sources {
    fn default() -> Self {
        Self {
            gpu: true,
            cpu_temp: true,
            disk_temp: true,
            disk_pct: true,
        }
    }
}

#[cfg(windows)]
pub use power::CpuPower;
#[cfg(windows)]
pub use win::{GpuSample, ProcGpu, SecondGpu, Sensors, hybrid};

/// `D3DKMT_ADAPTERTYPE` bitleri (d3dkmthk.h).
pub const ADAPTER_SOFTWARE: u32 = 1 << 2;
const ADAPTER_RENDER: u32 = 1;
const ADAPTER_HYBRID_DISCRETE: u32 = 1 << 4;
const ADAPTER_HYBRID_INTEGRATED: u32 = 1 << 5;

/// Gösterilecek adaptör: ayrık (hibrit) GPU, yoksa ilk donanım adaptörü; yazılım aygıtları atlanır.
pub fn pick_adapter(types: &[u32]) -> Option<usize> {
    let hw = |t: &&u32| **t & ADAPTER_SOFTWARE == 0;
    types
        .iter()
        .position(|t| hw(&t) && t & ADAPTER_HYBRID_DISCRETE != 0)
        .or_else(|| types.iter().position(|t| hw(&t)))
}

/// İkinci seri: hibrit tümleşik GPU, yoksa çizim yapabilen başka bir donanım adaptörü.
pub fn second_adapter(types: &[u32], first: usize) -> Option<usize> {
    let ok = |&(i, t): &(usize, &u32)| {
        i != first && t & ADAPTER_SOFTWARE == 0 && t & ADAPTER_RENDER != 0
    };
    let all = || types.iter().enumerate().filter(ok);
    all()
        .find(|(_, t)| *t & ADAPTER_HYBRID_INTEGRATED != 0)
        .or_else(|| all().next())
        .map(|(i, _)| i)
}

/// En yoğun motorun çalışma süresi farkı / geçen süre (ikisi de 100 ns) → 0..100.
pub fn usage_pct(running_delta: i64, elapsed: f64) -> u32 {
    if elapsed <= 0.0 {
        return 0;
    }
    (100.0 * running_delta.max(0) as f64 / elapsed)
        .round()
        .min(100.0) as u32
}

/// Diskin aktif süresi (Görev Yöneticisi "Disk %"): iki `(IdleTime, QueryTime)` okuması (100 ns) →
/// 0..100. Sayaç ilerlemediyse `None`.
pub fn busy_pct(prev: (i64, i64), cur: (i64, i64)) -> Option<u32> {
    let query = cur.1.saturating_sub(prev.1);
    let idle = cur.0.saturating_sub(prev.0);
    (query > 0).then(|| usage_pct(query.saturating_sub(idle), query as f64))
}

/// PDH termal bölge değeri Kelvin; makul aralık dışı (0, bozuk bölge) → `None`.
pub fn kelvin_to_c(k: f64) -> Option<i32> {
    let c = k - 273.15;
    (1.0..150.0).contains(&c).then(|| c.round() as i32)
}

/// `STORAGE_TEMPERATURE_DATA_DESCRIPTOR`: 24 bayt başlık (`InfoCount` u16 @12), ardından 16 baytlık
/// `STORAGE_TEMPERATURE_INFO` girdileri (`Temperature` i16 °C @2). En sıcak sensör.
pub fn parse_disk_temp(buf: &[u8]) -> Option<i32> {
    let count = u16::from_le_bytes(buf.get(12..14)?.try_into().ok()?) as usize;
    (0..count)
        .filter_map(|i| {
            let at = 24 + 16 * i + 2;
            Some(i16::from_le_bytes(buf.get(at..at + 2)?.try_into().ok()?) as i32)
        })
        // 0 ve altı: sensör bildirilmiyor (bazı sürücüler boş girdi döndürür)
        .filter(|&t| t > 0)
        .max()
}

// ---------------- Servisin PawnIO okuması (ACPI termal bölge yoksa CPU °C; ADR-0061) ----------------

/// Değer bu kadar eskiyse gösterilmez: servis en uzun örnekleme aralığında (60 s) bir yazar.
const SVC_MAX_AGE_MS: u64 = 65_000;

/// Servisin yazdığı (tick ms, °C) → °C. Bayat, hiç yazılmamış (tick 0), NaN ya da -20..150 dışı → `None`.
pub fn svc_value(tick: u64, c: f32, now: u64) -> Option<i32> {
    (tick != 0 && now.saturating_sub(tick) <= SVC_MAX_AGE_MS && (-20.0..150.0).contains(&c))
        .then(|| c.round() as i32)
}

// ---------------- HWiNFO paylaşılan belleği (ACPI ve PawnIO değer vermezse CPU °C; issue #101) ----------------
// Düzen: HWiNFO SDK `HWiNFO_SENSORS_SHARED_MEM2` (paketli). Başlık: imza @0, okuma bölümü konumu @32,
// öğe boyu @36, öğe sayısı @40 (44 bayt). Okuma öğesi: tür @0 (1 = sıcaklık), özgün etiket char[128] @12,
// birim char[16] @268, güncel değer f64 @284.

/// Başlık imzası "HWiS"
const HW_SIG: u32 = 0x5369_5748;
const HW_TYPE: usize = 0;
const HW_LABEL: usize = 12;
const HW_UNIT: usize = 268;
const HW_VALUE: usize = 284;
/// Aranan satırlar, öncelik sırasıyla: AMD Tctl/Tdie, Intel paket. Özgün etiket: arayüz dilinden bağımsız.
const HW_LABELS: [&[u8]; 2] = [b"CPU (Tctl/Tdie)", b"CPU Package"];

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// `i`. okuma öğesi `label` etiketli bir sıcaklıksa değeri (°C).
fn hw_value(view: &[u8], off: usize, size: usize, i: usize, label: &[u8]) -> Option<f64> {
    let e = view.get(off + i * size..off + (i + 1) * size)?;
    if u32_at(e, HW_TYPE)? != 1 {
        return None;
    }
    let name = &e[HW_LABEL..HW_LABEL + 128];
    if &name[..name.iter().position(|&c| c == 0).unwrap_or(128)] != label {
        return None;
    }
    let v = f64::from_le_bytes(e[HW_VALUE..HW_VALUE + 8].try_into().ok()?);
    let v = if e[HW_UNIT..HW_UNIT + 16].contains(&b'F') {
        (v - 32.0) * 5.0 / 9.0
    } else {
        v
    };
    v.is_finite().then_some(v)
}

/// HWiNFO belleğinden CPU °C. `view`: eşlenen bölgenin tamamı (başlık konumları bununla sınırlanır).
/// `found`: son bulunan (öğe sırası, `HW_LABELS` indeksi); tutmazsa baştan aranır.
/// İmza / boyut tutarsız, satır yok ya da değer -20..150 °C dışında → `None`.
pub fn hwinfo_cpu_c(view: &[u8], found: &mut Option<(usize, usize)>) -> Option<i32> {
    if u32_at(view, 0)? != HW_SIG as usize {
        return None;
    }
    let (off, size, n) = (u32_at(view, 32)?, u32_at(view, 36)?, u32_at(view, 40)?);
    if size < HW_VALUE + 8 || n > 4096 {
        return None;
    }
    let hit = found
        .and_then(|(i, l)| hw_value(view, off, size, i, HW_LABELS[l]))
        .or_else(|| {
            *found = None;
            for (l, label) in HW_LABELS.iter().enumerate() {
                for i in 0..n {
                    if let Some(v) = hw_value(view, off, size, i, label) {
                        *found = Some((i, l));
                        return Some(v);
                    }
                }
            }
            None
        })?;
    (-20.0..150.0).contains(&hit).then(|| hit.round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sahte HWiNFO belleği: (tür, etiket, birim, değer) öğeleri, SDK düzeninde.
    fn hw_mem(items: &[(u32, &str, &str, f64)]) -> Vec<u8> {
        const SIZE: usize = 316;
        let mut b = vec![0u8; 64 + SIZE * items.len()];
        b[0..4].copy_from_slice(&HW_SIG.to_le_bytes());
        b[32..36].copy_from_slice(&64u32.to_le_bytes());
        b[36..40].copy_from_slice(&(SIZE as u32).to_le_bytes());
        b[40..44].copy_from_slice(&(items.len() as u32).to_le_bytes());
        for (i, (t, label, unit, v)) in items.iter().enumerate() {
            let e = 64 + SIZE * i;
            b[e..e + 4].copy_from_slice(&t.to_le_bytes());
            b[e + HW_LABEL..e + HW_LABEL + label.len()].copy_from_slice(label.as_bytes());
            b[e + HW_UNIT..e + HW_UNIT + unit.len()].copy_from_slice(unit.as_bytes());
            b[e + HW_VALUE..e + HW_VALUE + 8].copy_from_slice(&v.to_le_bytes());
        }
        b
    }

    #[test]
    fn svc_shm() {
        let now = 100_000;
        assert_eq!(svc_value(now - 1_000, 61.6, now), Some(62));
        // bayat (servis duraklatıldı / takıldı), hiç yazılmamış, okunamadı, aralık dışı
        assert_eq!(svc_value(now - 70_000, 61.6, now), None);
        assert_eq!(svc_value(0, 0.0, now), None);
        assert_eq!(svc_value(now, f32::NAN, now), None);
        assert_eq!(svc_value(now, 200.0, now), None);
    }

    #[test]
    fn hwinfo_cpu() {
        let mut found = None;
        // Ryzen: Tctl/Tdie, aynı adlı ama sıcaklık olmayan satır atlanır
        let m = hw_mem(&[
            (2, "CPU (Tctl/Tdie)", "V", 1.2),
            (1, "Motherboard", "C", 30.0),
            (1, "CPU (Tctl/Tdie)", "C", 61.6),
        ]);
        assert_eq!(hwinfo_cpu_c(&m, &mut found), Some(62));
        assert_eq!(found, Some((2, 0)));
        // önbellekteki sıra tutmazsa yeniden aranır; Intel paketi, °F
        let m = hw_mem(&[(1, "CPU Package", "F", 140.0)]);
        assert_eq!(hwinfo_cpu_c(&m, &mut found), Some(60));
        assert_eq!(found, Some((0, 1)));
        // Tctl/Tdie paketin önünde
        let m = hw_mem(&[
            (1, "CPU Package", "C", 50.0),
            (1, "CPU (Tctl/Tdie)", "C", 70.0),
        ]);
        assert_eq!(hwinfo_cpu_c(&m, &mut None), Some(70));
        // aralık dışı, satır yok, imza bozuk, bölge kesik
        assert_eq!(
            hwinfo_cpu_c(&hw_mem(&[(1, "CPU Package", "C", 200.0)]), &mut None),
            None
        );
        assert_eq!(
            hwinfo_cpu_c(&hw_mem(&[(1, "GPU", "C", 50.0)]), &mut None),
            None
        );
        let mut bad = hw_mem(&[(1, "CPU Package", "C", 50.0)]);
        bad[0] = b'D';
        assert_eq!(hwinfo_cpu_c(&bad, &mut None), None);
        let m = hw_mem(&[(1, "CPU Package", "C", 50.0)]);
        assert_eq!(hwinfo_cpu_c(&m[..200], &mut None), None);
        assert_eq!(hwinfo_cpu_c(&[], &mut None), None);
    }

    #[test]
    fn adapter_choice() {
        let (render, post, sw, disc, integ) = (1, 1 << 3, ADAPTER_SOFTWARE, 1 << 4, 1 << 5);
        // bu PC: AMD tümleşik, NVIDIA ayrık, Basic Render
        assert_eq!(
            pick_adapter(&[render | post | integ, render | disc, render | sw]),
            Some(1)
        );
        // tek GPU'lu masaüstü
        assert_eq!(pick_adapter(&[render | sw, render | post]), Some(1));
        assert_eq!(pick_adapter(&[render | sw]), None);
        assert_eq!(pick_adapter(&[]), None);
    }

    #[test]
    fn usage() {
        assert_eq!(usage_pct(5_000_000, 20_000_000.0), 25);
        assert_eq!(usage_pct(30_000_000, 20_000_000.0), 100);
        assert_eq!(usage_pct(-5, 20_000_000.0), 0);
        assert_eq!(usage_pct(5, 0.0), 0);
    }

    #[test]
    fn busy() {
        assert_eq!(busy_pct((0, 0), (15, 20)), Some(25));
        // boşta süre pencereden uzun / geriye giden sayaç → aralıkta kalır
        assert_eq!(busy_pct((0, 0), (30, 20)), Some(0));
        assert_eq!(busy_pct((50, 0), (0, 20)), Some(100));
        assert_eq!(busy_pct((0, 20), (5, 20)), None);
    }

    #[test]
    fn kelvin() {
        assert_eq!(kelvin_to_c(348.0), Some(75));
        assert_eq!(kelvin_to_c(338.05), Some(65));
        assert_eq!(kelvin_to_c(0.0), None);
        assert_eq!(kelvin_to_c(273.15), None);
        assert_eq!(kelvin_to_c(5000.0), None);
    }

    #[test]
    fn disk_descriptor() {
        // Gerçek yanıt düzeni (Micron NVMe, 2026-11-17): 2 sensör, 35 °C ve 41 °C
        let mut b = vec![0u8; 56];
        b[12] = 2;
        b[26..28].copy_from_slice(&35i16.to_le_bytes());
        b[42..44].copy_from_slice(&41i16.to_le_bytes());
        assert_eq!(parse_disk_temp(&b), Some(41));
        // ikinci girdi tampon dışında → yalnız ilki
        assert_eq!(parse_disk_temp(&b[..40]), Some(35));
        b[12] = 0;
        assert_eq!(parse_disk_temp(&b), None);
        assert_eq!(parse_disk_temp(&[0; 8]), None);
        // boş girdi (0 °C) sayılmaz
        let mut z = vec![0u8; 40];
        z[12] = 1;
        assert_eq!(parse_disk_temp(&z), None);
    }
}
