//! Servis pipe istemcisi: örnekler ve alarmlar.
use super::*;
use lowmon_core::proto::PIPE_NAME;
use std::{fs::File, io, sync::Mutex, time::Instant};
use windows_sys::Win32::{Foundation::GENERIC_READ, Storage::FileSystem::FILE_WRITE_DATA};

/// Taskbar'daki en çok çekirdek çubuğu; fazlası komşularıyla birleşir.
pub(super) const CORES: usize = 16;
/// Son gelen en yoğun süreç: (geliş anı, ad, CPU 0.01 %). Akıllı yuva için (ADR-0097).
pub(super) static TOP: Mutex<Option<(Instant, String, u16)>> = Mutex::new(None);

/// Tray için gereken özet; None = servise bağlı değil.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Live {
    pub(super) cpu: u16, // 0.01 %
    pub(super) ram_kb: u64,
    pub(super) rx_bps: u64,
    pub(super) tx_bps: u64,
    /// Çekirdek yükleri büyükten küçüğe, 0.5 % birimi; yalnız ilk `core_n` dolu
    pub(super) cores: [u8; CORES],
    pub(super) core_n: u8,
    /// Örnek sayacı: akıllı yuva yalnız yeni örnekte ilerler
    pub(super) seq: u32,
}

/// Olayı aktif listeye uygular; balon gösterilecekse metnini döner (sessizlik çağıranda).
pub(super) fn on_event(
    alarms: &mut Vec<String>,
    kind: EventKind,
    name: &str,
    value: i64,
) -> Option<String> {
    match kind {
        EventKind::AlarmRaise => {
            if !alarms.iter().any(|a| a == name) {
                alarms.push(name.to_owned());
            }
            Some(format!("{name}: {:.1}", value as f64 / 100.0))
        }
        EventKind::AlarmClear => {
            alarms.retain(|a| a != name);
            None
        }
        EventKind::System => None,
    }
}

/// Bağlanışta aktif liste boş değilse tek balon.
pub(super) fn snapshot_text(alarms: &[String]) -> Option<String> {
    (!alarms.is_empty()).then(|| {
        format!(
            "{}: {}",
            tr("Aktif alarm", "Active alarm"),
            alarms.join(", ")
        )
    })
}

pub(super) fn connect() -> io::Result<File> {
    // GENERIC_WRITE değil: pipe DACL'ı IU'ya FILE_CREATE_PIPE_INSTANCE vermiyor (ADR-0018)
    std::fs::OpenOptions::new()
        .access_mode(GENERIC_READ | FILE_WRITE_DATA)
        .share_mode(0)
        .open(PIPE_NAME)
}

pub(super) fn post(live: Option<Live>) {
    *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = live;
    post_redraw();
}

fn summarize(s: &Sample) -> Live {
    Live {
        cpu: s.cpu_total,
        ram_kb: s.ram_used_kb,
        rx_bps: s.net.iter().map(|n| n.rx_bps).sum(),
        tx_bps: s.net.iter().map(|n| n.tx_bps).sum(),
        ..Live::default()
    }
}

/// Yükleri sıralar, `CORES`'u aşarsa komşu dilimin en büyüğünü alır. Sıralama ortalamadan önce: iş
/// parçacığı çekirdek değiştirince tek uzun çubuk üçe bölünmesin.
pub(super) fn sorted_cores(load: &[u8]) -> ([u8; CORES], u8) {
    let mut all = load.to_vec();
    all.sort_unstable_by(|a, b| b.cmp(a));
    let (mut out, n) = ([0; CORES], all.len().min(CORES));
    for (i, o) in out.iter_mut().enumerate().take(n) {
        *o = all[i * all.len() / n];
    }
    (out, n as u8)
}

/// Son 3 örneğin yuva yuva ortalaması (`smooth_cpu` ile aynı pencere).
pub(super) fn smooth_cores(last: &mut Vec<[u8; CORES]>, cores: [u8; CORES]) -> [u8; CORES] {
    if last.len() == 3 {
        last.remove(0);
    }
    last.push(cores);
    std::array::from_fn(|i| {
        (last.iter().map(|c| u32::from(c[i])).sum::<u32>() / last.len() as u32) as u8
    })
}

/// Taskbar ve simge CPU'su: tray'e gelen son 3 örneğin (≈ 5 sn) ortalaması. Tek saniyelik ölçüm ekranda
/// sık sık "%100" yazdırıp zıplıyordu (ADR-0096); süren yük yine %100 görünür.
pub(super) fn smooth_cpu(last: &mut Vec<u16>, cpu: u16) -> u16 {
    if last.len() == 3 {
        last.remove(0);
    }
    last.push(cpu);
    (last.iter().map(|&v| u32::from(v)).sum::<u32>() / last.len() as u32) as u16
}

pub(super) fn session(f: &mut File) -> io::Result<()> {
    proto::write(
        f,
        &ClientMsg::Hello {
            proto: PROTO,
            role: Role::Tray,
        },
    )?;
    proto::write(
        f,
        &ClientMsg::Subscribe {
            channels: CH_SAMPLE | CH_TOP | CH_EVENT,
            rate_ms: RATE_MS,
        },
    )?;
    let mut cpu = Vec::with_capacity(3);
    let mut cores = Vec::with_capacity(3);
    let mut seq = 0u32;
    loop {
        match proto::read::<ServerMsg>(f)? {
            ServerMsg::Sample(s) => {
                let mut live = summarize(&s);
                live.cpu = smooth_cpu(&mut cpu, live.cpu);
                let (sorted, n) = sorted_cores(&s.cpu_core);
                (live.cores, live.core_n) = (smooth_cores(&mut cores, sorted), n);
                seq = seq.wrapping_add(1);
                live.seq = seq;
                post(Some(live));
            }
            // Çizim sonraki örnekle
            ServerMsg::Top(v) => {
                *lock(&TOP) = v
                    .into_iter()
                    .next()
                    .map(|e| (Instant::now(), e.name, e.cpu));
            }
            ServerMsg::Alarms(a) => {
                // Bağlanmadan önce Raise olmuş alarmlar (tray geç açıldı / servis yeniden başladı)
                if let Some(text) = snapshot_text(&a).filter(|_| balloons_on()) {
                    *lock(&BALLOON) = Some((false, text));
                }
                *lock(&ALARMS) = a;
                let live = *lock(&LATEST);
                post(live);
            }
            ServerMsg::Event {
                kind, name, value, ..
            } => {
                let text = on_event(&mut lock(&ALARMS), kind, &name, value);
                if let Some(text) = text.filter(|_| balloons_on()) {
                    *lock(&BALLOON) = Some((false, text));
                }
                let live = *lock(&LATEST);
                post(live); // tooltip / balon hemen
            }
            ServerMsg::Error { code } => return Err(io::Error::other(format!("{code:?}"))),
            _ => {}
        }
    }
}

/// Servis yoksa / koparsa ikon gri, 10 s'de bir yeniden dener (spek §8).
pub(super) fn pipe_loop() {
    loop {
        if let Ok(mut f) = connect() {
            let _ = session(&mut f);
        }
        lock(&ALARMS).clear();
        *lock(&TOP) = None;
        post(None);
        thread::sleep(RETRY);
    }
}
