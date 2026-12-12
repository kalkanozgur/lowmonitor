//! Olaylar sekmesi (ADR-0054): ham olay günlüğü, alarm–temizlendi eşleştirme, filtre, aktif alarmlar.
//! Saf mantık; Slint satırları `main.rs`'te üretilir.

use lowdeck_proto::EventItem;

/// Ham liste üst sınırı (bellek sabit); eskiler atılır.
const MAX: usize = 1000;

pub const RAISE: u8 = 0;
pub const CLEAR: u8 = 1;

/// Gösterim satırı: alarm açılış + kapanış tek satır.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// Açılış (sistem olayında olay anı); günlükte açılışı olmayan kapanışta `None`.
    pub start_ms: Option<u64>,
    /// Kapanış; sürüyorsa `None`.
    pub end_ms: Option<u64>,
    /// `RAISE` / `CLEAR` değil: 0 = süren alarm, 1 = biten alarm, 2 = sistem.
    pub kind: u8,
    /// Ham olay (değer ve açıklama için: açılış, yoksa kapanış).
    pub item: EventItem,
}

impl Entry {
    /// Sıralama: son hareket (kapanış, yoksa açılış).
    fn last_ms(&self) -> u64 {
        self.end_ms.or(self.start_ms).unwrap_or(0)
    }
}

#[derive(Default)]
pub struct Log {
    /// Eskiden yeniye.
    items: Vec<EventItem>,
}

impl Log {
    /// Ekler (zaman sırası korunur); aynı saniye + tür + ad günlükte varsa eklemez
    /// (Olaylar ve Geçmiş sorguları çakışan aralıkları tekrar getirir, canlı olay sorguyla da gelir).
    pub fn add(&mut self, e: &EventItem) {
        let sec = e.ts_ms / 1000 * 1000;
        let lo = self.items.partition_point(|x| x.ts_ms < sec);
        let hi = self.items.partition_point(|x| x.ts_ms < sec + 1000);
        if self.items[lo..hi]
            .iter()
            .any(|x| x.kind == e.kind && x.name == e.name)
        {
            return;
        }
        let at = self.items.partition_point(|x| x.ts_ms <= e.ts_ms);
        self.items.insert(at, e.clone());
        if self.items.len() > MAX {
            self.items.drain(..self.items.len() - MAX);
        }
    }

    /// Eşleştirilmiş satırlar, yeniden eskiye.
    pub fn entries(&self) -> Vec<Entry> {
        let mut out: Vec<Entry> = Vec::with_capacity(self.items.len());
        // ad → açık alarm satırının indeksi
        let mut open: Vec<(&str, usize)> = Vec::new();
        for e in &self.items {
            match e.kind {
                RAISE => {
                    // Önceki açılış kapanmadan yenisi: eskisi sürüyor sayılmaz, yeni satır açılır
                    open.retain(|(n, _)| *n != e.name);
                    open.push((&e.name, out.len()));
                    out.push(Entry {
                        start_ms: Some(e.ts_ms),
                        end_ms: None,
                        kind: 0,
                        item: e.clone(),
                    });
                }
                CLEAR => match open.iter().position(|(n, _)| *n == e.name) {
                    Some(p) => {
                        let (_, i) = open.remove(p);
                        out[i].end_ms = Some(e.ts_ms);
                        out[i].kind = 1;
                    }
                    None => out.push(Entry {
                        start_ms: None,
                        end_ms: Some(e.ts_ms),
                        kind: 1,
                        item: e.clone(),
                    }),
                },
                _ => out.push(Entry {
                    start_ms: Some(e.ts_ms),
                    end_ms: None,
                    kind: 2,
                    item: e.clone(),
                }),
            }
        }
        out.sort_by_key(|e| std::cmp::Reverse(e.last_ms()));
        out
    }
}

/// Filtre: 0 tümü, 1 alarmlar, 2 sistem; `query` ad ya da açıklamada (büyük/küçük harf duyarsız).
pub fn matches(e: &Entry, filter: i32, desc: &str, query: &str) -> bool {
    let kind_ok = match filter {
        1 => e.kind != 2,
        2 => e.kind == 2,
        _ => true,
    };
    if !kind_ok {
        return false;
    }
    let q = query.trim().to_lowercase();
    q.is_empty() || e.item.name.to_lowercase().contains(&q) || desc.to_lowercase().contains(&q)
}

