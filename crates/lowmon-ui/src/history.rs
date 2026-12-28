//! Canlı sekmesi 5 dk geçmişi (LM spek §9): sabit kapasiteli ring buffer + grafik noktaları (ADR-0054).
//! Nokta `Vec`'i çağıran tarafından yeniden kullanılır.

/// Taşındı: `lowmon_sensors::log::buckets` (LowDeck ADR-0009, deck de kullanır).
pub use lowmon_sensors::log::buckets as temp_buckets;

/// Pencere = kapasite: deck 1 Hz push eder → 300 örnek = 5 dk.
pub const WINDOW_S: u64 = 300;
const CAP: usize = WINDOW_S as usize;
/// Ardışık iki örnek arası bundan büyükse çizgi kopar (küçültme/kopma boşluğu; mock 2 s'de bir).
const GAP_S: u64 = 5;
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Sample {
    pub ts_s: u64,
    /// Toplam CPU, 0..10000 (%·100).
    pub cpu: u16,
    /// RAM doluluk, 0..1.
    pub ram: f32,
    pub dr: u32,
    pub dw: u32,
    pub rx: u32,
    pub tx: u32,
    /// Son tray sensör okuması (`TOPIC_SENSORS`); `None` = yok / okunamadı.
    pub cpu_c: Option<i16>,
    pub gpu_pct: Option<u8>,
    pub gpu_c: Option<i16>,
    /// İkinci adaptör (hibritte tümleşik); arayüz kendi okur, sensör mesajında yok (ADR-0099)
    pub gpu2_pct: Option<u8>,
    pub disk_c: Option<i16>,
}

pub struct History {
    buf: [Sample; CAP],
    /// Sonraki yazılacak indeks.
    head: usize,
    len: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            buf: [Sample::default(); CAP],
            head: 0,
            len: 0,
        }
    }
}

