//! Beş tonlu renk (ADR-0097) ve hibritte GPU seçimi (ADR-0098).
use lowmon_taskbar::{SYS_CELLS, Sys, SysCell};

/// Ton, eşiğin bu kadar altına inmeden düşmez.
const HYST: i32 = 3;
/// gri → beyaz → sarı → turuncu → kırmızı
const DARK: [u32; 5] = [0x9A9A9A, 0xFFFFFF, 0xFFE14D, 0xFF8A1F, 0xFF3B4E];
const LIGHT: [u32; 5] = [0x707070, 0x1A1A1A, 0x8A6500, 0xB34700, 0xC41E30];

/// Ton (0..=4) = aşılan en yüksek eşik.
pub fn tone(v: i32, steps: [i32; 4]) -> u8 {
    (0..4)
        .rev()
        .find(|&i| v >= steps[i])
        .map_or(0, |i| i as u8 + 1)
}

pub fn rgb(tone: u8, light: bool) -> u32 {
    let scale = if light { &LIGHT } else { &DARK };
    scale[usize::from(tone.min(4))]
}

pub fn pct_steps(c: &Sys) -> [i32; 4] {
    [15, 60, c.warn_pct, c.crit_pct]
}

/// Ayrık kart bu kadar yoğunsa tümleşik daha yoğun olsa da gösterilir.
const DGPU_HEAVY: u32 = 30;
/// Ayrık kartın "çalışıyor" sayıldığı en düşük kullanım.
const DGPU_BUSY: u32 = 5;
/// Bu kadar okuma (≈ 6 s) çalışmayınca tümleşiğe dönülür.
const DGPU_CALM: u8 = 3;

/// Hibritte GPU hücresinin hangi kartı gösterdiği (ADR-0098). Ayrığa hemen, tümleşiğe geç dönülür.
#[derive(Default)]
pub struct GpuPick {
    dgpu: bool,
    calm: u8,
}

impl GpuPick {
    /// Her sensör okumasında bir kez; `true` = ayrık kartı göster.
    pub fn update(&mut self, igpu: Option<u32>, dgpu: Option<u32>) -> bool {
        let d = dgpu.unwrap_or(0);
        if d >= DGPU_HEAVY || (d >= DGPU_BUSY && d >= igpu.unwrap_or(0)) {
            (self.dgpu, self.calm) = (true, 0);
        } else if self.dgpu {
            self.calm += 1;
            self.dgpu = self.calm < DGPU_CALM;
        }
        self.dgpu
    }
}

#[derive(Default)]
pub struct Smart {
    tones: [u8; SYS_CELLS.len()],
}

impl Smart {
    /// Hücrenin tonu: hemen yükselir, `HYST` kadar aşağı inince düşer.
    pub fn tone(&mut self, cell: SysCell, v: Option<i32>, steps: [i32; 4]) -> u8 {
        let prev = &mut self.tones[cell as usize];
        *prev = match v {
            Some(v) => tone(v, steps).max(tone(v + HYST, steps).min(*prev)),
            None => 0,
        };
        *prev
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_rise_at_once_and_fall_late() {
        let st = [15, 60, 75, 90];
        let mut s = Smart::default();
        let mut t = |v| s.tone(SysCell::Cpu, Some(v), st);
        assert_eq!(
            [t(10), t(92), t(88), t(86), t(58), t(56)],
            [0, 4, 4, 3, 2, 1]
        );
        assert_eq!(rgb(4, false), 0xFF3B4E);
    }

    #[test]
    fn gpu_pick_enters_fast_and_leaves_late() {
        let mut p = GpuPick::default();
        let mut feed = |i, d| p.update(Some(i), Some(d));
        assert!(!feed(20, 0) && !feed(20, 8), "tümleşik daha yoğun");
        assert!(feed(2, 8));
        assert!(feed(20, 0) && feed(20, 0), "iki sakin okuma yetmez");
        assert!(!feed(20, 0));
        assert!(feed(90, 40), "ağır yükte ayrık öne geçer");
        assert!(p.update(None, None), "okuma yoksa hemen dönmez");
    }
}
