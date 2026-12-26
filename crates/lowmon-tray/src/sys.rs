//! Taskbar sistem ızgarası (ADR-0033 Faz 2): 2 satır × 4 sütun + çekirdek çubukları ve akıllı yuva (ADR-0097, 0098).
//! CPU %, MEM %, ağ ↑↓ pipe `Sample`'ından (`Live`); GPU % / °C, CPU °C, disk % / °C `lowmon-sensors`'tan.
//! Sensörler ayrı iş parçacığında, blok açıkken ya da deck sensör abonesi varken, 2 s'de bir okunur (PDH açılışı ~0,3 s,
//! disk sorgusu 5–35 ms bekletir); sonuç `READING`'e yazılır, çizim UI thread'inde.
mod smart;

use crate::{Live, ai};
use lowmon_core::fmt::rate;
use lowmon_sensors::{Reading, Sensors, Sources, log};
use lowmon_taskbar::{Grid, Line, SYS_SLOTS, SmartSlot, Sys, SysCell};
use smart::{GpuPick, Smart, pct_steps, rgb, tone};
use std::cell::{Cell, RefCell};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::time::Duration;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub const WM_SYS: u32 = WM_APP + 5;
/// Bloklar sağdan sola: sistem ızgarası bildirim alanının yanında, AI onun solunda.
pub const BLOCK: usize = 0;
const PERIOD: Duration = Duration::from_secs(2);

static READING: Mutex<Option<Reading>> = Mutex::new(None);
/// Süren sıcaklık alarmları. Ayar değişince iş parçacığı yenilenir, alarm sürer (kapanıp yeniden çalmaz).
static HOT: Mutex<[bool; 3]> = Mutex::new([false; 3]);
/// Çalışan sensör iş parçacığının kuşağı; değişince eski iş parçacığı bir sonraki turda çıkar.
static GEN: AtomicU32 = AtomicU32::new(0);
/// Sensör iş parçacığı çalışıyor (tek kopya).
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Izgara açık (`[sys] enabled`): iş parçacığı abone olmasa da sürer.
static GRID: AtomicBool = AtomicBool::new(false);
/// `[sys] cpu_temp` (PDH +4 MiB); ızgara ayarı yüklenmeden abone gelirse varsayılan açık.
static CPU_TEMP: AtomicBool = AtomicBool::new(true);
/// Sıcaklık alarmı eşikleri (`[sys] temp_warn_c` / `disk_warn_c`); ızgara kapalıyken de geçerli.
static TEMP_WARN: AtomicI32 = AtomicI32::new(80);
static DISK_WARN: AtomicI32 = AtomicI32::new(60);
/// Alarm eşiğin bu kadar altına inince temizlenir (eşikte titreşim olmasın).
const HYST_C: i32 = 3;
/// Deck olay adları (alarm kuralı id'si yerine); sıra `temp_edges` ile aynı.
const TEMP_NAMES: [&str; 3] = ["Temp.CPU", "Temp.GPU", "Temp.Disk"];

thread_local! {
    static CFG: Cell<Option<Sys>> = const { Cell::new(None) };
    static SMART: RefCell<Smart> = RefCell::default();
}
/// İki GPU'lu hibrit sistem; sensör iş parçacığı açılışta yazar.
static HYBRID: AtomicBool = AtomicBool::new(false);
/// Hibritte GPU hücresi ayrık kartı mı gösteriyor (`GpuPick`).
static DGPU: AtomicBool = AtomicBool::new(false);

/// Izgara ayarını uygular ve sensör iş parçacığını yeniden kurar (`[sys] enabled = false` → ızgara yok;
/// iş parçacığı yalnız deck sensör abonesi varsa sürer, ADR-0033 / LowDeck `TOPIC_SENSORS`).
pub fn start(hwnd: HWND, cfg: Sys) {
    stop();
    CPU_TEMP.store(cfg.cpu_temp, Ordering::Relaxed);
    TEMP_WARN.store(cfg.temp_warn_c, Ordering::Relaxed);
    DISK_WARN.store(cfg.disk_warn_c, Ordering::Relaxed);
    if cfg.enabled {
        CFG.set(Some(cfg));
        GRID.store(true, Ordering::Relaxed);
    }
    sync(hwnd);
}

/// İş parçacığı gerekli mi: ızgara açık, deck'te sensör abonesi var ya da telefon olay bekliyor (sıcaklık alarmı).
fn wanted() -> bool {
    GRID.load(Ordering::Relaxed)
        || crate::DECK_HUB
            .get()
            .is_some_and(|h| h.wants_sensors() || h.phone_wants_events())
}

