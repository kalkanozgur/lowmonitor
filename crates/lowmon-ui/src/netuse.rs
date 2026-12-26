//! Uygulama başına ağ kullanımı, son 24 saat (ADR-0094): Windows'un kendi kaydından (WinRT), yönetici
//! gerekmez. Yalnız Süreçler sekmesi açıkken okunur.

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

/// Arka plan okuyucusu; düşünce thread en geç süren sorgudan sonra çıkar.
pub struct Worker {
    rx: std::sync::mpsc::Receiver<Usage>,
    _stop: std::sync::mpsc::Sender<()>,
}

impl Worker {
    pub fn start() -> Option<Self> {
        #[cfg(windows)]
        {
            let (out, rx) = std::sync::mpsc::channel();
            let (_stop, stopped) = std::sync::mpsc::channel();
            std::thread::Builder::new()
                .name("net-usage".into())
                .spawn(move || win::run(out, stopped))
                .ok()?;
            Some(Self { rx, _stop })
        }
        #[cfg(not(windows))]
        None
    }

    /// Son okuma (varsa).
    pub fn latest(&self) -> Option<Usage> {
        self.rx.try_iter().last()
    }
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
            let w = super::super::Worker::start().unwrap();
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
}
