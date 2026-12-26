//! Süreçler'in ağ verisi, yalnız sekme açıkken: uygulama başına son 24 saat Windows'un kendi kaydından
//! (WinRT, ADR-0094), süreç başına anlık hız servisten (ADR-0095).

use std::collections::HashMap;

/// exe adı (küçük harf) → (indirilen, gönderilen) bayt.
pub type Usage = HashMap<String, (u64, u64)>;

/// `\device\harddiskvolume3\…\msedge.exe` → `msedge.exe`; yol olmayan kimlik eşlenmez.
// shortcut: paketli (Mağaza) uygulamaların kimliği yol değil, boş kalırlar; gerekirse paket ailesiyle eşle.
pub fn exe_name(id: &str) -> Option<String> {
    let (_, name) = id.rsplit_once('\\')?;
    (!name.is_empty()).then(|| name.to_lowercase())
}

/// Ağ başına kayıtların toplamı.
pub fn sum<'a>(parts: impl Iterator<Item = &'a Usage>) -> Usage {
    let mut out = Usage::new();
    for (name, (rx, tx)) in parts.flatten() {
        let e = out.entry(name.clone()).or_default();
        e.0 += rx;
        e.1 += tx;
    }
    out
}

/// PID → saniyede (alınan, gönderilen) bayt.
pub type Rates = HashMap<u32, (u64, u64)>;

/// Süreçler'e gelen son ağ verisi.
#[derive(Default)]
pub struct Data {
    pub day: Usage,
    pub rates: Rates,
}

impl Data {
    /// Uygulamanın son 24 saati.
    pub fn day_of(&self, name: &str) -> (u64, u64) {
        self.day
            .get(&name.to_lowercase())
            .copied()
            .unwrap_or_default()
    }
}

/// İki servis yanıtı arasındaki hız. `prev`'de olmayan süreç aralıkta başlamıştır (0'dan).
pub fn rates(prev: &Rates, now: &Rates, elapsed_ms: u64) -> Rates {
    now.iter()
        .filter_map(|(&pid, &(rx, tx))| {
            let (a, b) = prev.get(&pid).copied().unwrap_or_default();
            let per_s = |v: u64| v.saturating_mul(1000) / elapsed_ms.max(1);
            let r = (per_s(rx.saturating_sub(a)), per_s(tx.saturating_sub(b)));
            (r != (0, 0)).then_some((pid, r))
        })
        .collect()
}

/// Arka plan okuyucusu; düşünce thread en geç süren sorgudan sonra çıkar.
pub struct Worker<T> {
    rx: std::sync::mpsc::Receiver<T>,
    _stop: std::sync::mpsc::Sender<()>,
}

type Run<T> = fn(std::sync::mpsc::Sender<T>, std::sync::mpsc::Receiver<()>);

impl<T: Send + 'static> Worker<T> {
    fn spawn(name: &str, run: Run<T>) -> Option<Self> {
        let (out, rx) = std::sync::mpsc::channel();
        let (_stop, stopped) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || run(out, stopped))
            .ok()?;
        Some(Self { rx, _stop })
    }

    /// Son okuma (varsa).
    pub fn latest(&self) -> Option<T> {
        self.rx.try_iter().last()
    }
}

/// Windows kaydı okuyucusu.
pub fn day_worker() -> Option<Worker<Usage>> {
    #[cfg(windows)]
    return Worker::spawn("net-usage", win::run);
    #[cfg(not(windows))]
    None
}

