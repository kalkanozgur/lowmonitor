//! Geçmiş görünüm aralığı (ADR-0054): hazır aralıklar, kaydırma, tekerlekle yakınlaştırma. Saf hesap.

const MIN_MS: u64 = 60_000;
const HOUR_MS: u64 = 60 * MIN_MS;
const DAY_MS: u64 = 24 * HOUR_MS;
/// Hazır aralık süreleri (0..4); 5 = Bugün, 6 = Dün.
const PRESET_MS: [u64; 5] = [HOUR_MS, 6 * HOUR_MS, DAY_MS, 7 * DAY_MS, 30 * DAY_MS];
pub const SPAN_MIN_MS: u64 = 10 * MIN_MS;
/// En geniş hazır aralık; servis varsayılan 30 gün saklar (`[retention] total_days`).
pub const SPAN_MAX_MS: u64 = 30 * DAY_MS;
/// Bitiş şimdiden bu kadar gerideyse hâlâ "şimdi" sayılır.
const NOW_SLACK_MS: u64 = MIN_MS;

/// Aralık genişliği: "45 dk", "8 sa 20 dk", "3 g 4 sa" (dakikaya yuvarlanır).
pub fn span_text(ms: u64) -> String {
    use lowmon_ai::text::tr;
    let m = (ms + MIN_MS / 2) / MIN_MS;
    let two = |a: u64, ua: &str, b: u64, ub: &str| {
        if b == 0 {
            format!("{a} {ua}")
        } else {
            format!("{a} {ua} {b} {ub}")
        }
    };
    let (min, h, d) = (tr("dk", "min"), tr("sa", "h"), tr("g", "d"));
    match m {
        0..60 => format!("{m} {min}"),
        60..2880 => two(m / 60, h, m % 60, min),
        _ => two(m / 1440, d, m % 1440 / 60, h),
    }
}

