//! Güvenlik istemi algılama (ADR-0037): ETW `Microsoft-Windows-Kernel-Process` gerçek zamanlı oturumu,
//! `consent.exe` (UAC) ve `PickerHost.exe` (güvenlik duvarı izni penceresi) başla/bitir. Polling yok: thread `ProcessTrace`'te bloklu, yalnız süreç başla/bitir olaylarında uyanır.
//! Config `[events] uac = false` iken hiç başlatılmaz.
use crate::etw::{self, Session, Spec};
use std::sync::mpsc::{Receiver, Sender, channel};
use windows_sys::{Win32::System::Diagnostics::Etw::EVENT_RECORD, core::GUID};

/// {22FB2CD6-0E7B-422B-A0C7-2FAD1FD0E716}
const KERNEL_PROCESS: GUID = GUID::from_u128(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716);
const KEYWORD_PROCESS: u64 = 0x10;
const ID_START: u16 = 1;
const ID_STOP: u16 = 2;

/// Olay seyrek (yalnız consent/PickerHost başla-bitir): varsayılan çekirdek başına tampon Private Bytes'ı
/// ~2 MB şişiriyordu (soak 2026-11-25); 4 KB × 2–4 tampon yeter.
const SPEC: Spec = Spec {
    name: "LowMonitor-UAC",
    provider: KERNEL_PROCESS,
    keyword: KEYWORD_PROCESS,
    ids: &[ID_START, ID_STOP],
    buffer_kb: 4,
    min_buffers: 2,
    max_buffers: 4,
};

/// Çalışan oturum; düşünce oturum durur, thread biter.
pub struct Uac {
    rx: Receiver<Change>,
    open: Open,
    _session: Session,
}

/// İzlenen görüntü adı (UTF-16 aranır, NUL sonlu) → alarm adı.
/// shortcut: PickerHost başka sistem seçicilerini de (Store dosya seçici) barındırır; ETW olayında komut satırı
/// (`FirewallNotificationDialogServer`) yok → nadiren yanlış `firewall` alarmı. Gerekirse tray komut satırını doğrular.
const WATCH: [(&[u8], &str); 2] = [
    (b"\\consent.exe\0", "uac"),
    (b"\\pickerhost.exe\0", "firewall"),
];