/// Anlık hız okuyucusu; servis yoksa ya da eskiyse hiçbir şey göndermeden biter.
pub fn rate_worker() -> Option<Worker<Rates>> {
    #[cfg(windows)]
    return Worker::spawn("net-rate", win::run_rates);
    #[cfg(not(windows))]
    None
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    use windows::Foundation::DateTime;
    use windows::Networking::Connectivity::{
        ConnectionProfile, NetworkConnectivityLevel, NetworkInformation, NetworkUsageStates,
        TriStates,
    };

    /// Bağlı ağların okuma aralığı (Windows kaydı 30–60 s'de bir güncelliyor).
    const EVERY: Duration = Duration::from_secs(30);
    /// Bağlı olmayan ağın kaydı değişmez; yalnız 24 saatlik pencere kaydığı için yenilenir.
    const OFFLINE_EVERY: Duration = Duration::from_secs(3600);

    struct Net {
        name: String,
        profile: ConnectionProfile,
        connected: bool,
    }

    fn networks() -> windows::core::Result<Vec<Net>> {
        Ok(NetworkInformation::GetConnectionProfiles()?
            .into_iter()
            .filter_map(|profile| {
                Some(Net {
                    name: profile.ProfileName().ok()?.to_string(),
                    connected: profile.GetNetworkConnectivityLevel().ok()?
                        != NetworkConnectivityLevel::None,
                    profile,
                })
            })
            .collect())
    }

    /// Sorgular birlikte başlatılır: her biri ~0,7 s bekler, kayıtlı ağ onlarca olabilir.
    fn query(list: &[&Net]) -> Vec<(String, Usage)> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        // FILETIME: 1601'den beri 100 ns
        let at = |s: i64| DateTime {
            UniversalTime: (s + 11_644_473_600) * 10_000_000,
        };
        let states = NetworkUsageStates {
            Roaming: TriStates::DoNotCare,
            Shared: TriStates::DoNotCare,
        };
        let ops: Vec<_> = list
            .iter()
            .map(|n| {
                let op =
                    n.profile
                        .GetAttributedNetworkUsageAsync(at(now - 86_400), at(now), states);
                (n.name.clone(), op)
            })
            .collect();
        ops.into_iter()
            .filter_map(|(name, op)| {
                let apps = op.and_then(|op| op.join()).ok()?;
                let mut usage = Usage::new();
                for a in apps {
                    let id = a.AttributionId().map(|s| s.to_string());
                    let Some(exe) = id.ok().and_then(|id| exe_name(&id)) else {
                        continue;
                    };
                    let e = usage.entry(exe).or_default();
                    e.0 += a.BytesReceived().unwrap_or(0);
                    e.1 += a.BytesSent().unwrap_or(0);
                }
                Some((name, usage))
            })
            .collect()
    }

    /// Servise 2 s'de bir sorar; bağlantı açık oldukça servis dinler (ADR-0095).
    pub(super) fn run_rates(out: Sender<Rates>, stop: Receiver<()>) {
        use lowmon_core::proto::{self, ClientMsg, ServerMsg};
        let Ok(mut pipe) = crate::win::open_service() else {
            return;
        };
        let mut prev: Option<(Instant, Rates)> = None;
        loop {
            if proto::write(&mut pipe, &ClientMsg::QueryNet).is_err() {
                return;
            }
            // Eski servis bu mesajı tanımaz, bağlantıyı kapatır
            let Ok(ServerMsg::Net(list)) = proto::read(&mut pipe) else {
                return;
            };
            let now: Rates = list.into_iter().map(|(p, rx, tx)| (p, (rx, tx))).collect();
            if let Some((at, old)) = &prev
                && out
                    .send(rates(old, &now, at.elapsed().as_millis() as u64))
                    .is_err()
            {
                return;
            }
            prev = Some((Instant::now(), now));
            if stop.recv_timeout(Duration::from_secs(2)) != Err(RecvTimeoutError::Timeout) {
                return;
            }
        }
    }

    pub(super) fn run(out: Sender<Usage>, stop: Receiver<()>) {
        let mut nets: HashMap<String, (Instant, Usage)> = HashMap::new();
        loop {
            let Ok(list) = networks() else { return };
            // Önce bağlı ağlar (hızlı ilk değer), sonra okunmamış / eskimiş olanlar
            for connected in [true, false] {
                let ask: Vec<&Net> = list
                    .iter()
                    .filter(|n| n.connected == connected)
                    .filter(|n| {
                        connected
                            || nets
                                .get(&n.name)
                                .is_none_or(|(at, _)| at.elapsed() >= OFFLINE_EVERY)
                    })
                    .collect();
                if ask.is_empty() {
                    continue;
                }
                for (name, usage) in query(&ask) {
                    nets.insert(name, (Instant::now(), usage));
                }
                if out.send(sum(nets.values().map(|(_, u)| u))).is_err() {
                    return;
                }
            }
            if stop.recv_timeout(EVERY) != Err(RecvTimeoutError::Timeout) {
                return;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        /// Gerçek Windows kaydını okur; elle: `cargo test -p lowmon-ui real_usage -- --ignored --nocapture`.
        #[test]
        #[ignore]
        fn real_usage() {
            let t = std::time::Instant::now();
            let w = super::super::day_worker().unwrap();
            for _ in 0..2 {
                let u =
                    w.rx.recv_timeout(std::time::Duration::from_secs(60))
                        .unwrap();
                let total: u64 = u.values().map(|(r, t)| r + t).sum();
                println!(
                    "{:?}: {} uygulama, {} MB",
                    t.elapsed(),
                    u.len(),
                    total >> 20
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_sums() {
        let id = r"\device\harddiskvolume3\Program Files\Edge\MSEdge.exe";
        assert_eq!(exe_name(id).as_deref(), Some("msedge.exe"));
        assert_eq!(exe_name("SpotifyAB.SpotifyMusic_x!Spotify"), None);
        assert_eq!(exe_name(r"a\"), None);
        let a = Usage::from([("x.exe".into(), (1, 2))]);
        let b = Usage::from([("x.exe".into(), (10, 20)), ("y.exe".into(), (5, 0))]);
        let s = sum([&a, &b].into_iter());
        assert_eq!((s["x.exe"], s["y.exe"]), ((11, 22), (5, 0)));
    }

    #[test]
    fn rate_between_replies() {
        let prev = Rates::from([(1, (1000, 0)), (2, (50, 50))]);
        let now = Rates::from([(1, (5000, 0)), (2, (50, 50)), (3, (0, 2000))]);
        // değişmeyen süreç listede yok; yeni süreç sıfırdan sayılır
        assert_eq!(
            rates(&prev, &now, 2000),
            Rates::from([(1, (2000, 0)), (3, (0, 1000))])
        );
    }
}