/// Sıcaklık alarmı kenarları: `(sıra, kalktı mı, °C)`. Eşikte kalkar, `HYST_C` altında iner; sensör yoksa durum korunur.
fn temp_edges(
    on: &mut [bool; 3],
    r: &Reading,
    warn: i32,
    disk_warn: i32,
) -> Vec<(usize, bool, i32)> {
    let vals = [(r.cpu_c, warn), (r.gpu_c, warn), (r.disk_c, disk_warn)];
    let mut out = Vec::new();
    for (i, (v, w)) in vals.into_iter().enumerate() {
        let Some(v) = v else { continue };
        let next = if on[i] { v > w - HYST_C } else { v >= w };
        if next != on[i] {
            on[i] = next;
            out.push((i, next, v));
        }
    }
    out
}

/// Kenarları deck'e olay olarak iter (telefon perdesi alarmda açılır; LM UI alarm bandı da görür).
/// shortcut: olaylar servis olay deposuna yazılmaz (geçmişte yok); gerekirse servise sensör alarmı kuralı.
fn push_temp(edges: &[(usize, bool, i32)]) {
    let Some(h) = crate::DECK_HUB.get() else {
        return;
    };
    let ts_ms = lowmon_core::time::now_ms();
    for &(i, raise, c) in edges {
        h.push_event(lowmon_deck::EventItem {
            ts_ms,
            kind: if raise { 0 } else { 1 },
            name: TEMP_NAMES[i].into(),
            value: i64::from(c) * 100,
        });
    }
}

fn hot() -> std::sync::MutexGuard<'static, [bool; 3]> {
    HOT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Artık okunmayan sıcaklıkların açık alarmları temizlenir: asılı kalmasın.
fn clear_temp(which: std::ops::Range<usize>) {
    let mut on = hot();
    let edges: Vec<_> = which
        .filter(|&i| std::mem::take(&mut on[i]))
        .map(|i| (i, false, 0))
        .collect();
    push_temp(&edges);
}

/// Gerekliyse ve çalışmıyorsa iş parçacığını başlatır (deck abonelik değişince de çağrılır).
/// Gereksizse iş parçacığı bir sonraki turda kendisi çıkar.
pub fn sync(hwnd: HWND) {
    if !wanted() || RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let generation = GEN.load(Ordering::Relaxed);
    let owner = hwnd as usize;
    let src = Sources {
        gpu: true,
        cpu_temp: CPU_TEMP.load(Ordering::Relaxed),
        disk_temp: true,
        disk_pct: true,
    };
    let spawned = std::thread::Builder::new()
        .name("sensors".into())
        .spawn(move || {
            let mut s = Sensors::open(src);
            HYBRID.store(lowmon_sensors::hybrid(), Ordering::Relaxed);
            let mut pick = GpuPick::default();
            // Sıcaklık geçmişi (ADR-0035): dakika bitince bir kayıt
            let (mut minute, log_path) = (log::Minute::default(), log::path());
            if !src.cpu_temp {
                clear_temp(0..1); // ayar kapandı: değer artık hiç gelmez
            }
            while GEN.load(Ordering::Relaxed) == generation {
                if !wanted() {
                    // Çıkmadan önce bayrağı bırak, sonra yeniden bak: arada abone geldiyse sync bizi görmedi
                    RUNNING.store(false, Ordering::Release);
                    if !wanted() || RUNNING.swap(true, Ordering::AcqRel) {
                        clear_temp(0..3);
                        return;
                    }
                }
                let r = s.read();
                DGPU.store(pick.update(r.gpu2_pct, r.gpu_pct), Ordering::Relaxed);
                {
                    let mut on = hot();
                    if GEN.load(Ordering::Relaxed) != generation {
                        break; // okurken yenilendik: alarmlar yeni iş parçacığının
                    }
                    push_temp(&temp_edges(
                        &mut on,
                        &r,
                        TEMP_WARN.load(Ordering::Relaxed),
                        DISK_WARN.load(Ordering::Relaxed),
                    ));
                }
                *READING.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                let now_s = lowmon_core::time::now_ms() / 1000;
                if let Some(rec) = minute.add(now_s, &r)
                    && let Err(e) = log::write(&log_path, &rec)
                {
                    lowmon_deck::log::write(&format!("sys: sensör geçmişi yazılamadı: {e}"));
                }
                if let Some(h) = crate::DECK_HUB.get() {
                    h.set_sensors(to_proto(&r));
                }
                // SAFETY: pencere yok olduysa PostMessage yalnız başarısız döner.
                unsafe { PostMessageW(owner as HWND, WM_SYS, 0, 0) };
                std::thread::sleep(PERIOD);
            }
            // Kuşak değişti (stop/start): yeni iş parçacığı RUNNING'i zaten aldı ya da alacak, alarmlar ona kalır
            if !wanted() {
                clear_temp(0..3);
            }
        });
    if let Err(e) = spawned {
        RUNNING.store(false, Ordering::Release);
        lowmon_deck::log::write(&format!("sys: sensör iş parçacığı açılamadı: {e}"));
    }
}