impl History {
    pub fn push(&mut self, s: Sample) {
        self.buf[self.head] = s;
        self.head = (self.head + 1) % CAP;
        self.len = (self.len + 1).min(CAP);
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Kayıttan gelen eski örneklerle boşlukları doldurur; eldeki örnek kalır, yalnız eksik sensörü tamamlanır.
    /// Eldekilerin arasına (`GAP_S`'ten yakın) örnek girmez: kayıttaki sıcaklık / GPU dakikalık ortalamadır,
    /// 2 s'de bir gelen canlı değerlerle sırayla dizilince çizgi testere dişi oluyordu.
    pub fn merge(&mut self, old: impl IntoIterator<Item = Sample>) {
        let have: std::collections::BTreeMap<u64, Sample> =
            self.iter().map(|s| (s.ts_s, *s)).collect();
        let mut m = have.clone();
        for o in old {
            let near = o.ts_s.saturating_sub(GAP_S - 1)..o.ts_s + GAP_S;
            if let Some(s) = m.get_mut(&o.ts_s) {
                s.cpu_c = s.cpu_c.or(o.cpu_c);
                s.gpu_pct = s.gpu_pct.or(o.gpu_pct);
                s.gpu_c = s.gpu_c.or(o.gpu_c);
                s.gpu2_pct = s.gpu2_pct.or(o.gpu2_pct);
                s.disk_c = s.disk_c.or(o.disk_c);
            } else if have.range(near).next().is_none() {
                m.insert(o.ts_s, o);
            }
        }
        self.clear();
        m.into_values().for_each(|s| self.push(s));
    }

    /// Eskiden yeniye.
    pub fn iter(&self) -> impl Iterator<Item = &Sample> {
        let start = (self.head + CAP - self.len) % CAP;
        (0..self.len).map(move |i| &self.buf[(start + i) % CAP])
    }

    /// Penceredeki (son `WINDOW_S`) örnekler.
    fn recent(&self, now_s: u64) -> impl Iterator<Item = &Sample> {
        self.iter()
            .filter(move |s| now_s.saturating_sub(s.ts_s) <= WINDOW_S)
    }

    /// Grafiğin `x` oranındaki (0 = 5 dk önce, 1 = şimdi) en yakın örnek; sağ kenar = son örnek.
    /// `GAP_S`'ten uzaksa (çizgi boşluğu) `None`.
    pub fn at(&self, frac: f32) -> Option<&Sample> {
        let now = self.iter().last()?.ts_s;
        let t = now as f32 - WINDOW_S as f32 * (1.0 - frac.clamp(0.0, 1.0));
        self.recent(now)
            .min_by(|a, b| {
                (a.ts_s as f32 - t)
                    .abs()
                    .total_cmp(&(b.ts_s as f32 - t).abs())
            })
            .filter(|s| (s.ts_s as f32 - t).abs() <= GAP_S as f32)
    }

    /// Penceredeki en büyük değer (oto-ölçek için).
    pub fn max(&self, now_s: u64, f: impl Fn(&Sample) -> u32) -> u32 {
        self.recent(now_s).map(f).max().unwrap_or(0)
    }

    /// Grafik noktaları: x ∈ 0..1 zaman (sağ kenar = şimdi), y = `f` (0..1). Boşlukta ya da `f` `None`
    /// dönünce araya `None` (çizgi kopar).
    pub fn points(
        &self,
        now_s: u64,
        f: impl Fn(&Sample) -> Option<f32>,
        out: &mut Vec<crate::chart::Pt>,
    ) {
        out.clear();
        let mut prev: Option<u64> = None;
        for s in self.recent(now_s) {
            let Some(v) = f(s) else {
                prev = None;
                continue;
            };
            // Zaman boşluğu ya da önceki `None` sonrası yeni parça
            let gap = prev.is_none_or(|p| s.ts_s.saturating_sub(p) > GAP_S);
            if gap && !out.is_empty() {
                out.push(None);
            }
            let x = 1.0 - now_s.saturating_sub(s.ts_s).min(WINDOW_S) as f32 / WINDOW_S as f32;
            out.push(Some((x, v)));
            prev = Some(s.ts_s);
        }
    }
}

/// Disk/ağ ölçeği (KB/s): 1024·{1, 2, 5}·10^k, en az 1024 (= "1.0M"; boşta gürültü tepe gibi görünmesin).
/// 1024 tabanı `rate()` etiketini yuvarlak tutar: 2.0M, 5.0M, 10.0M, 1.0G…
pub fn nice_scale(max_kbps: u32) -> u32 {
    let mut base: u32 = 1024;
    loop {
        for m in [1, 2, 5] {
            let v = base.saturating_mul(m);
            if v >= max_kbps || v == u32::MAX {
                return v;
            }
        }
        base = base.saturating_mul(10);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(ts_s: u64, cpu: u16) -> Sample {
        Sample {
            ts_s,
            cpu,
            ..Default::default()
        }
    }

    fn cpu(s: &Sample) -> Option<f32> {
        Some(s.cpu as f32 / 10_000.0)
    }

    #[test]
    fn ring_wraps() {
        let mut h = History::default();
        for t in 0..305 {
            h.push(s(t, 0));
        }
        let ts: Vec<u64> = h.iter().map(|s| s.ts_s).collect();
        assert_eq!(ts.len(), 300);
        assert_eq!((ts[0], ts[299]), (5, 304));
        assert!(ts.windows(2).all(|w| w[0] < w[1]));
        h.clear();
        assert_eq!(h.iter().count(), 0);
    }

    #[test]
    fn merge_fills_and_keeps_live() {
        let mut h = History::default();
        h.push(s(1000, 7));
        h.push(s(1001, 7));
        h.merge((700..1001).map(|t| s(t, 1)));
        let v: Vec<(u64, u16)> = h.iter().map(|s| (s.ts_s, s.cpu)).collect();
        assert_eq!(v.len(), 298); // canlı örneğin 4 s yakınına konmaz
        assert_eq!((v[0], v[295]), ((700, 1), (995, 1)));
        assert_eq!((v[296], v[297]), ((1000, 7), (1001, 7)));
        h.push(s(1002, 9));
        assert_eq!(h.iter().last().map(|s| s.ts_s), Some(1002));
    }

    /// Canlı örnekler 2 s'de bir: dakikalık ortalama araya girmez, boşluk çizgi kopmadan dolar.
    #[test]
    fn merge_does_not_interleave_averages() {
        let t = |ts_s, c| Sample {
            cpu_c: c,
            ..s(ts_s, 0)
        };
        let mut h = History::default();
        for ts in (1000..1020).step_by(2).chain((1080..1100).step_by(2)) {
            h.push(t(ts, Some(90)));
        }
        h.push(t(1100, None)); // sensör okuması henüz yoktu
        h.merge((1000..=1100).map(|ts| t(ts, Some(70))));
        let live = |v: &Sample| v.ts_s < 1020 || (1080..1100).contains(&v.ts_s);
        assert!(h.iter().filter(|v| live(v)).all(|v| v.cpu_c == Some(90)));
        assert_eq!(h.iter().last().and_then(|v| v.cpu_c), Some(70));
        let mut out = Vec::new();
        h.points(1100, |v| v.cpu_c.map(f32::from), &mut out);
        assert!(out.iter().all(Option::is_some), "çizgi koptu");
        // İkinci doldurma hiçbir şeyi değiştirmez
        let n = h.iter().count();
        h.merge((1000..=1100).map(|ts| t(ts, Some(70))));
        assert_eq!(h.iter().count(), n);
    }

    #[test]
    fn at_nearest() {
        let mut h = History::default();
        assert!(h.at(0.5).is_none());
        for t in [1000, 1001, 1002, 1100] {
            h.push(Sample {
                ts_s: t,
                ..Default::default()
            });
        }
        // sağ kenar = son örnek (1100); x = 0,5 → 950: en yakın 1000, 50 s uzak → boşluk
        assert!(h.at(0.5).is_none());
        assert_eq!(h.at(1.0).map(|s| s.ts_s), Some(1100));
        // 1100 − 300·(1 − 0,673) ≈ 1001,9 → 1002
        assert_eq!(h.at(0.673).map(|s| s.ts_s), Some(1002));
    }

    #[test]
    fn points_gaps() {
        let mut h = History::default();
        let mut out = Vec::new();
        for t in [100, 102, 104] {
            h.push(s(t, 5_000));
        }
        h.points(104, cpu, &mut out);
        assert_eq!(out.len(), 3);
        assert_eq!(out[2], Some((1.0, 0.5)));
        h.push(s(114, 10_000)); // 10 s boşluk
        h.points(114, cpu, &mut out);
        assert_eq!(out.len(), 5);
        assert_eq!(out[3], None);
        assert_eq!(out[4], Some((1.0, 1.0)));
    }

    #[test]
    fn points_window() {
        let mut h = History::default();
        let mut out = Vec::new();
        h.push(s(0, 0));
        h.push(s(400, 0));
        h.points(400, cpu, &mut out);
        assert_eq!(out, vec![Some((1.0, 0.0))]); // 400 s önceki örnek pencere dışı
        h.points(1000, cpu, &mut out);
        assert!(out.is_empty());
        assert_eq!(h.max(400, |s| s.ts_s as u32), 400);
    }

    #[test]
    fn scale() {
        assert_eq!(nice_scale(0), 1024);
        assert_eq!(nice_scale(1500), 2048);
        assert_eq!(nice_scale(4999), 5120);
        assert_eq!(nice_scale(12_000), 20_480);
        assert_eq!(nice_scale(u32::MAX), u32::MAX);
    }
}
