//! Süreç başına ağ baytı (ADR-0095): ETW `Microsoft-Windows-Kernel-Network`. Oturum yalnız bir istemci
//! sorduğu sürece (arayüzde Süreçler sekmesi açıkken) açıktır; kapalıyken maliyeti yoktur.
use crate::etw::{self, Session, Spec};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, AtomicU64, Ordering::Relaxed},
};
use windows_sys::{Win32::System::Diagnostics::Etw::EVENT_RECORD, core::GUID};

/// TCP 10/11 (v4), 26/27 (v6); UDP 42/43 (v4), 58/59 (v6): çift = gönderme, tek = alma.
const SPEC: Spec = Spec {
    name: "LowMonitor-Net",
    provider: GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88),
    keyword: 0x10 | 0x20, // IPv4, IPv6
    ids: &[10, 11, 26, 27, 42, 43, 58, 59],
    buffer_kb: 32,
    min_buffers: 4,
    max_buffers: 16,
};

/// Ağ kullanan süreç sayısı sınırı.
// shortcut: oturum boyunca 1024'ten çok PID ağ kullanırsa sonrakiler sayılmaz; oturum sekme kapanınca sıfırlanır.
const SLOTS: usize = 1024;

#[derive(Default)]
struct Slot {
    /// PID + 1; 0 = boş.
    key: AtomicU32,
    rx: AtomicU64,
    tx: AtomicU64,
}

/// Açık adresli tablo: tek yazan (ETW thread'i), okuyanlar kilitsiz.
struct Table(Box<[Slot]>);

impl Table {
    fn new() -> Self {
        Self((0..SLOTS).map(|_| Slot::default()).collect())
    }

    fn add(&self, pid: u32, bytes: u32, sent: bool) {
        let key = pid.wrapping_add(1);
        let start = pid as usize / 4; // PID'ler 4'ün katı
        for i in 0..SLOTS {
            let s = &self.0[(start + i) % SLOTS];
            let k = s.key.load(Relaxed);
            if k == 0 {
                s.key.store(key, Relaxed);
            } else if k != key {
                continue;
            }
            let total = if sent { &s.tx } else { &s.rx };
            total.fetch_add(bytes.into(), Relaxed);
            return;
        }
    }

    /// (PID, alınan, gönderilen): oturum başından beri.
    fn read(&self) -> Vec<(u32, u64, u64)> {
        self.0
            .iter()
            .filter_map(|s| {
                let k = s.key.load(Relaxed);
                (k != 0).then(|| (k - 1, s.rx.load(Relaxed), s.tx.load(Relaxed)))
            })
            .collect()
    }

    /// Olay: PID u32, bayt u32, hedef ve kaynak adres. Geri döngü (yerel süreçler arası) sayılmaz.
    fn event(&self, id: u16, data: &[u8]) {
        let (Some(pid), Some(size)) = (word(data, 0), word(data, 4)) else {
            return;
        };
        let v6 = matches!(id, 26 | 27 | 58 | 59);
        let loopback = if v6 {
            data.get(8..24) == Some(&std::net::Ipv6Addr::LOCALHOST.octets())
        } else {
            data.get(8) == Some(&127)
        };
        if !loopback {
            self.add(pid, size, id.is_multiple_of(2));
        }
    }
}

fn word(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// Açık oturum ve onu kullanan istemci sayısı.
struct Shared {
    users: usize,
    open: Option<(Session, Arc<Table>)>,
}

static NET: Mutex<Shared> = Mutex::new(Shared {
    users: 0,
    open: None,
});

/// Bir istemcinin oturumdaki payı; sonuncusu düşünce oturum kapanır.
pub struct Watch(Arc<Table>);

/// Hata = Win32 kodu (5: yetki yok).
pub fn watch() -> Result<Watch, u32> {
    let mut g = NET.lock().unwrap_or_else(|e| e.into_inner());
    let table = match &g.open {
        Some((_, t)) => t.clone(),
        None => {
            let table = Arc::new(Table::new());
            let session = etw::start(&SPEC, on_event, Box::new(table.clone()))?;
            g.open = Some((session, table.clone()));
            table
        }
    };
    g.users += 1;
    Ok(Watch(table))
}

impl Watch {
    pub fn read(&self) -> Vec<(u32, u64, u64)> {
        self.0.read()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // Kilit altında kapanır: aynı adlı yeni oturum eskisinin durdurmasına yakalanmasın
        let mut g = NET.lock().unwrap_or_else(|e| e.into_inner());
        g.users -= 1;
        if g.users == 0 {
            g.open = None;
        }
    }
}

unsafe extern "system" fn on_event(e: *mut EVENT_RECORD) {
    // SAFETY: ETW geçerli kayıt verir; bağlam `watch`'ta verilen `Arc<Table>`.
    let (id, table, data) = unsafe { etw::record::<Arc<Table>>(e) };
    table.event(id, data);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(pid: u32, size: u32, dst: &[u8]) -> Vec<u8> {
        let mut v = pid.to_le_bytes().to_vec();
        v.extend(size.to_le_bytes());
        v.extend(dst);
        v
    }

    #[test]
    fn counts_by_pid_and_skips_loopback() {
        let t = Table::new();
        t.event(10, &data(400, 100, &[8, 8, 8, 8])); // TCP gönderme
        t.event(11, &data(400, 70, &[8, 8, 8, 8])); // TCP alma
        t.event(42, &data(400, 5, &[1, 1, 1, 1])); // UDP gönderme
        t.event(43, &data(4, 9, &[1, 1, 1, 1]));
        t.event(10, &data(400, 999, &[127, 0, 0, 1]));
        t.event(26, &data(400, 999, &std::net::Ipv6Addr::LOCALHOST.octets()));
        t.event(11, &[1, 2, 3]); // bozuk veri
        let mut r = t.read();
        r.sort_unstable();
        assert_eq!(r, [(4, 9, 0), (400, 70, 105)]);
    }

    /// Gerçek oturum (yönetici gerekir): `cargo test -p lowmon-svc --no-run`, sonra exe'yi yükseltilmiş
    /// konsolda `real_session --ignored --nocapture` ile çalıştır.
    #[test]
    #[ignore]
    fn real_session() {
        let w = watch().expect("ETW oturumu");
        std::thread::sleep(std::time::Duration::from_secs(15));
        let mut r = w.read();
        r.sort_by_key(|e| std::cmp::Reverse(e.1 + e.2));
        let top = &r[..r.len().min(8)];
        println!("{} süreç; (pid, alınan, gönderilen): {top:?}", r.len());
    }

    #[test]
    fn full_table_drops_new_pids() {
        let t = Table::new();
        for pid in 0..SLOTS as u32 + 5 {
            t.add(pid * 4, 1, false);
        }
        assert_eq!(t.read().len(), SLOTS);
        t.add(0, 1, false); // tablodaki süreç sayılmaya devam eder
        assert!(t.read().contains(&(0, 2, 0)));
    }
}
