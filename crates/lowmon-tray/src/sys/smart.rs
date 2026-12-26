//! Beş tonlu renk ve akıllı yuva mantığı (ADR-0097).
use lowmon_taskbar::{Line, SYS_CELLS, SmartSlot, Sys, SysCell};

/// Ton, eşiğin bu kadar altına inmeden düşmez.
const HYST: i32 = 3;
/// Yuva, sahibi son kez yükseldikten sonra bu kadar örnek daha kalır (≈ 10 s).
const HOLD: u8 = 5;
/// Başka gösterge yuvayı ancak bu kadar puan öndeyse alır.
const LEAD: i32 = 10;
/// gri → beyaz → sarı → turuncu → kırmızı
const DARK: [u32; 5] = [0x9A9A9A, 0xFFFFFF, 0xFFE14D, 0xFF8A1F, 0xFF3B4E];
const LIGHT: [u32; 5] = [0x707070, 0x1A1A1A, 0x8A6500, 0xB34700, 0xC41E30];
const NAMES: [&str; 4] = ["CPU", "GPU", "MEM", "DISK"];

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

#[derive(Default)]
pub struct Smart {
    tones: [u8; SYS_CELLS.len()],
    seq: Option<u32>,
    /// Yükselmenin ölçüldüğü yavaş ortalamalar
    slow: [Option<f32>; 4],
    owner: Option<usize>,
    hold: u8,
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

    /// `vals`: CPU, GPU, MEM, DISK %. Yeni örnekte bir adım atar.
    fn step(&mut self, vals: [Option<i32>; 4], c: &Sys) {
        let mut rising = [false; 4];
        for (i, v) in vals.into_iter().enumerate() {
            let Some(v) = v else {
                self.slow[i] = None;
                continue;
            };
            // MEM çoğu makinede sürekli yüksek: yalnız artışı ya da kritik hâli anlamlı
            let (floor, delta, always) = match i {
                2 => (70, 5.0, c.crit_pct),
                _ => (30, 15.0, c.warn_pct),
            };
            let slow = self.slow[i].get_or_insert(v as f32);
            rising[i] = v >= always || (v >= floor && v as f32 - *slow >= delta);
            *slow += (v as f32 - *slow) / 8.0;
        }
        self.hold = match self.owner {
            Some(o) if rising[o] => HOLD,
            _ => self.hold.saturating_sub(1),
        };
        if self
            .owner
            .is_some_and(|o| self.hold == 0 || vals[o].is_none())
        {
            self.owner = None;
        }
        let best = (0..4).filter(|&i| rising[i]).max_by_key(|&i| vals[i]);
        if let Some(b) = best
            && self
                .owner
                .is_none_or(|o| vals[b] >= vals[o].map(|v| v + LEAD))
        {
            (self.owner, self.hold) = (Some(b), HOLD);
        }
    }

    /// Yuvanın iki satırı; gösterilecek bir şey yoksa None. `seq`: servis örneğinin sayacı (None = servis yok).
    pub fn slot(
        &mut self,
        seq: Option<u32>,
        vals: [Option<i32>; 4],
        c: &Sys,
        top: Option<(&str, i32)>,
        light: bool,
    ) -> Option<[Line; 2]> {
        if seq.is_none() {
            (self.owner, self.slow) = (None, [None; 4]);
        } else if self.seq != seq {
            self.step(vals, c);
        }
        self.seq = seq;
        if c.smart == SmartSlot::Off {
            return None;
        }
        let o = self.owner?;
        let v = vals[o]?;
        let line = |text, v| Line {
            text,
            rgb: rgb(tone(v, pct_steps(c)).max(1), light),
        };
        let process = top.filter(|t| t.1 >= 5).map_or_else(
            || Line {
                text: String::new(),
                rgb: 0,
            },
            |(name, pct)| line(format!("{} {pct} %", short(name)), pct),
        );
        // ok yalnız gerçekten yükselirken; bekleme süresinde değer düşmüş olabilir
        let up = if self.hold == HOLD { " ↑" } else { "" };
        Some([line(format!("{}{up} {v} %", NAMES[o]), v), process])
    }
}

/// `.exe`'siz, en çok 10 karakter.
fn short(name: &str) -> String {
    let name = name.strip_suffix(".exe").unwrap_or(name);
    match name.char_indices().nth(10) {
        Some(_) => name.chars().take(9).chain(['…']).collect(),
        None => name.to_owned(),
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
    fn slot_follows_the_riser() {
        let c = Sys::default();
        let mut s = Smart::default();
        let mut seq = 0;
        let mut feed = |s: &mut Smart, cpu, mem, disk| {
            seq += 1;
            let vals = [Some(cpu), Some(0), Some(mem), Some(disk)];
            s.slot(Some(seq), vals, &c, Some(("rustc.exe", 41)), false)
                .map(|l| l.map(|l| l.text))
        };
        // boşta: sürekli yüksek MEM yuvayı tutmaz
        for _ in 0..3 {
            assert_eq!(feed(&mut s, 5, 88, 2), None);
        }
        let got = feed(&mut s, 5, 88, 64).unwrap();
        assert_eq!(got, ["DISK ↑ 64 %".to_owned(), "rustc 41 %".to_owned()]);
        // az farkla yükselen yuvayı almaz, 10 puan öndeki alır
        assert_eq!(feed(&mut s, 70, 88, 64).unwrap()[0], "DISK ↑ 64 %");
        assert_eq!(feed(&mut s, 80, 88, 64).unwrap()[0], "CPU ↑ 80 %");
        // yük bitince 5 örnek daha kalır
        for _ in 0..4 {
            assert!(feed(&mut s, 5, 88, 2).is_some());
        }
        assert_eq!(feed(&mut s, 5, 88, 2), None);
    }

    #[test]
    fn same_sample_does_not_advance() {
        let c = Sys::default();
        let mut s = Smart::default();
        let vals = [Some(95), None, None, None];
        for _ in 0..20 {
            s.slot(Some(1), vals, &c, None, false);
        }
        assert_eq!(s.hold, HOLD);
        assert_eq!(s.slot(None, vals, &c, None, false), None);
    }

    #[test]
    fn process_names_are_shortened() {
        assert_eq!(short("rustc.exe"), "rustc");
        assert_eq!(short("GoogleDriveFS.exe"), "GoogleDri…");
    }
}