/// "45 sn", "8 dk", "1 sa 5 dk", "2 g 3 sa".
pub fn duration(ms: u64, tr: impl Fn(&'static str, &'static str) -> &'static str) -> String {
    let s = ms / 1000;
    let (sn, dk, sa, g) = (tr("sn", "s"), tr("dk", "min"), tr("sa", "h"), tr("g", "d"));
    match s {
        0..60 => format!("{s} {sn}"),
        60..3600 => format!("{} {dk}", s / 60),
        3600..86_400 if s % 3600 / 60 == 0 => format!("{} {sa}", s / 3600),
        3600..86_400 => format!("{} {sa} {} {dk}", s / 3600, s % 3600 / 60),
        _ => format!("{} {g} {} {sa}", s / 86_400, s % 86_400 / 3600),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM: u8 = 2;

    fn ev(ts_s: u64, kind: u8, name: &str) -> EventItem {
        EventItem {
            ts_ms: ts_s * 1000,
            kind,
            name: name.into(),
            value: 0,
        }
    }

    #[test]
    fn pairs_and_orders() {
        let mut l = Log::default();
        for e in [
            ev(10, RAISE, "cpu"),
            ev(20, SYSTEM, "service_start"),
            ev(30, CLEAR, "cpu"),
            ev(40, RAISE, "ram"),
            ev(5, CLEAR, "disk"), // açılışı günlükte yok; sıraya girer
            ev(40, RAISE, "ram"), // çift
        ] {
            l.add(&e);
        }
        let v = l.entries();
        assert_eq!(v.len(), 4);
        // ram sürüyor (son hareket 40), cpu bitti (30), sistem (20), disk yalnız kapanış (5)
        assert_eq!(
            (v[0].item.name.as_str(), v[0].kind, v[0].end_ms),
            ("ram", 0, None)
        );
        assert_eq!(
            (v[1].start_ms, v[1].end_ms, v[1].kind),
            (Some(10_000), Some(30_000), 1)
        );
        assert_eq!(v[2].kind, 2);
        assert_eq!((v[3].start_ms, v[3].kind), (None, 1));
    }

    #[test]
    fn same_batch_twice_out_of_order() {
        let batch = [
            ev(10, RAISE, "cpu"),
            ev(30, CLEAR, "cpu"),
            ev(20, SYSTEM, "x"),
            ev(5, RAISE, "ram"),
        ];
        let mut l = Log::default();
        batch.iter().for_each(|e| l.add(e));
        l.add(&ev(40, RAISE, "gpu")); // araya canlı olay
        batch.iter().rev().for_each(|e| l.add(e)); // eski aralık yeniden (Geçmiş sorgusu)
        assert_eq!(l.items.len(), 5);
        assert!(l.items.windows(2).all(|w| w[0].ts_ms <= w[1].ts_ms));
    }

    #[test]
    fn filter_and_query() {
        let mut l = Log::default();
        l.add(&ev(1, RAISE, "cpu_high"));
        l.add(&ev(2, SYSTEM, "service_start"));
        let v = l.entries();
        let n = |f, q| {
            v.iter()
                .filter(|e| matches(e, f, "Servis başladı", q))
                .count()
        };
        assert_eq!(n(0, ""), 2);
        assert_eq!(n(1, ""), 1);
        assert_eq!(n(2, ""), 1);
        assert_eq!(n(0, "CPU"), 1);
        assert_eq!(n(0, "servis"), 2); // açıklama her ikisine verildi
    }

    #[test]
    fn durations() {
        let t = |a, _| a;
        assert_eq!(duration(45_000, t), "45 sn");
        assert_eq!(duration(8 * 60_000, t), "8 dk");
        assert_eq!(duration(3_600_000, t), "1 sa");
        assert_eq!(duration(3_900_000, t), "1 sa 5 dk");
        assert_eq!(duration(2 * 86_400_000 + 3 * 3_600_000, t), "2 g 3 sa");
    }
}