/// İstem süreci (PID, alarm adı, açıldı mı).
type Change = (u32, &'static str, bool);

/// Callback durumu: açık istemlerin (PID, alarm adı).
struct State {
    tx: Sender<Change>,
    open: Vec<(u32, &'static str)>,
}

/// Açık istemler, servis döngüsü tarafı. ETW kapanış olayı kaybolabilir (yoğun süreç açılışında tampon taşar);
/// ölü süreçler her tick'te ayıklanır ki alarm takılı kalmasın.
#[derive(Default)]
struct Open(Vec<(u32, &'static str)>);

impl Open {
    /// Yeni olayları işler; (alarm adı, açık mı) kenarlarını döner: o türden ilk açılış / son kapanış.
    fn step(
        &mut self,
        new: impl Iterator<Item = Change>,
        alive: impl Fn(u32) -> bool,
    ) -> Vec<(&'static str, bool)> {
        let mut edges = Vec::new();
        for (pid, name, on) in new {
            let had = self.has(name);
            self.0.retain(|o| o.0 != pid);
            if on {
                self.0.push((pid, name));
            }
            if had != self.has(name) {
                edges.push((name, on));
            }
        }
        for (_, name) in WATCH {
            let had = self.has(name);
            self.0.retain(|o| o.1 != name || alive(o.0));
            if had && !self.has(name) {
                edges.push((name, false));
            }
        }
        edges
    }

    fn has(&self, name: &str) -> bool {
        self.0.iter().any(|o| o.1 == name)
    }
}

impl Uac {
    /// Servis döngüsünden tick başına bir kez; açık istem yokken yalnız boş kanal denetimi.
    pub fn poll(&mut self) -> Vec<(&'static str, bool)> {
        self.open.step(self.rx.try_iter(), alive)
    }
}

/// Oturumu açar; hata = Win32 kodu (5: yetki yok).
pub fn start() -> Result<Uac, u32> {
    let (tx, rx) = channel();
    let state = Box::new(State {
        tx,
        open: Vec::new(),
    });
    Ok(Uac {
        rx,
        open: Open::default(),
        _session: etw::start(&SPEC, on_event, state)?,
    })
}

unsafe extern "system" fn on_event(e: *mut EVENT_RECORD) {
    // SAFETY: ETW geçerli kayıt verir; bağlam `start`'ta verilen `State` (yalnız bu thread kullanır).
    let (id, st, data) = unsafe { etw::record::<State>(e) };
    let Some(pid) = data
        .get(..4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    else {
        return;
    };
    let (name, opened) = match id {
        ID_START => match watched(data) {
            Some(n) => {
                // Kaçan ID_STOP / yeniden kullanılan PID: eski kayıt birikmesin
                st.open.retain(|o| o.0 != pid && alive(o.0));
                st.open.push((pid, n));
                (n, true)
            }
            None => return,
        },
        ID_STOP => match st.open.iter().position(|o| o.0 == pid) {
            Some(i) => (st.open.remove(i).1, false),
            None => return,
        },
        _ => return,
    };
    let _ = st.tx.send((pid, name, opened));
}

/// Başlangıç olayında izlenen görüntü adı varsa alarm adı.
fn watched(data: &[u8]) -> Option<&'static str> {
    WATCH.iter().find(|w| has_image(data, w.0)).map(|w| w.1)
}

/// Süreç hâlâ çalışıyor mu (erişilemeyen / yetkisiz → canlı say).
fn alive(pid: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, STILL_ACTIVE},
        System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    // SAFETY: handle bu fonksiyonda açılıp kapanır; çıkış kodu yerel değişkene yazılır.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            // Yalnız "böyle bir PID yok" ölü sayılır; erişim reddi (SYSTEM süreci) canlı kabul edilir
            return GetLastError() != ERROR_INVALID_PARAMETER;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code) != 0;
        CloseHandle(h);
        !ok || code == STILL_ACTIVE as u32
    }
}

/// Veride `...\<ad>.exe\0` var mı (UTF-16 LE, büyük/küçük harf duyarsız).
/// shortcut: TDH ile alan ayrıştırmak yerine veri içinde arar; olay sürümleri arası alan sırası değişse de çalışır.
fn has_image(data: &[u8], pat: &[u8]) -> bool {
    // Alan sırası bilinmediğinden iki hizalama da denenir (pratikte çift ofset); heap ayırmadan taranır.
    [data, data.get(1..).unwrap_or_default()]
        .into_iter()
        .any(|d| {
            d.as_chunks::<2>().0.windows(pat.len()).any(|w| {
                w.iter().zip(pat).all(|(c, &p)| {
                    let c = u16::from_le_bytes(*c);
                    c < 128 && (c as u8).to_ascii_lowercase() == p
                })
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str, offset: usize) -> Vec<u8> {
        let mut v = vec![0xAAu8; offset * 2]; // alan öncesi rastgele ikili veri yerine
        v.extend(s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        v
    }

    fn is_uac(d: &[u8]) -> bool {
        watched(d) == Some("uac")
    }

    #[test]
    fn open_edges_and_lost_stop() {
        let mut o = Open::default();
        let (up, f, u) = (|_| true, "firewall", "uac");
        assert_eq!(o.step([(1, f, true)].into_iter(), up), [(f, true)]);
        assert_eq!(
            o.step([(2, f, true), (3, u, true)].into_iter(), up),
            [(u, true)]
        );
        assert_eq!(o.step([(1, f, false)].into_iter(), up), []);
        assert_eq!(
            o.step([(9, f, false)].into_iter(), up),
            [],
            "bilinmeyen PID"
        );
        // 2'nin kapanış olayı kayıp: süreç ölünce alarm kapanır, uac sürer
        assert_eq!(o.step([].into_iter(), |p| p != 2), [(f, false)]);
        assert_eq!(o.step([(3, u, false)].into_iter(), up), [(u, false)]);
        assert!(o.0.is_empty());
    }

    #[test]
    fn detects_firewall_dialog() {
        let d = utf16(
            r"\Device\HarddiskVolume3\Windows\System32\PickerHost.exe",
            7,
        );
        assert_eq!(watched(&d), Some("firewall"));
        assert_eq!(watched(&utf16(r"\Device\X\notepad.exe", 1)), None);
    }

    #[test]
    fn detects_consent_only() {
        assert!(is_uac(&utf16(
            r"\Device\HarddiskVolume3\Windows\System32\consent.exe",
            20
        )));
        assert!(is_uac(&utf16(r"\DEVICE\X\WINDOWS\SYSTEM32\CONSENT.EXE", 3)));
        assert!(!is_uac(&utf16(r"\Device\X\myconsent.exe", 3)));
        assert!(!is_uac(&utf16(r"\Device\X\consent.exe.bak", 3)));
        assert!(!is_uac(&utf16(r"\Device\X\notepad.exe", 3)));
        assert!(!is_uac(&[]));
        let mut odd = vec![0u8];
        odd.extend(utf16(r"\Device\X\consent.exe", 2));
        assert!(is_uac(&odd), "tek ofset");
    }
}