/// `lowmon-sensors` okuması → telefon/UI protokolü (aralık dışı değer kırpılır).
fn to_proto(r: &Reading) -> lowmon_deck::Sensors {
    let c = |v: Option<i32>| v.map(|v| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16);
    lowmon_deck::Sensors {
        gpu_pct: r.gpu_pct.map(|v| v.min(100) as u8),
        gpu_c: c(r.gpu_c),
        cpu_c: c(r.cpu_c),
        disk_c: c(r.disk_c),
    }
}

pub fn stop() {
    GEN.fetch_add(1, Ordering::Relaxed);
    RUNNING.store(false, Ordering::Release);
    GRID.store(false, Ordering::Relaxed);
    CFG.set(None);
    SMART.take();
    *READING.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Son `Sample` + son sensör okumasıyla bloğu çizer. İçerik değişmediyse `Bar::show` iş yapmaz.
pub fn render() {
    let Some(cfg) = CFG.get() else { return };
    let live = *crate::LATEST.lock().unwrap_or_else(|e| e.into_inner());
    let reading = READING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .unwrap_or_default();
    let hybrid = HYBRID
        .load(Ordering::Relaxed)
        .then(|| DGPU.load(Ordering::Relaxed));
    let g = SMART.with_borrow_mut(|st| {
        grid(
            live.as_ref(),
            &reading,
            crate::TOTAL_KB.get(),
            &cfg,
            lowmon_taskbar::light_theme(),
            st,
            hybrid,
        )
    });
    ai::BAR.with_borrow_mut(|b| match b {
        Some(b) if g.rows[0].is_empty() => b.hide(BLOCK), // tüm hücreler kapalı
        Some(b) => b.show(BLOCK, g),
        None => {}
    });
}

/// Izgara içeriği. `live` yok (servis kapalı) ya da sensör yok → o hücre `—`, gri.
/// `st`: ton histerezisi ve akıllı yuva; `dgpu`: hibritte GPU hücresi ayrık kartı mı gösteriyor
/// (None = hibrit değil).
pub fn grid(
    live: Option<&Live>,
    r: &Reading,
    mem_total_kb: u64,
    c: &Sys,
    light: bool,
    st: &mut Smart,
    dgpu: Option<bool>,
) -> Grid {
    let cpu = live.map(|l| (l.cpu as f64 / 100.0).round() as i32);
    let mem = live
        .filter(|_| mem_total_kb > 0)
        .map(|l| (100.0 * l.ram_kb as f64 / mem_total_kb as f64).round() as i32);
    // Hibritte tek hücre, çalışan kart: `gpu2` tümleşik (ADR-0098)
    let (gpu_label, gpu) = match dgpu {
        None => ("GPU", r.gpu_pct),
        Some(true) => ("dG", r.gpu_pct),
        Some(false) => ("iG", r.gpu2_pct),
    };
    let gpu = gpu.map(|v| v as i32);
    let disk = r.disk_pct.map(|v| v as i32);
    let pct_st = pct_steps(c);
    let mem_st = [60, 70, c.warn_pct, c.crit_pct];
    let temp_st = [
        c.temp_warn_c - 20,
        c.temp_warn_c - 10,
        c.temp_warn_c,
        c.temp_crit_c,
    ];
    let disk_st = [
        c.disk_warn_c - 10,
        c.disk_warn_c - 5,
        c.disk_warn_c,
        c.disk_crit_c,
    ];
    let mut cell = |k: SysCell, label: &str, v: Option<i32>, unit: &str, steps: [i32; 4]| {
        let t = st.tone(k, v, steps);
        Line {
            text: match v {
                Some(v) => format!("{label}: {v} {unit}"),
                None => format!("{label}: —"),
            },
            rgb: rgb(t, light),
        }
    };
    // Ağ hattının kapasitesi bilinmiyor: en çok sarı
    let net = |label: &str, v: Option<u64>| Line {
        text: format!("{label}: {}", v.map_or("—".into(), rate)),
        rgb: rgb(
            match v {
                Some(v) if v >= 10_000_000 => 2,
                Some(v) if v >= 100_000 => 1,
                _ => 0,
            },
            light,
        ),
    };
    let mut line = |k: SysCell| match k {
        SysCell::Cpu => cell(k, "CPU", cpu, "%", pct_st),
        SysCell::CpuC => cell(k, "CPU", r.cpu_c, "°C", temp_st),
        SysCell::Gpu => cell(k, gpu_label, gpu, "%", pct_st),
        // Hibritte sıcaklık hep ayrık kartın; kullanımı var ama sıcaklığı yoksa kart uyuyor
        SysCell::GpuC if dgpu.is_some() && r.gpu_c.is_none() && r.gpu_pct == Some(0) => Line {
            text: format!("dG: {}", crate::tr("uyku", "sleep")),
            rgb: rgb(0, light),
        },
        SysCell::GpuC => {
            let label = if dgpu.is_some() { "dG" } else { "GPU" };
            cell(k, label, r.gpu_c, "°C", temp_st)
        }
        SysCell::Mem => cell(k, "MEM", mem, "%", mem_st),
        SysCell::Disk => cell(k, "DISK", disk, "%", pct_st),
        SysCell::DiskC => cell(k, "HDD", r.disk_c, "°C", disk_st),
        SysCell::Up => net("↑", live.map(|l| l.tx_bps)),
        SysCell::Down => net("↓", live.map(|l| l.rx_bps)),
    };
    // Sütun = çift (üst, alt): ikisi de kapalıysa sütun çıkar, biri kapalıysa yeri boş kalır (satır kaymaz)
    let mut rows = [Vec::new(), Vec::new()];
    for pair in c.order[..SYS_SLOTS].chunks(2) {
        if pair.iter().any(|&k| c.shows(k)) {
            for (row, &k) in rows.iter_mut().zip(pair) {
                row.push(if c.shows(k) { line(k) } else { blank() });
            }
        }
    }
    let shown = !rows[0].is_empty();
    let bars = live
        .filter(|_| c.cores && shown)
        .map_or(&[][..], |l| &l.cores[..usize::from(l.core_n)])
        .iter()
        .map(|&v| {
            // 0.5 % birimi (200 = %100) → 0..10 yükseklik; renk CPU hücresiyle aynı eşikler
            let level = ((u16::from(v) + 10) / 20).min(10) as u8;
            (level, rgb(tone(i32::from(v / 2), pct_st), light))
        })
        .collect();
    let slot = (shown && c.smart != SmartSlot::Off)
        .then(|| st.slot(live.map(|l| l.seq), [cpu, gpu, mem, disk], c, light))
        .flatten()
        .or_else(|| (shown && c.smart == SmartSlot::Fixed).then(|| [blank(), blank()]));
    Grid {
        rows,
        right: false,
        icon: None,
        bars,
        slot,
    }
}

fn blank() -> Line {
    Line {
        text: String::new(),
        rgb: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_alarm_hysteresis() {
        let mut on = [false; 3];
        let r = |cpu, disk| Reading {
            cpu_c: Some(cpu),
            disk_c: disk,
            ..Reading::default()
        };
        assert!(temp_edges(&mut on, &r(94, None), 95, 60).is_empty());
        assert_eq!(
            temp_edges(&mut on, &r(95, Some(61)), 95, 60),
            [(0, true, 95), (2, true, 61)]
        );
        // eşik - 3 üstünde kalır; sensör kaybolunca disk alarmı korunur
        assert!(temp_edges(&mut on, &r(93, None), 95, 60).is_empty());
        assert_eq!(temp_edges(&mut on, &r(92, None), 95, 60), [(0, false, 92)]);
        assert_eq!(on, [false, false, true]);
    }

    #[test]
    fn grid_cells() {
        let live = Live {
            cpu: 1_549,
            ram_kb: 14_000_000,
            rx_bps: 23_142,
            tx_bps: 686,
            ..Live::default()
        };
        let r = Reading {
            gpu_pct: Some(0),
            gpu_c: Some(92),
            cpu_c: Some(81),
            disk_c: None,
            disk_pct: Some(12),
            gpu2_pct: None,
        };
        let c = Sys::default();
        let draw = |live: Option<&Live>, c: &Sys, light| {
            grid(live, &r, 16_000_000, c, light, &mut Smart::default(), None)
        };
        let g = draw(Some(&live), &c, false);
        let text =
            |row: usize| -> Vec<&str> { g.rows[row].iter().map(|l| l.text.as_str()).collect() };
        assert_eq!(
            text(0),
            ["CPU: 15 %", "GPU: 0 %", "MEM: 88 %", "↑: 0.67 KB/s"]
        );
        assert_eq!(
            text(1),
            ["CPU: 81 °C", "GPU: 92 °C", "DISK: 12 %", "↓: 22.6 KB/s"]
        );
        assert!(!g.right);
        let rgb = |row: usize, col: usize| g.rows[row][col].rgb;
        assert_eq!(rgb(0, 0), 0xFFFFFF);
        assert_eq!(rgb(0, 2), 0xFF8A1F); // MEM 88 ≥ 75
        assert_eq!(rgb(1, 0), 0xFF8A1F); // CPU 81 °C ≥ 80
        assert_eq!(rgb(1, 1), 0xFF3B4E); // GPU 92 °C ≥ 90
        assert_eq!(rgb(1, 2), 0x9A9A9A); // DISK 12 %: boşta
        // yedekteki disk sıcaklığı yuvaya alınınca görünür; sensör yoksa gri
        let swapped = draw(
            Some(&live),
            &Sys {
                order: lowmon_taskbar::parse_order("cpu,cpu_c,gpu,gpu_c,mem,disk_c,up,down,disk"),
                ..c
            },
            false,
        );
        assert_eq!(swapped.rows[1][2].text, "HDD: —");
        assert_eq!(swapped.rows[1][2].rgb, 0x9A9A9A);
        // servis kapalı: CPU %, MEM, ağ boş; sensörler kalır
        let g = draw(None, &c, true);
        assert_eq!(g.rows[0][0].text, "CPU: —");
        assert_eq!(g.rows[0][3].text, "↑: —");
        assert_eq!(g.rows[1][1].text, "GPU: 92 °C");
        assert_eq!(g.rows[0][0].rgb, 0x707070);
        // hücre seçimi (ADR-0053): çift kapalı → sütun çıkar; tek kapalı → yeri boş, satırlar kaymaz
        let rows = |c: Sys| -> [Vec<String>; 2] {
            draw(Some(&live), &c, false)
                .rows
                .map(|row| row.into_iter().map(|l| l.text).collect())
        };
        let gpu_off = rows(Sys {
            show_gpu: false,
            show_gpu_c: false,
            ..Sys::default()
        });
        assert_eq!(gpu_off[0], ["CPU: 15 %", "MEM: 88 %", "↑: 0.67 KB/s"]);
        assert_eq!(gpu_off[1], ["CPU: 81 °C", "DISK: 12 %", "↓: 22.6 KB/s"]);
        let cpu_pct_off = rows(Sys {
            show_cpu: false,
            ..Sys::default()
        });
        assert_eq!(
            cpu_pct_off[0],
            ["", "GPU: 0 %", "MEM: 88 %", "↑: 0.67 KB/s"]
        );
        assert_eq!(cpu_pct_off[1][0], "CPU: 81 °C");
        let up_off = rows(Sys {
            show_up: false,
            ..Sys::default()
        });
        assert_eq!(up_off[0][3], "");
        assert_eq!(up_off[1][3], "↓: 22.6 KB/s");
        let none = Sys {
            show_cpu: false,
            show_cpu_c: false,
            show_gpu: false,
            show_gpu_c: false,
            show_mem: false,
            show_disk: false,
            show_disk_c: false,
            show_up: false,
            show_down: false,
            ..Sys::default()
        };
        assert!(rows(none)[0].is_empty(), "hepsi kapalı → blok gizlenir");
        // hibrit: çalışan kartın kullanımı; alt satır ayrık kartın sıcaklığı ya da uyku
        let gpu = |dgpu, r: &Reading| -> [String; 2] {
            grid(None, r, 0, &c, false, &mut Smart::default(), Some(dgpu))
                .rows
                .map(|row| row[1].text.clone())
        };
        let asleep = Reading {
            gpu_pct: Some(0),
            gpu_c: None,
            gpu2_pct: Some(12),
            ..r
        };
        assert_eq!(gpu(false, &asleep)[0], "iG: 12 %");
        assert!(
            gpu(false, &asleep)[1].starts_with("dG: ") && !gpu(false, &asleep)[1].contains('°')
        );
        assert_eq!(
            gpu(true, &r),
            ["dG: 0 %".to_owned(), "dG: 92 °C".to_owned()]
        );
    }
}