/// İstenecek kova sayısı. Dakika özetinde (> 6 sa ya da ham kaydı silinmiş eski aralık) kova 1 dakikadan
/// kısa olmamalı: aradaki kovalar boş kalır, çizgi parçalanır.
// shortcut: ham saklama 7 gün varsayılır (`raw_days` arayüze kapalı), kısaltılırsa 7 günden yeni aralıkta boşluk kalır.
pub fn points(from_ms: u64, to_ms: u64, now: u64, max: u16) -> u16 {
    let span = to_ms.saturating_sub(from_ms);
    if span > lowmon_deck::MINUTE_ABOVE_MS || from_ms + 7 * DAY_MS < now {
        (span / MIN_MS).clamp(1, max as u64) as u16
    } else {
        max
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub from_ms: u64,
    pub to_ms: u64,
    /// Hazır aralık indeksi; -1 = özel.
    pub preset: i32,
}

impl View {
    pub fn span(&self) -> u64 {
        self.to_ms.saturating_sub(self.from_ms)
    }

    pub fn at_now(&self, now: u64) -> bool {
        self.to_ms + NOW_SLACK_MS >= now
    }

    /// Hazır aralık; `offset_s` yerel saat farkı (Bugün / Dün yerel gece yarısından).
    pub fn preset(i: i32, now: u64, offset_s: i64) -> Self {
        let midnight = {
            let local = now as i64 + offset_s * 1000;
            (local - local.rem_euclid(DAY_MS as i64) - offset_s * 1000).max(0) as u64
        };
        let (from_ms, to_ms) = match i {
            5 => (midnight, now),
            6 => (midnight.saturating_sub(DAY_MS), midnight),
            _ => {
                let span = PRESET_MS[i.clamp(0, 4) as usize];
                (now.saturating_sub(span), now)
            }
        };
        Self {
            from_ms,
            to_ms,
            preset: i.clamp(0, 6),
        }
    }

    /// Bir genişlik geri (`dir` < 0) ya da ileri; ileri şimdiyi geçmez.
    pub fn pan(self, dir: i32, now: u64) -> Self {
        let span = self.span();
        let (from_ms, to_ms) = if dir < 0 {
            (self.from_ms.saturating_sub(span), self.from_ms.max(span))
        } else {
            let to = (self.to_ms + span).min(now);
            (to.saturating_sub(span), to)
        };
        Self {
            from_ms,
            to_ms,
            preset: -1,
        }
    }

    /// Bitiş şimdi, genişlik aynı.
    pub fn to_now(self, now: u64) -> Self {
        let span = self.span();
        Self {
            from_ms: now.saturating_sub(span),
            to_ms: now,
            preset: -1,
        }
    }

    /// Tekerlek: `frac` (0..1) noktasındaki zaman sabit kalır; `steps` > 0 yakınlaştırır.
    /// Bitiş şimdiyi geçerse aralık geri kaydırılır.
    pub fn zoom(self, frac: f32, steps: f32, now: u64) -> Self {
        let span = self.span().max(1) as f64;
        let factor = 0.8f64.powf(steps.clamp(-5.0, 5.0) as f64);
        let new = (span * factor).clamp(SPAN_MIN_MS as f64, SPAN_MAX_MS as f64);
        let f = frac.clamp(0.0, 1.0) as f64;
        let anchor = self.from_ms as f64 + f * span;
        let mut from = anchor - f * new;
        let mut to = from + new;
        if to > now as f64 {
            to = now as f64;
            from = to - new;
        }
        if from < 0.0 {
            from = 0.0;
            to = new;
        }
        Self {
            from_ms: from as u64,
            to_ms: to as u64,
            preset: -1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_765_500_000_000; // 2025-12-12 00:40 UTC

    #[test]
    fn presets() {
        let v = View::preset(0, NOW, 0);
        assert_eq!(v.span(), HOUR_MS);
        assert!(v.at_now(NOW));
        // Bugün / Dün yerel (UTC+3) gece yarısından
        let today = View::preset(5, NOW, 3 * 3600);
        assert_eq!((today.from_ms + 3 * HOUR_MS) % DAY_MS, 0);
        assert_eq!(today.to_ms, NOW);
        let y = View::preset(6, NOW, 3 * 3600);
        assert_eq!((y.span(), y.to_ms), (DAY_MS, today.from_ms));
    }

    #[test]
    fn pan_and_now() {
        let v = View::preset(0, NOW, 0);
        let back = v.pan(-1, NOW);
        assert_eq!(
            (back.to_ms, back.span(), back.preset),
            (v.from_ms, HOUR_MS, -1)
        );
        assert!(!back.at_now(NOW));
        // ileri şimdiyi geçmez
        assert_eq!(back.pan(1, NOW).to_ms, NOW);
        assert_eq!(
            back.to_now(NOW),
            View {
                from_ms: NOW - HOUR_MS,
                to_ms: NOW,
                preset: -1
            }
        );
    }

    #[test]
    fn spans() {
        // Birim dili başka testte değişebilir: yalnız sayılar
        let n = |ms| {
            span_text(ms)
                .split(' ')
                .filter_map(|x| x.parse().ok())
                .collect::<Vec<u64>>()
        };
        assert_eq!(n(45 * MIN_MS), [45]);
        assert_eq!(n(HOUR_MS), [1]);
        assert_eq!(n(8 * HOUR_MS + 20 * MIN_MS + 10_000), [8, 20]);
        assert_eq!(n(30 * DAY_MS), [30]);
        assert_eq!(n(3 * DAY_MS + 4 * HOUR_MS), [3, 4]);
    }

    #[test]
    fn minute_data_leaves_no_holes() {
        // Deck'in kova adımı (`Buckets::new`): dakikada bir örnekte ≥ 1 dk ise boş kova olmaz
        let step = |from: u64, to: u64, n: u16| (to - from).div_ceil(n as u64);
        for h in [7, 8, 9, 10, 24, 720] {
            let from = NOW - h * HOUR_MS - 12_345;
            assert!(
                step(from, NOW, points(from, NOW, NOW, 600)) >= MIN_MS,
                "{h} sa"
            );
        }
        assert!(step(NOW - 8 * HOUR_MS, NOW, 600) < MIN_MS); // eski davranış: boşluklu
        assert_eq!(points(NOW - HOUR_MS, NOW, NOW, 600), 600);
        let old = NOW - 10 * DAY_MS;
        assert_eq!(points(old, old + HOUR_MS, NOW, 600), 60);
    }

    #[test]
    fn zoom_keeps_anchor_and_limits() {
        let v = View::preset(2, NOW, 0).pan(-1, NOW); // dünkü 24 sa
        let z = v.zoom(0.5, 1.0, NOW);
        let mid = |v: View| v.from_ms + v.span() / 2;
        assert!(mid(z).abs_diff(mid(v)) < 2);
        assert!(z.span() < v.span());
        // çok yakınlaştırma alt sınırda durur, uzaklaştırma şimdiyi geçmez
        let mut t = v;
        for _ in 0..50 {
            t = t.zoom(0.5, 5.0, NOW);
        }
        assert_eq!(t.span(), SPAN_MIN_MS);
        let out = View::preset(0, NOW, 0).zoom(1.0, -3.0, NOW);
        assert_eq!(out.to_ms, NOW);
        assert!(out.span() > HOUR_MS);
    }
}
