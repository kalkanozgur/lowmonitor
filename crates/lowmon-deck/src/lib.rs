//! LowDeck PC sunucusu (LowDeck ADR-0002/0003, LM ADR-0031). Kullanıcı oturumunda, tray süreci içinde çalışır.
//! Tray'den bağımsız: `start(cfg) -> Running`; menü/ikon tray'in işi (`Hub::on_client`).
//!
//! Thread modeli (async yok, polling yok):
//! - accept: loopback'te yeni bağlantı eskisinin yerine geçer; LAN'da ≤ 4 telefon, aynı IP eskisinin yerine (ADR-0036).
//! - client: telefondan okur, komutları audio/media thread'lerine kanalla iletir.
//! - audio / media (`win.rs`): COM/WinRT nesnelerinin sahibi, `recv`'de bloklu;
//!   Windows olayları (volume callback, SMTC event) kanala mesaj bırakır.
//! - lowmon (`lowmon.rs`): telefon metriklere aboneyken `\\.\pipe\LowMonitor`'a Viewer
//!   olarak bağlanır; abone yokken pipe kapalı, thread `Want`'ta uyur.
//! - `Hub`: son durumu tutar, yalnız gerçekten değişince istemciye push eder.

// Windows dışında yalnız testler derlenir (CI Linux); gerisi kullanılmaz.
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

use lowdeck_proto::*;
use std::io::{BufReader, BufWriter};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[macro_use]
pub mod log;
mod aicfg;
pub mod procs;
mod report;
pub mod tomlw;
/// Tray AI yayını için (ADR-0032).
pub use lowdeck_proto::{AI_TEXT_MAX, AiUsage, AiWindow, EventItem, Sensors};
mod lowmon;
pub use lowmon::MINUTE_ABOVE_MS;
#[cfg(windows)]
mod power;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::utc_offset_s;

#[cfg(not(test))]
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
#[cfg(test)]
const HELLO_TIMEOUT: Duration = Duration::from_millis(300);
/// İstemci 25 s'de bir ping atar; bu sürede hiçbir şey gelmezse bağlantı ölü.
const READ_TIMEOUT: Duration = Duration::from_secs(90);
/// Yavaş/kaybolmuş istemci Hub kilidini bu süreden uzun tutamaz.
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);
/// Win32 `ERROR_NOT_SUPPORTED`: güç komutu bu arka uçta yok (Windows dışı, test).
const ERROR_NOT_SUPPORTED: i32 = 50;

// ---------------- Hub ----------------

#[derive(Default)]
pub struct Hub {
    inner: Mutex<HubInner>,
    /// Bağlı telefonların adları (`phone_name`): tray UI thread'i, soket yazımı (≤ 2 s) süren `inner`'i
    /// beklemesin. `changed` günceller; kilit sırası `inner` → `phones`.
    phones: Mutex<Option<String>>,
    /// Bağlı telefon değişince çağrılır (tray ikonu). Kilit dışında çağrılır.
    pub on_client: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
    /// Bağlı telefon metriklere abone mi (lowmon thread bunu bekler).
    pub want: Want,
    /// En az bir istemci `TOPIC_PROCS` abonesi mi (süreç tarama thread'i bunu bekler, ADR-0009).
    pub want_procs: Want,
    /// `deck.toml` `power = false` (ADR-0044): güç komutları `POWER_DISABLED` ile reddedilir. `listen` ayarlar.
    pub power_off: std::sync::atomic::AtomicBool,
}

/// Koşul değişkenli bayrak: lowmon thread abonelik yokken burada uyur (sıfır uyanma).
#[derive(Default)]
pub struct Want {
    on: Mutex<bool>,
    cv: std::sync::Condvar,
}

impl Want {
    fn set(&self, v: bool) {
        let mut g = self.on.lock().unwrap_or_else(|e| e.into_inner());
        if *g != v {
            *g = v;
            self.cv.notify_all();
        }
    }

    pub fn get(&self) -> bool {
        *self.on.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `true` olana kadar bekler.
    pub fn wait_on(&self) {
        let g = self.on.lock().unwrap_or_else(|e| e.into_inner());
        drop(
            self.cv
                .wait_while(g, |on| !*on)
                .unwrap_or_else(|e| e.into_inner()),
        );
    }

    /// `d` kadar bekler, abonelik biterse erken döner.
    pub fn sleep_while_on(&self, d: Duration) {
        let g = self.on.lock().unwrap_or_else(|e| e.into_inner());
        drop(
            self.cv
                .wait_timeout_while(g, d, |on| *on)
                .unwrap_or_else(|e| e.into_inner()),
        );
    }
}

struct Client {
    id: u64,
    slot: usize,
    /// Uzak adres: aynı IP'den yeni LAN bağlantısı = aynı telefonun yeniden bağlanışı (ADR-0036).
    ip: Option<IpAddr>,
    name: String,
    w: BufWriter<TcpStream>,
    metrics: bool,
    events: bool,
    ai: bool,
    sensors: bool,
    procs: bool,
    /// Süreç görünümü (`C2S::ProcView`): sıralama + küçük harf süzgeç.
    sort: procs::SortBy,
    filter: String,
}

/// Yuva = dinleyici (ADR-0003): LAN (telefon) ve loopback (PC arayüzü) birbirini düşürmez.
pub const SLOT_LAN: usize = 0;
pub const SLOT_LOCAL: usize = 1;
/// LAN yuvasında aynı anda en çok bu kadar telefon (ADR-0036; `lowmon-net` `max_clients` ile aynı).
const MAX_PHONES: usize = 4;

#[derive(Default)]
struct HubInner {
    audio: AudioState,
    media: MediaState,
    next_id: u64,
    clients: Vec<Client>,
    /// LowMonitor aktif alarm listesi (pipe `Alarms` + olaylar); yeni olay abonesine ilk çerçeve.
    alarms: Vec<String>,
    /// Kullanıcının kapattığı, kaynağında hâlâ açık alarmlar: yeniden Raise / Clear olana dek gösterilmez (ADR-0056).
    dismissed: Vec<String>,
    /// Son AI kullanımı (tray `lowmon-ai`, ADR-0032); yeni `TOPIC_AI` abonesine ilk çerçeve.
    ai: Option<AiUsage>,
    /// Son tray sensör okuması (ADR-0033); yeni `TOPIC_SENSORS` abonesine ilk çerçeve.
    sensors: Option<Sensors>,
    /// Son süreç taraması (CPU'ya göre sıralı); görünüm değişince yeniden süzülür.
    rows: Vec<procs::Row>,
}

/// İstemcinin görünümüne göre ilk `PROCS_MAX` süreç.
fn procs_frame(rows: &[procs::Row], sort: procs::SortBy, filter: &str) -> S2C {
    let mut v: Vec<&procs::Row> = rows.iter().filter(|r| procs::matches(r, filter)).collect();
    let total = v.len().min(u16::MAX as usize) as u16;
    procs::sort_rows(&mut v, sort);
    S2C::Procs {
        total,
        items: v
            .into_iter()
            .take(PROCS_MAX)
            .map(|r| ProcItem {
                protected: procs::protected(r.pid, &r.name),
                pid: r.pid,
                ctime: r.ctime,
                name: r.name.chars().take(PROC_NAME_MAX).collect(),
                cpu: r.cpu,
                ws_mb: r.ws_mb,
            })
            .collect(),
    }
}

impl HubInner {
    /// `pick` uyan istemcilere yazar; false: en az biri yazma hatasıyla düşürüldü.
    fn send_to(&mut self, msg: &S2C, pick: impl Fn(&Client) -> bool) -> bool {
        let n = self.clients.len();
        self.clients.retain_mut(|c| {
            let bad = pick(c) && write_frame(&mut c.w, msg).is_err();
            if bad {
                let _ = c.w.get_ref().shutdown(Shutdown::Both);
            }
            !bad
        });
        self.clients.len() == n
    }

    fn by_id(&mut self, id: u64) -> Option<&mut Client> {
        self.clients.iter_mut().find(|c| c.id == id)
    }

    fn phones(&self) -> impl Iterator<Item = &Client> {
        self.clients.iter().filter(|c| c.slot == SLOT_LAN)
    }
}

impl Hub {
    fn lock(&self) -> std::sync::MutexGuard<'_, HubInner> {
        // Zehirlenmiş kilit: içerik yalnız önbellek + soket, kullanmaya devam etmek güvenli.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// İstemci ya da aboneliği değişti: tray + lowmon'a bildir. Kilit dışında çağrılır.
    fn changed(&self) {
        let g = self.lock();
        let want = g.clients.iter().any(|c| c.metrics || c.events);
        let want_procs = g.clients.iter().any(|c| c.procs);
        let names: Vec<&str> = g.phones().map(|c| c.name.as_str()).collect();
        *self.phones.lock().unwrap_or_else(|e| e.into_inner()) =
            (!names.is_empty()).then(|| names.join(", "));
        drop(g); // ad kilit altında yazılır: eşzamanlı iki `changed` eskisini bırakmasın
        self.want.set(want);
        self.want_procs.set(want_procs);
        if let Some(f) = self.on_client.get() {
            f();
        }
    }

    fn subscribe(&self, id: u64, t: Topics) {
        let mut g = self.lock();
        let alarms = S2C::Alarms(g.alarms.clone());
        let ai = S2C::Ai(g.ai.clone());
        let sensors = g.sensors.map(S2C::Sensors);
        let rows = std::mem::take(&mut g.rows);
        if let Some(c) = g.by_id(id) {
            let new_procs = t & TOPIC_PROCS != 0 && !c.procs && !rows.is_empty();
            let new_events = t & TOPIC_EVENTS != 0 && !c.events;
            let new_ai = t & TOPIC_AI != 0 && !c.ai;
            let new_sensors = t & TOPIC_SENSORS != 0 && !c.sensors;
            c.metrics = t & TOPIC_METRICS != 0;
            c.events = t & TOPIC_EVENTS != 0;
            c.ai = t & TOPIC_AI != 0;
            c.sensors = t & TOPIC_SENSORS != 0;
            c.procs = t & TOPIC_PROCS != 0;
            if (new_procs && write_frame(&mut c.w, &procs_frame(&rows, c.sort, &c.filter)).is_err())
                || (new_events && write_frame(&mut c.w, &alarms).is_err())
                || (new_ai && write_frame(&mut c.w, &ai).is_err())
                || (new_sensors
                    && sensors
                        .as_ref()
                        .is_some_and(|m| write_frame(&mut c.w, m).is_err()))
            {
                let _ = c.w.get_ref().shutdown(Shutdown::Both);
            }
        }
        g.rows = rows;
        drop(g);
        self.changed();
    }

    /// `C2S::ProcView`: görünümü kaydeder, önbellekten hemen yanıtlar (sonraki tarama beklenmez).
    fn set_view(&self, id: u64, sort: u8, filter: &str) {
        let mut g = self.lock();
        let rows = std::mem::take(&mut g.rows);
        let mut bad = false;
        if let Some(c) = g.by_id(id) {
            c.sort = if sort == 1 {
                procs::SortBy::Ram
            } else {
                procs::SortBy::Cpu
            };
            c.filter = filter
                .chars()
                .take(PROC_FILTER_MAX)
                .collect::<String>()
                .to_lowercase();
            if c.procs && !rows.is_empty() {
                bad = write_frame(&mut c.w, &procs_frame(&rows, c.sort, &c.filter)).is_err();
                if bad {
                    let _ = c.w.get_ref().shutdown(Shutdown::Both);
                }
            }
        }
        g.rows = rows;
        drop(g);
        if bad {
            self.changed();
        }
    }

    /// Süreç tarama thread'i: önbellek + her abonenin görünümüyle.
    pub fn push_procs(&self, rows: Vec<procs::Row>) {
        let mut g = self.lock();
        let n = g.clients.len();
        g.clients.retain_mut(|c| {
            let bad =
                c.procs && write_frame(&mut c.w, &procs_frame(&rows, c.sort, &c.filter)).is_err();
            if bad {
                let _ = c.w.get_ref().shutdown(Shutdown::Both);
            }
            !bad
        });
        let ok = g.clients.len() == n;
        g.rows = rows;
        drop(g);
        if !ok {
            self.changed();
        }
    }

    /// Abone kalmayınca: eski liste yeni aboneye bayat gösterilmesin.
    pub fn clear_procs(&self) {
        self.lock().rows.clear();
    }

    /// Yalnız abone istemcilere; önbelleğe alınmaz (eski örnek göstermek yanıltıcı).
    pub fn push_metrics(&self, msg: S2C) {
        if !self.lock().send_to(&msg, |c| c.metrics) {
            self.changed();
        }
    }

    /// Pipe `Alarms`: önbellek + olay abonelerine.
    pub fn set_alarms(&self, mut alarms: Vec<String>) {
        let mut g = self.lock();
        g.dismissed.retain(|d| alarms.contains(d));
        alarms.retain(|a| !g.dismissed.contains(a));
        g.alarms = alarms.clone();
        if !g.send_to(&S2C::Alarms(alarms), |c| c.events) {
            drop(g);
            self.changed();
        }
    }

    /// Pipe `Event`: aktif listeyi günceller + olay abonelerine.
    pub fn push_event(&self, e: EventItem) {
        let mut g = self.lock();
        if e.kind < 2 {
            g.dismissed.retain(|d| *d != e.name);
        }
        match e.kind {
            0 if !g.alarms.contains(&e.name) => g.alarms.push(e.name.clone()),
            1 => g.alarms.retain(|a| *a != e.name),
            _ => {}
        }
        if !g.send_to(&S2C::Event(e), |c| c.events) {
            drop(g);
            self.changed();
        }
    }

    /// Aktif alarmları kapatır (ADR-0056): arayüz + telefon listesi boşalır, olay kaydı ve kural etkilenmez.
    pub fn dismiss_alarms(&self) {
        let mut g = self.lock();
        let a = std::mem::take(&mut g.alarms);
        g.dismissed.extend(a);
        if !g.send_to(&S2C::Alarms(Vec::new()), |c| c.events) {
            drop(g);
            self.changed();
        }
    }

    /// Tray `lowmon-ai`: değiştiyse önbellek + AI abonelerine.
    pub fn set_ai(&self, a: Option<AiUsage>) {
        let mut g = self.lock();
        if g.ai == a {
            return;
        }
        g.ai = a.clone();
        if !g.send_to(&S2C::Ai(a), |c| c.ai) {
            drop(g);
            self.changed();
        }
    }

    /// Tray sensör iş parçacığı: önbellek + sensör abonelerine (ADR-0033).
    pub fn set_sensors(&self, v: Sensors) {
        let mut g = self.lock();
        g.sensors = Some(v);
        if !g.send_to(&S2C::Sensors(v), |c| c.sensors) {
            drop(g);
            self.changed();
        }
    }

    /// En az bir istemci sensörlere abone mi (tray sensör iş parçacığını buna göre açar).
    pub fn wants_sensors(&self) -> bool {
        self.lock().clients.iter().any(|c| c.sensors)
    }

    /// Herhangi bir telefon (LAN yuvası) olaylara abone mi: perde inikken sıcaklık alarmı için tray sensörleri okumaya devam eder.
    /// PC arayüzü sayılmaz (açık kaldıkça sensör iş parçacığı uyanık kalmasın).
    pub fn phone_wants_events(&self) -> bool {
        self.lock().phones().any(|c| c.events)
    }

    /// Tray için: bağlı telefonların adları `", "` ile (LAN yuvası; PC arayüzü sayılmaz).
    pub fn phone_name(&self) -> Option<String> {
        self.phones
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn push(&self, msg: S2C) {
        let ok = self.lock().send_to(&msg, |_| true);
        if !ok {
            self.changed();
        }
    }

    pub fn set_audio(&self, a: AudioState) {
        let mut g = self.lock();
        if g.audio != a {
            g.audio = a.clone();
            drop(g);
            self.push(S2C::Audio(a));
        }
    }

    /// Volume callback cihaz adını vermez; ad önbellekten korunur.
    pub fn set_audio_level(&self, volume: u8, muted: bool) {
        let device = self.lock().audio.device.clone();
        self.set_audio(AudioState {
            volume,
            muted,
            device,
        });
    }

    pub fn set_media(&self, m: MediaState) {
        let mut g = self.lock();
        if g.media != m {
            g.media = m.clone();
            drop(g);
            self.push(S2C::Media(m));
        }
    }

    /// Welcome + tam durumu kilit altında yazar: arada push kaçmaz/araya girmez.
    /// Kapatılan önceki istemci: loopback'te yuvadaki, LAN'da aynı IP'li (ADR-0036).
    /// LAN dolu (`MAX_PHONES`) → `None`, bağlantı kapanır. Dönen id ile `reply`/`detach` yapılır.
    fn attach(
        &self,
        slot: usize,
        ip: Option<IpAddr>,
        name: String,
        mut w: BufWriter<TcpStream>,
    ) -> Option<u64> {
        let mut g = self.lock();
        let same = |c: &Client| c.slot == slot && (slot != SLOT_LAN || c.ip == ip);
        if slot == SLOT_LAN && g.phones().filter(|c| !same(c)).count() >= MAX_PHONES {
            log!("- LAN dolu ({MAX_PHONES} telefon): {ip:?} reddedildi");
            return None;
        }
        let hello = [
            S2C::Welcome {
                proto: PROTO_VERSION,
                server: server_name(),
            },
            S2C::Audio(g.audio.clone()),
            S2C::Media(g.media.clone()),
        ];
        for m in &hello {
            write_frame(&mut w, m).ok()?;
        }
        g.clients.retain(|c| {
            if same(c) {
                let _ = c.w.get_ref().shutdown(Shutdown::Both);
            }
            !same(c)
        });
        g.next_id += 1;
        let id = g.next_id;
        g.clients.push(Client {
            id,
            slot,
            ip,
            name,
            w,
            metrics: false,
            events: false,
            ai: false,
            sensors: false,
            procs: false,
            sort: procs::SortBy::Cpu,
            filter: String::new(),
        });
        drop(g);
        self.changed();
        Some(id)
    }

    fn reply(&self, id: u64, msg: &S2C) {
        if !self.lock().send_to(msg, |c| c.id == id) {
            self.changed();
        }
    }

    /// Bağlı istemcileri düşürür (ayar yeniden yüklendi).
    fn kick(&self) {
        let old = std::mem::take(&mut self.lock().clients);
        for c in &old {
            let _ = c.w.get_ref().shutdown(Shutdown::Both);
        }
        if !old.is_empty() {
            self.changed();
        }
    }

    fn detach(&self, id: u64) {
        let mut g = self.lock();
        let n = g.clients.len();
        g.clients.retain(|c| c.id != id);
        let found = g.clients.len() != n;
        drop(g);
        if found {
            self.changed();
        }
    }
}

fn server_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "pc".into())
}

/// Komutların gideceği arka uç (Windows'ta audio/media thread kanalları).
pub trait Backend: Send + Sync {
    fn audio(&self, cmd: AudioCmd);
    fn media(&self, cmd: MediaCmd);
    /// Tuş kilidi (ADR-0008); varsayılan: yok.
    fn lock(&self) {}
    /// LowMonitor olay geçmişi (pipe `QueryEvents`); hata/servis yok → boş.
    fn events(&self, _from_ms: u64, _to_ms: u64) -> Vec<EventItem> {
        Vec::new()
    }
    /// LowMonitor metrik geçmişi, `n` kova (ADR-0005): (step_ms, kovalar); hata/servis yok → boş.
    fn history(&self, _from_ms: u64, _to_ms: u64, _n: u16) -> (u64, Vec<Option<HistPoint>>) {
        (0, Vec::new())
    }
    /// Süreç sonlandır (ADR-0009, yetki = token); dönüş `procs::exit::*`.
    fn kill(&self, _pid: u32, _ctime: i64) -> i32 {
        procs::exit::FAILED
    }
    /// Sıcaklık/GPU geçmişi, `QueryHistory` ile aynı kovalar.
    fn temp_history(&self, _from_ms: u64, _to_ms: u64, _n: u16) -> (u64, Vec<Option<TempPoint>>) {
        (0, Vec::new())
    }
    fn ai_report(&self, _view: u8) -> AiReport {
        AiReport::default()
    }
    /// PC `ai.toml` (ADR-0010): (ayar, hata).
    fn ai_config(&self) -> (AiConfig, String) {
        (AiConfig::default(), "unsupported".into())
    }
    fn set_ai_config(&self, _cfg: &AiConfig) -> (AiConfig, String) {
        (AiConfig::default(), "unsupported".into())
    }
    /// PC güç komutu (ADR-0044, LowDeck ADR-0012): (sonuç kodu, geri sayım s). Varsayılan: desteklenmiyor.
    fn power(&self, _cmd: PowerCmd) -> (i32, u16) {
        (ERROR_NOT_SUPPORTED, 0)
    }
}

// ---------------- Bağlantı ----------------

/// Yuva yerel adresten: loopback dinleyici → PC arayüzü, diğeri → telefon (ADR-0003).
fn handle(
    stream: TcpStream,
    token: &str,
    hub: &Hub,
    backend: &dyn Backend,
) -> Result<(), FrameError> {
    let local = stream.local_addr().is_ok_and(|a| a.ip().is_loopback());
    handle_in(
        stream,
        if local { SLOT_LOCAL } else { SLOT_LAN },
        token,
        hub,
        backend,
    )
}

fn handle_in(
    stream: TcpStream,
    slot: usize,
    token: &str,
    hub: &Hub,
    backend: &dyn Backend,
) -> Result<(), FrameError> {
    let peer = stream.peer_addr().ok();
    stream.set_nodelay(true).ok();
    stream.set_write_timeout(Some(WRITE_TIMEOUT)).ok();
    // Timeout'lar okuyan handle'a: Windows'ta try_clone'lu handle SO_RCVTIMEO'yu paylaşmıyor.
    let mut rd = BufReader::new(stream.try_clone()?);
    rd.get_ref().set_read_timeout(Some(HELLO_TIMEOUT)).ok();
    let mut buf = [0u8; MAX_FRAME];

    match read_frame::<_, C2S>(&mut rd, &mut buf)? {
        C2S::Hello {
            proto,
            token: t,
            name,
        } => {
            let err = if proto != PROTO_VERSION {
                Some(ErrorCode::BadVersion)
            } else if t != token {
                // shortcut: sabit zamanlı karşılaştırma ve hatalı deneme cezası yok; LAN + eşleştirme gelince (PROTOCOL §5).
                Some(ErrorCode::BadToken)
            } else {
                None
            };
            if let Some(e) = err {
                log!("- reddedildi: {peer:?} ({e:?})");
                write_frame(&mut BufWriter::new(stream), &S2C::Error(e))?;
                return Ok(());
            }
            log!("+ bağlandı: {name} {peer:?}");
            rd.get_ref().set_read_timeout(Some(READ_TIMEOUT)).ok();
            let ip = peer.map(|p| p.ip());
            let Some(id) = hub.attach(slot, ip, name, BufWriter::new(stream)) else {
                return Ok(());
            };
            session(&mut rd, &mut buf, id, hub, backend)
        }
        _ => Ok(()),
    }
}

fn session(
    rd: &mut BufReader<TcpStream>,
    buf: &mut [u8; MAX_FRAME],
    id: u64,
    hub: &Hub,
    backend: &dyn Backend,
) -> Result<(), FrameError> {
    let r = (|| loop {
        match read_frame::<_, C2S>(rd, buf)? {
            C2S::Ping(n) => hub.reply(id, &S2C::Pong(n)),
            // Sonuç Windows olayı ile (gerçekten değişirse) push edilir.
            C2S::Audio(cmd) => backend.audio(cmd),
            C2S::Media(cmd) => backend.media(cmd),
            C2S::Lock => backend.lock(),
            C2S::Power(cmd) => {
                let (code, delay_s) = if hub.power_off.load(std::sync::atomic::Ordering::Relaxed) {
                    (POWER_DISABLED, 0)
                } else {
                    backend.power(cmd)
                };
                log!("güç: {cmd:?} → {code}");
                hub.reply(id, &S2C::PowerResult { cmd, code, delay_s });
            }
            C2S::Subscribe(t) => hub.subscribe(id, t),
            // Bu istemcinin okuma thread'inde bloklu; diğer istemciler etkilenmez.
            C2S::QueryEvents { from_ms, to_ms } => {
                for chunk in backend.events(from_ms, to_ms).chunks(EVENTS_PER_FRAME) {
                    hub.reply(id, &S2C::Events(chunk.to_vec()));
                }
                hub.reply(id, &S2C::Events(Vec::new())); // bitti
            }
            C2S::QueryHistory {
                from_ms,
                to_ms,
                points,
            } => {
                let (step_ms, v) =
                    backend.history(from_ms, to_ms, points.clamp(1, HIST_POINTS_MAX));
                for chunk in v.chunks(HIST_PER_FRAME) {
                    hub.reply(
                        id,
                        &S2C::History {
                            from_ms,
                            step_ms,
                            points: chunk.to_vec(),
                        },
                    );
                }
                hub.reply(
                    id,
                    &S2C::History {
                        from_ms,
                        step_ms,
                        points: Vec::new(),
                    },
                ); // bitti
            }
            C2S::ProcView { sort, filter } => hub.set_view(id, sort, &filter),
            C2S::Kill { pid, ctime } => {
                let code = backend.kill(pid, ctime);
                log!("sonlandır: pid {pid} → {code}");
                hub.reply(id, &S2C::KillResult { pid, code });
            }
            C2S::QueryTempHistory {
                from_ms,
                to_ms,
                points,
            } => {
                let (step_ms, v) =
                    backend.temp_history(from_ms, to_ms, points.clamp(1, HIST_POINTS_MAX));
                for chunk in v.chunks(HIST_PER_FRAME) {
                    hub.reply(
                        id,
                        &S2C::TempHistory {
                            from_ms,
                            step_ms,
                            points: chunk.to_vec(),
                        },
                    );
                }
                hub.reply(
                    id,
                    &S2C::TempHistory {
                        from_ms,
                        step_ms,
                        points: Vec::new(),
                    },
                ); // bitti
            }
            C2S::QueryAiReport { view } => hub.reply(id, &S2C::AiReport(backend.ai_report(view))),
            C2S::QueryAiConfig => {
                let (cfg, error) = backend.ai_config();
                hub.reply(id, &S2C::AiConfig { cfg, error });
            }
            C2S::SetAiConfig(new) => {
                let (cfg, error) = backend.set_ai_config(&new);
                log!(
                    "ai.toml telefondan: {}",
                    if error.is_empty() {
                        "kaydedildi"
                    } else {
                        &error
                    }
                );
                hub.reply(id, &S2C::AiConfig { cfg, error });
            }
            C2S::Hello { .. } => hub.reply(id, &S2C::Error(ErrorCode::Unsupported)),
        }
    })();
    hub.detach(id);
    r
}

// ---------------- Ayar ----------------

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct Config {
    /// Bu PC'nin LAN IP'si (telefonunki değil).
    pub bind: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub token: String,
    /// Telefondan uyku/kapat/yeniden başlat (ADR-0044). Yoksa açık.
    #[serde(default = "yes")]
    pub power: bool,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

fn yes() -> bool {
    true
}

fn appdata() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| ".".into())
}

/// `%APPDATA%\LowMonitor\deck.toml` (ADR-0031 §4), `net.toml` yanında.
pub fn config_path() -> PathBuf {
    appdata().join("LowMonitor").join("deck.toml")
}

/// LowDeck agent ayarı: yalnız ilk açılışta göç için okunur, silinmez (geri dönüş).
pub fn legacy_path() -> PathBuf {
    appdata().join("LowDeck").join("agent.cfg")
}

/// `agent.cfg` biçimi `key=value`; bind ve token yoksa `None`.
fn parse_legacy(text: &str) -> Option<Config> {
    let mut c = Config {
        bind: String::new(),
        port: DEFAULT_PORT,
        token: String::new(),
        power: true,
    };
    for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
        let v = v.trim().to_string();
        match k.trim() {
            "bind" => c.bind = v,
            "port" => c.port = v.parse().unwrap_or(DEFAULT_PORT),
            "token" => c.token = v,
            _ => {}
        }
    }
    (!c.bind.is_empty() && !c.token.is_empty()).then_some(c)
}

/// `deck.toml`'u okur (oluşturmaz): arayüz için, ayarı tray yazar.
pub fn load(path: &std::path::Path) -> std::io::Result<Config> {
    let bad = |e: String| std::io::Error::other(format!("{}: {e}", path.display()));
    let c: Config =
        toml::from_str(&std::fs::read_to_string(path)?).map_err(|e| bad(e.to_string()))?;
    if c.bind.is_empty() || c.token.is_empty() {
        return Err(bad("bind ve token zorunlu".into()));
    }
    Ok(c)
}

/// `deck.toml` varsa okur. Yoksa `legacy`'den (agent.cfg) taşır → telefon ayarı değişmez;
/// o da yoksa LAN IP'si + rastgele token ile oluşturur.
pub fn load_or_create(path: &std::path::Path, legacy: &std::path::Path) -> std::io::Result<Config> {
    if path.exists() {
        return load(path);
    }
    let old = std::fs::read_to_string(legacy)
        .ok()
        .and_then(|t| parse_legacy(&t));
    let migrated = old.is_some();
    let c = old.unwrap_or_else(|| Config {
        bind: lan_ip(),
        port: DEFAULT_PORT,
        token: random_token(),
        power: true,
    });
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    // {:?}: tırnak/ters bölü kaçışı TOML temel dizgesiyle uyumlu (IP ve hex token için yeterli).
    std::fs::write(
        path,
        format!(
            "# bind: BU PC'nin LAN IP'si (telefonunki değil). Telefon ⚙ bu adres + port + token.\n\
             # Değişiklikten sonra tray → Telefon → Ayarı yeniden yükle.\n\
             # power: telefondan uyku / kapat / yeniden başlat (false = kapalı).\n\
             bind = {:?}\nport = {}\ntoken = {:?}\npower = {}\n",
            c.bind, c.port, c.token, c.power
        ),
    )?;
    if migrated {
        log!("ayar taşındı: {} → {}", legacy.display(), path.display());
    } else {
        log!("ayar oluşturuldu: {}", path.display());
    }
    Ok(c)
}

/// Kurulumdaki telefon yanıtı (ADR-0058): kapalı → `bind = "127.0.0.1"` (yalnız loopback, keşif yok; PC
/// arayüzü çalışır), açık → LAN IP'si. Dosya zaten o durumdaysa dokunmaz (elle yazılmış `bind` kalır).
pub fn setup_lan(
    path: &std::path::Path,
    legacy: &std::path::Path,
    on: bool,
) -> std::io::Result<()> {
    if path.exists() && lan_enabled(path) == on {
        return Ok(());
    }
    set_lan(path, legacy, on)
}

/// `deck.toml`'da `bind`'i yazar (yorumlar korunur; dosya yoksa önce oluşturulur). `on` → bu PC'nin
/// LAN IP'si, değilse loopback. Etkisi için dinleyici yeniden yüklenmeli (`Running::reload`).
pub fn set_lan(path: &std::path::Path, legacy: &std::path::Path, on: bool) -> std::io::Result<()> {
    load_or_create(path, legacy)?;
    let bind = if on { lan_ip() } else { "127.0.0.1".into() };
    let text = std::fs::read_to_string(path)?;
    let mut out: Vec<String> = text
        .lines()
        .map(|l| {
            if l.trim_start().starts_with("bind") && l.contains('=') {
                format!("bind = {bind:?}")
            } else {
                l.to_string()
            }
        })
        .collect();
    out.push(String::new());
    std::fs::write(path, out.join("\n"))
}

/// Telefon sunucusu LAN'da dinliyor mu: `bind` loopback değilse. Dosya yok / okunamaz → açık (eski varsayılan).
pub fn lan_enabled(path: &std::path::Path) -> bool {
    load(path).map_or(true, |c| !c.bind.starts_with("127."))
}

#[cfg(test)]
mod loopback_tests {
    use super::*;

    #[test]
    fn setup_lan_creates_and_keeps() {
        let d = std::env::temp_dir().join(format!("lowmon-deck-lb-{}", std::process::id()));
        let (p, legacy) = (d.join("deck.toml"), d.join("none.cfg"));
        setup_lan(&p, &legacy, false).unwrap();
        let c = load(&p).unwrap();
        assert_eq!(c.bind, "127.0.0.1");
        assert!(!lan_enabled(&p));
        setup_lan(&p, &legacy, false).unwrap(); // aynı durumdaki dosyaya dokunmaz
        assert_eq!(load(&p).unwrap().token, c.token);
        // anahtar: LAN aç → loopback dışı, kapat → loopback; token ve yorumlar korunur
        set_lan(&p, &legacy, true).unwrap();
        assert!(lan_enabled(&p));
        assert_eq!(load(&p).unwrap().token, c.token);
        assert!(std::fs::read_to_string(&p).unwrap().starts_with("# bind"));
        set_lan(&p, &legacy, false).unwrap();
        assert!(!lan_enabled(&p));
        // elle yazılmış LAN adresi "açık" yanıtında korunur, "kapalı" yanıtında loopback olur
        let t = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, t.replace("127.0.0.1", "10.1.2.3")).unwrap();
        setup_lan(&p, &legacy, true).unwrap();
        assert_eq!(load(&p).unwrap().bind, "10.1.2.3");
        setup_lan(&p, &legacy, false).unwrap();
        assert_eq!(load(&p).unwrap().bind, "127.0.0.1");
        let _ = std::fs::remove_dir_all(d);
    }
}

/// Varsayılan rotanın yerel adresi. UDP `connect` paket göndermez; 192.0.2.1 TEST-NET (RFC 5737).
fn lan_ip() -> String {
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("192.0.2.1:9").map(|_| s))
        .and_then(|s| s.local_addr())
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".into())
}

/// Adres bu PC'nin mi? Yerel olmayan adrese bind 10049 ile düşer.
fn is_local(ip: &str) -> bool {
    UdpSocket::bind((ip, 0)).is_ok()
}

/// shortcut: std RandomState (işletim sistemi rastgelesiyle tohumlanır) → 64 bit; eşleştirme gelince 256-bit CSPRNG.
fn random_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    format!("{:016x}", h.finish())
}

// ---------------- Çalışma ----------------

/// Çalışan deck: hub + arka uç + dinleyiciler. Arka uç ve LowMonitor thread'leri süreç boyunca yaşar.
pub struct Running {
    pub hub: Arc<Hub>,
    backend: Arc<dyn Backend>,
    listeners: Option<Listeners>,
}

/// Hub, Windows arka ucu (Core Audio/SMTC/kilit) ve LowMonitor köprüsünü başlatır; dinleme yok.
/// Dinleyiciler `reload(cfg)` ile açılır: başlangıç hatası (port kullanımda) arka ucu yeniden kurmaz.
#[cfg(windows)]
pub fn start() -> Running {
    log!(
        "lowmon-deck {} başladı (proto v{PROTO_VERSION})",
        env!("CARGO_PKG_VERSION")
    );
    let hub = Arc::new(Hub::default());
    let backend: Arc<dyn Backend> = Arc::new(win::start(hub.clone()));
    lowmon::start(hub.clone());
    Running {
        hub,
        backend,
        listeners: None,
    }
}

impl Running {
    /// Geçerli ayar (`bind` DHCP yüzünden `lan_ip()`'ye düşmüş olabilir); dinleme durmuşsa `None`.
    pub fn config(&self) -> Option<&Config> {
        self.listeners.as_ref().map(|l| &l.cfg)
    }

    /// IP değişimi sonrası: dinlenen adres artık istenen adres değil mi (DHCP yeni IP verdi / eski IP geri geldi)?
    /// İstenen = `deck.toml` `bind` bu PC'deyse o, değilse `lan_ip()`. Dinleme yoksa `false` (reload hatası menüde).
    pub fn bind_stale(&self) -> bool {
        self.listeners.as_ref().is_some_and(|l| {
            let want = if is_local(&l.requested) {
                l.requested.clone()
            } else {
                lan_ip()
            };
            want != l.cfg.bind
        })
    }

    /// Dinlemeyi (yeniden) aç. "Ayarı yeniden yükle": eskiyi durdur, istemcileri düşür, yeniyi aç; olmazsa eskiye dön.
    pub fn reload(&mut self, new: Config) -> Result<(), String> {
        let old = self.listeners.take().map(|r| {
            let cfg = r.cfg.clone();
            r.stop();
            cfg
        });
        self.hub.kick(); // telefon yeni adres/token ile yeniden bağlansın
        match listen(new.clone(), &self.hub, &self.backend) {
            Ok(r) => {
                self.listeners = Some(r);
                Ok(())
            }
            Err(e) => {
                self.listeners = old.and_then(|c| listen(c, &self.hub, &self.backend).ok());
                let state = if self.listeners.is_some() {
                    "Eski ayarla devam ediliyor."
                } else {
                    "Dinleme durdu."
                };
                Err(format!(
                    "{}

{state}",
                    bind_error(&new, &e)
                ))
            }
        }
    }

    /// Dinleyicileri kapatır (portlar hemen boşalır).
    pub fn stop(mut self) {
        if let Some(l) = self.listeners.take() {
            l.stop();
        }
    }
}

/// Çalışan dinleyiciler (LAN + loopback). `stop` ile kapatılır (yeniden yükleme).
struct Listeners {
    cfg: Config,
    /// `deck.toml` `bind`'i (düşmeden önce); `cfg.bind` dinlenen adres.
    requested: String,
    /// İlki `bind` (LAN), varsa ikincisi loopback.
    addrs: Vec<std::net::SocketAddr>,
    /// Keşif soketi açıksa: `stop`'ta uyandırmak için kendine datagram.
    udp_wake: Option<SocketAddr>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Listeners {
    fn stop(self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        // accept() bloklu: kendine bağlanarak uyandır, sonra thread (ve dinleyici) bitsin.
        for a in &self.addrs {
            let _ = TcpStream::connect_timeout(a, Duration::from_secs(1));
        }
        if let Some(a) = self.udp_wake {
            let _ = UdpSocket::bind(("127.0.0.1", 0)).and_then(|u| u.send_to(&[0], a));
        }
        for t in self.threads {
            let _ = t.join();
        }
    }
}

/// 0.0.0.0 değil: seçilen arayüz (ADR-0002) + PC arayüzü için 127.0.0.1 (ADR-0003, firewall gerekmez).
/// Loopback açılamazsa telefon tarafı yine çalışır.
fn listen(
    mut cfg: Config,
    hub: &Arc<Hub>,
    backend: &Arc<dyn Backend>,
) -> std::io::Result<Listeners> {
    let requested = cfg.bind.clone();
    let lan = match TcpListener::bind((cfg.bind.as_str(), cfg.port)) {
        // DHCP adresi değiştirdi (10049): şu anki LAN IP'sine düş; keşif telefona yeni adresi bildirir. cfg dosyası değişmez.
        Err(e) if e.kind() == std::io::ErrorKind::AddrNotAvailable => {
            let ip = lan_ip();
            log!("{} bu PC'de yok, {ip} kullanılıyor", cfg.bind);
            cfg.bind = ip;
            TcpListener::bind((cfg.bind.as_str(), cfg.port))?
        }
        r => r?,
    };
    let lan_addr = lan.local_addr()?;
    let mut listeners = vec![lan];
    if !lan_addr.ip().is_loopback() {
        match TcpListener::bind(("127.0.0.1", lan_addr.port())) {
            Ok(l) => listeners.push(l),
            Err(e) => log!("loopback dinlenemedi: {e}"),
        }
    }
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let token = Arc::<str>::from(cfg.token.as_str());
    hub.power_off
        .store(!cfg.power, std::sync::atomic::Ordering::Relaxed);
    let (mut addrs, mut threads) = (Vec::new(), Vec::new());
    for listener in listeners {
        addrs.push(listener.local_addr()?);
        let (token, hub, backend, s) = (token.clone(), hub.clone(), backend.clone(), stop.clone());
        threads.push(
            std::thread::Builder::new()
                .name("lowdeck-accept".into())
                .spawn(move || accept_loop(listener, token, hub, backend, s))?,
        );
    }
    // Keşif (ADR-0007): yalnız LAN bind'inde (loopback'te telefon yok). Sorgu gelmezse uyanma yok.
    let mut udp_wake = None;
    if !lan_addr.ip().is_loopback() {
        match UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) {
            Ok(u) => {
                let beacon = Beacon {
                    proto: PROTO_VERSION,
                    host: cfg.bind.clone(),
                    port: lan_addr.port(),
                    name: server_name(),
                };
                let s = stop.clone();
                threads.push(
                    std::thread::Builder::new()
                        .name("lowdeck-discovery".into())
                        .stack_size(64 * 1024)
                        .spawn(move || discovery_loop(&u, &beacon, &s))?,
                );
                udp_wake = Some(SocketAddr::from(([127, 0, 0, 1], DISCOVERY_PORT)));
            }
            Err(e) => log!("keşif dinlenemedi (UDP {DISCOVERY_PORT}): {e}"),
        }
    }
    log!(
        "dinleniyor: {addrs:?}, keşif: {}",
        if udp_wake.is_some() {
            "açık"
        } else {
            "kapalı"
        }
    );
    Ok(Listeners {
        cfg,
        requested,
        addrs,
        udp_wake,
        stop,
        threads,
    })
}

/// Keşif yanıtlayıcı: yalnız `DISCOVER_REQ`'e, kaynağa tek datagram. Yanıt arası ≥ 100 ms (yansıtma sınırı).
fn discovery_loop(sock: &UdpSocket, beacon: &Beacon, stop: &std::sync::atomic::AtomicBool) {
    let reply = encode_beacon(beacon);
    let mut buf = [0u8; 16];
    let mut last: Option<std::time::Instant> = None;
    loop {
        // Windows'ta önceki yanıtın ICMP "port ulaşılamaz"ı recv_from hatası olarak dönebilir: yok sayılır.
        let r = sock.recv_from(&mut buf);
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        let Ok((n, src)) = r else { continue };
        if buf[..n] != DISCOVER_REQ
            || last.is_some_and(|t| t.elapsed() < Duration::from_millis(100))
        {
            continue;
        }
        last = Some(std::time::Instant::now());
        if sock.send_to(&reply, src).is_ok() {
            log!("keşif: {src} sordu");
        }
    }
}

/// Gelen bağlantı kuralı (Faz 4): yalnız Private profil + yerel alt ağ, bu exe ve port.
/// `cmd.exe /c` parametresi; önce aynı adlı kural silinir → tekrar çalıştırmak güvenli (port değişince de).
pub fn firewall_args(port: u16, exe: &str) -> String {
    const RULE: &str = "netsh advfirewall firewall";
    // Ayrı ad: kurulu lowdeck-agent kuralını silmesin; eskisi Faz 4 kurulumunda temizlenir.
    const NAME: &str = "name=\"LowMonitor deck\"";
    let add = |proto: &str, port: u16| {
        format!(
            "{RULE} add rule {NAME} dir=in action=allow protocol={proto} localport={port} profile=private \
             remoteip=localsubnet program=\"{exe}\""
        )
    };
    // TCP: bağlantı; UDP: keşif (ADR-0007). Aynı ad → tek `delete` ikisini de siler.
    format!(
        "/c {RULE} delete rule {NAME} >nul 2>&1 & {} & {}",
        add("TCP", port),
        add("UDP", DISCOVERY_PORT)
    )
}

/// Kullanıcıya gösterilecek bind hatası; en sık hata: bind'a telefonun IP'sini yazmak.
pub fn bind_error(cfg: &Config, e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(10049) => format!(
            "{} bu PC'nin adresi değil (bu PC: {}).\nbind = PC'nin LAN IP'si, telefonunki değil.",
            cfg.bind,
            lan_ip()
        ),
        Some(10048) => format!(
            "Port {} kullanımda (başka bir program ya da ikinci agent).",
            cfg.port
        ),
        _ => format!("{}:{} dinlenemedi: {e}", cfg.bind, cfg.port),
    }
}

fn accept_loop(
    listener: TcpListener,
    token: Arc<str>,
    hub: Arc<Hub>,
    backend: Arc<dyn Backend>,
    stop: Arc<std::sync::atomic::AtomicBool>,
) {
    for conn in listener.incoming() {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        let Ok(s) = conn else { continue };
        let (hub, backend, token) = (hub.clone(), backend.clone(), token.clone());
        let _ = std::thread::Builder::new()
            .name("lowdeck-client".into())
            .stack_size(64 * 1024)
            .spawn(move || {
                if let Err(e) = handle(s, &token, &hub, &*backend) {
                    log!("- koptu ({e})");
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn is_local_detects_foreign_ip() {
        assert!(is_local("127.0.0.1"));
        assert!(is_local(&lan_ip()));
        assert!(!is_local("192.0.2.55")); // TEST-NET, hiçbir PC'de yok
    }

    struct Null;
    impl Backend for Null {
        fn audio(&self, _: AudioCmd) {}
        fn media(&self, _: MediaCmd) {}
    }

    /// Hello → tam durum; değişmeyen durum push edilmez; yeni bağlantı eskisini kapatır.
    #[test]
    fn hub_flow() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let hub = Arc::new(Hub::default());
        hub.set_audio(AudioState {
            volume: 40,
            muted: false,
            device: "H".into(),
        });
        {
            let hub = hub.clone();
            std::thread::spawn(move || {
                for s in l.incoming() {
                    let hub = hub.clone();
                    std::thread::spawn(move || handle(s.unwrap(), "t", &hub, &Null));
                }
            });
        }
        let connect = || {
            let s = TcpStream::connect(addr).unwrap();
            let mut w = BufWriter::new(s.try_clone().unwrap());
            write_frame(
                &mut w,
                &C2S::Hello {
                    proto: PROTO_VERSION,
                    token: "t".into(),
                    name: "x".into(),
                },
            )
            .unwrap();
            BufReader::new(s)
        };
        let mut buf = [0u8; MAX_FRAME];
        let mut a = connect();
        assert!(matches!(
            read_frame(&mut a, &mut buf).unwrap(),
            S2C::Welcome { .. }
        ));
        assert_eq!(
            read_frame::<_, S2C>(&mut a, &mut buf).unwrap(),
            S2C::Audio(hub.lock().audio.clone())
        );
        assert!(matches!(
            read_frame(&mut a, &mut buf).unwrap(),
            S2C::Media(_)
        ));

        hub.set_audio_level(40, false); // değişmedi → push yok
        hub.set_audio_level(55, true);
        let got: S2C = read_frame(&mut a, &mut buf).unwrap();
        assert_eq!(
            got,
            S2C::Audio(AudioState {
                volume: 55,
                muted: true,
                device: "H".into()
            })
        );

        let mut b = connect();
        assert!(matches!(
            read_frame(&mut b, &mut buf).unwrap(),
            S2C::Welcome { .. }
        ));
        assert!(matches!(
            read_frame::<_, S2C>(&mut a, &mut buf),
            Err(FrameError::Closed | FrameError::Io(_))
        ));
    }

    /// Metrik yalnız abone istemciye gider; `want` abonelik ve bağlantıyı izler.
    #[test]
    fn metrics_subscription() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let hub = Arc::new(Hub::default());
        {
            let hub = hub.clone();
            std::thread::spawn(move || handle(l.accept().unwrap().0, "t", &hub, &Null));
        }
        let s = TcpStream::connect(addr).unwrap();
        let mut w = BufWriter::new(s.try_clone().unwrap());
        write_frame(
            &mut w,
            &C2S::Hello {
                proto: PROTO_VERSION,
                token: "t".into(),
                name: "x".into(),
            },
        )
        .unwrap();
        let mut rd = BufReader::new(s.try_clone().unwrap());
        let mut buf = [0u8; MAX_FRAME];
        for _ in 0..3 {
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap();
        }
        hub.push_metrics(S2C::Metrics(None)); // abone değil → gitmez
        let wait = |want: bool| {
            for _ in 0..100 {
                if hub.want.get() == want {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("want != {want}");
        };
        write_frame(&mut w, &C2S::Subscribe(TOPIC_METRICS)).unwrap();
        wait(true);
        hub.push_metrics(S2C::Top(vec![]));
        assert_eq!(
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap(),
            S2C::Top(vec![])
        );
        write_frame(&mut w, &C2S::Subscribe(0)).unwrap();
        wait(false);
        write_frame(&mut w, &C2S::Subscribe(TOPIC_METRICS)).unwrap();
        wait(true);
        s.shutdown(Shutdown::Both).unwrap();
        wait(false);
    }

    /// Test sunucusu: her bağlantı verilen yuvaya, verilen arka uçla.
    fn serve(hub: &Arc<Hub>, slot: usize, backend: Arc<dyn Backend>) -> std::net::SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let hub = hub.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let (hub, backend) = (hub.clone(), backend.clone());
                std::thread::spawn(move || handle_in(s.unwrap(), slot, "t", &hub, &*backend));
            }
        });
        addr
    }

    /// Hello + Welcome/Audio/Media okunmuş istemci.
    fn client(addr: std::net::SocketAddr) -> (BufWriter<TcpStream>, BufReader<TcpStream>) {
        let s = TcpStream::connect(addr).unwrap();
        let mut w = BufWriter::new(s.try_clone().unwrap());
        write_frame(
            &mut w,
            &C2S::Hello {
                proto: PROTO_VERSION,
                token: "t".into(),
                name: "x".into(),
            },
        )
        .unwrap();
        let mut rd = BufReader::new(s);
        let mut buf = [0u8; MAX_FRAME];
        for _ in 0..3 {
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap();
        }
        (w, rd)
    }

    /// ADR-0003: telefon (LAN) ve PC arayüzü (loopback) birbirini düşürmez; yuva içinde yeni eskiyi kapatır.
    #[test]
    fn slots_are_independent() {
        let hub = Arc::new(Hub::default());
        let (lan, local) = (
            serve(&hub, SLOT_LAN, Arc::new(Null)),
            serve(&hub, SLOT_LOCAL, Arc::new(Null)),
        );
        let (_wa, mut a) = client(lan);
        let (_wb, mut b) = client(local);
        hub.set_audio_level(10, false);
        let mut buf = [0u8; MAX_FRAME];
        for rd in [&mut a, &mut b] {
            assert!(matches!(
                read_frame::<_, S2C>(rd, &mut buf).unwrap(),
                S2C::Audio(_)
            ));
        }
        let (_wc, _c) = client(local); // loopback yuvasında yeni istemci
        assert!(matches!(
            read_frame::<_, S2C>(&mut b, &mut buf),
            Err(FrameError::Closed | FrameError::Io(_))
        ));
        hub.set_audio_level(20, false);
        assert!(
            matches!(
                read_frame::<_, S2C>(&mut a, &mut buf).unwrap(),
                S2C::Audio(_)
            ),
            "LAN istemcisi düşmemeli"
        );
    }

    /// ADR-0036: farklı IP'li telefonlar birlikte bağlı kalır, aynı IP eskisini düşürür, `MAX_PHONES` üstü ret.
    #[test]
    fn multiple_phones() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        // (hub tarafı yazıcı, telefon tarafı okuyucu)
        let pair = || {
            let c = TcpStream::connect(addr).unwrap();
            let (s, _) = l.accept().unwrap();
            (BufWriter::new(s), BufReader::new(c))
        };
        let ip = |n: u8| Some(IpAddr::from([10, 0, 0, n]));
        let hub = Hub::default();
        let mut rds = Vec::new();
        for n in 1..=MAX_PHONES as u8 {
            let (w, rd) = pair();
            assert!(hub.attach(SLOT_LAN, ip(n), "toco".into(), w).is_some());
            rds.push(rd);
        }
        let (w, _) = pair();
        assert!(
            hub.attach(SLOT_LAN, ip(9), "toco".into(), w).is_none(),
            "dolu"
        );
        assert_eq!(hub.phone_name().unwrap(), ["toco"; MAX_PHONES].join(", "));
        let (w, again) = pair();
        assert!(
            hub.attach(SLOT_LAN, ip(1), "toco".into(), w).is_some(),
            "aynı IP yer açar"
        );
        hub.set_audio_level(10, false);
        let mut buf = [0u8; MAX_FRAME];
        rds.push(again);
        for (i, rd) in rds.iter_mut().enumerate() {
            for _ in 0..3 {
                read_frame::<_, S2C>(rd, &mut buf).unwrap(); // Welcome/Audio/Media
            }
            let next = read_frame::<_, S2C>(rd, &mut buf);
            if i == 0 {
                assert!(matches!(next, Err(FrameError::Closed | FrameError::Io(_))));
            } else {
                assert!(matches!(next, Ok(S2C::Audio(a)) if a.volume == 10), "{i}");
            }
        }
    }

    /// Olay aboneliği: önce önbellekteki aktif liste, sonra olaylar; liste olaylarla güncellenir.
    #[test]
    fn events_subscription() {
        let hub = Arc::new(Hub::default());
        hub.set_alarms(vec!["cpu_high".into()]);
        let (mut w, mut rd) = client(serve(&hub, SLOT_LOCAL, Arc::new(Null)));
        let mut buf = [0u8; MAX_FRAME];
        write_frame(&mut w, &C2S::Subscribe(TOPIC_EVENTS)).unwrap();
        assert_eq!(
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap(),
            S2C::Alarms(vec!["cpu_high".into()])
        );
        // Alarms çerçevesi kilit altında, want ondan hemen sonra → kısa bekle
        assert!(
            (0..100).any(|_| hub.want.get() || {
                std::thread::sleep(Duration::from_millis(10));
                false
            }),
            "olay aboneliği pipe'ı açtırmalı"
        );
        hub.push_metrics(S2C::Metrics(None)); // metrik abonesi değil → gitmez
        let e = EventItem {
            ts_ms: 5,
            kind: 0,
            name: "ram".into(),
            value: 9_000,
        };
        hub.push_event(e.clone());
        assert_eq!(
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap(),
            S2C::Event(e)
        );
        hub.push_event(EventItem {
            kind: 1,
            name: "cpu_high".into(),
            ..Default::default()
        });
        assert_eq!(hub.lock().alarms, ["ram"]);
        // Kapat: servis görüntüsü geri getirmez; kapanıp yeniden açılınca görünür
        hub.dismiss_alarms();
        hub.set_alarms(vec!["ram".into(), "disk".into()]);
        assert_eq!(hub.lock().alarms, ["disk"]);
        hub.push_event(EventItem {
            name: "ram".into(),
            ..Default::default()
        });
        assert_eq!(hub.lock().alarms, ["disk", "ram"]);
    }

    /// Süreçler (ADR-0009): abonelik tarayıcıyı açar, görünüm sunucuda süzülür/sıralanır, Kill yanıtlanır.
    #[test]
    fn procs_flow() {
        struct K;
        impl Backend for K {
            fn audio(&self, _: AudioCmd) {}
            fn media(&self, _: MediaCmd) {}
            fn kill(&self, pid: u32, _: i64) -> i32 {
                pid as i32
            }
        }
        let hub = Arc::new(Hub::default());
        let (mut w, mut rd) = client(serve(&hub, SLOT_LOCAL, Arc::new(K)));
        let mut buf = [0u8; MAX_FRAME];
        write_frame(&mut w, &C2S::Subscribe(TOPIC_PROCS)).unwrap();
        assert!(
            (0..100).any(|_| hub.want_procs.get() || {
                std::thread::sleep(Duration::from_millis(10));
                false
            }),
            "süreç aboneliği taramayı açtırmalı"
        );
        let row = |pid, name: &str, cpu, ws_mb| procs::Row {
            pid,
            ctime: 7,
            name: name.into(),
            cpu,
            ws_mb,
        };
        let long = "x".repeat(100);
        let mut rows = vec![row(4, "System", 0, 1), row(10, "Chrome.exe", 50, 900)];
        rows.extend((100..200).map(|p| row(p, &long, 100, 1)));
        hub.push_procs(rows);
        let S2C::Procs { total, items } = read_frame::<_, S2C>(&mut rd, &mut buf).unwrap() else {
            panic!("Procs bekleniyordu")
        };
        assert_eq!((total, items.len()), (102, PROCS_MAX));
        assert_eq!(items[0].name.len(), PROC_NAME_MAX);
        // RAM'e göre + süzgeç: önbellekten hemen
        write_frame(
            &mut w,
            &C2S::ProcView {
                sort: 1,
                filter: "CHROME".into(),
            },
        )
        .unwrap();
        let S2C::Procs { total, items } = read_frame::<_, S2C>(&mut rd, &mut buf).unwrap() else {
            panic!("Procs bekleniyordu")
        };
        assert_eq!((total, items[0].pid, items[0].protected), (1, 10, false));
        write_frame(
            &mut w,
            &C2S::ProcView {
                sort: 1,
                filter: "sys".into(),
            },
        )
        .unwrap();
        let S2C::Procs { items, .. } = read_frame::<_, S2C>(&mut rd, &mut buf).unwrap() else {
            panic!("Procs bekleniyordu")
        };
        assert!(items[0].protected);
        write_frame(&mut w, &C2S::Kill { pid: 10, ctime: 7 }).unwrap();
        assert_eq!(
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap(),
            S2C::KillResult { pid: 10, code: 10 }
        );
        write_frame(&mut w, &C2S::Subscribe(0)).unwrap();
        assert!(
            (0..100).any(|_| !hub.want_procs.get() || {
                std::thread::sleep(Duration::from_millis(10));
                false
            }),
            "abonelik bitince tarama durmalı"
        );
    }

    /// AI aboneliği: önce önbellekteki son durum, sonra yalnız değişiklikler.
    #[test]
    fn ai_subscription() {
        let hub = Arc::new(Hub::default());
        let (mut w, mut rd) = client(serve(&hub, SLOT_LOCAL, Arc::new(Null)));
        let mut buf = [0u8; MAX_FRAME];
        write_frame(&mut w, &C2S::Subscribe(TOPIC_AI)).unwrap();
        assert_eq!(
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap(),
            S2C::Ai(None)
        );
        let a = AiUsage {
            source: "OAuth".into(),
            ..Default::default()
        };
        hub.set_ai(Some(a.clone()));
        hub.set_ai(Some(a.clone())); // aynı → gitmez
        hub.push_metrics(S2C::Metrics(None)); // metrik abonesi değil → gitmez
        hub.set_ai(None);
        assert_eq!(
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap(),
            S2C::Ai(Some(a))
        );
        assert_eq!(
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap(),
            S2C::Ai(None)
        );
        assert!(!hub.want.get(), "AI aboneliği pipe'ı açtırmaz");
    }

    #[test]
    fn sensors_subscription() {
        let hub = Arc::new(Hub::default());
        let v = Sensors {
            gpu_pct: Some(12),
            cpu_c: Some(61),
            ..Default::default()
        };
        hub.set_sensors(v); // abone yok → yalnız önbellek
        assert!(!hub.wants_sensors());
        let (mut w, mut rd) = client(serve(&hub, SLOT_LOCAL, Arc::new(Null)));
        let mut buf = [0u8; MAX_FRAME];
        write_frame(&mut w, &C2S::Subscribe(TOPIC_SENSORS)).unwrap();
        // İlk çerçeve önbellekteki son okuma
        assert_eq!(
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap(),
            S2C::Sensors(v)
        );
        assert!(hub.wants_sensors());
        hub.push_metrics(S2C::Metrics(None)); // metrik abonesi değil → gitmez
        let v2 = Sensors {
            gpu_c: Some(50),
            ..v
        };
        hub.set_sensors(v2);
        assert_eq!(
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap(),
            S2C::Sensors(v2)
        );
        assert!(!hub.want.get(), "sensör aboneliği pipe'ı açtırmaz");
    }

    #[test]
    fn discovery_replies_only_to_query() {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = sock.local_addr().unwrap();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let b = Beacon {
            proto: PROTO_VERSION,
            host: "192.168.1.20".into(),
            port: 47810,
            name: "pc".into(),
        };
        let t = {
            let (stop, b) = (stop.clone(), b.clone());
            std::thread::spawn(move || discovery_loop(&sock, &b, &stop))
        };
        let c = UdpSocket::bind("127.0.0.1:0").unwrap();
        c.set_read_timeout(Some(Duration::from_millis(500)))
            .unwrap();
        let mut buf = [0u8; 256];
        c.send_to(b"nope", addr).unwrap(); // yanıtlanmaz
        c.send_to(&DISCOVER_REQ, addr).unwrap();
        let (n, _) = c.recv_from(&mut buf).unwrap();
        assert_eq!(decode_beacon(&buf[..n]), Some(b));
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        c.send_to(&[0], addr).unwrap();
        t.join().unwrap();
    }

    #[test]
    fn firewall_rule() {
        let a = firewall_args(
            47810,
            r"C:\Users\a b\AppData\Local\LowDeck\lowdeck-agent.exe",
        );
        assert!(
            a.starts_with("/c netsh advfirewall firewall delete rule name=\"LowMonitor deck\"")
        );
        assert!(a.contains(" & netsh advfirewall firewall add rule name=\"LowMonitor deck\" dir=in action=allow protocol=TCP "));
        assert!(a.contains("localport=47810 profile=private remoteip=localsubnet"));
        assert!(a.contains(" & netsh advfirewall firewall add rule name=\"LowMonitor deck\" dir=in action=allow protocol=UDP localport=47811 "));
        assert_eq!(a.matches("program=").count(), 2);
        assert!(a.ends_with(r#"program="C:\Users\a b\AppData\Local\LowDeck\lowdeck-agent.exe""#));
    }

    struct History(usize);
    impl Backend for History {
        fn audio(&self, _: AudioCmd) {}
        fn media(&self, _: MediaCmd) {}
        fn events(&self, from_ms: u64, _: u64) -> Vec<EventItem> {
            (0..self.0)
                .map(|i| EventItem {
                    ts_ms: from_ms + i as u64,
                    ..Default::default()
                })
                .collect()
        }
        fn history(&self, _: u64, _: u64, n: u16) -> (u64, Vec<Option<HistPoint>>) {
            (1000, vec![Some(HistPoint::default()); usize::from(n)])
        }
    }

    /// QueryHistory: istek kırpılır (HIST_POINTS_MAX), HIST_PER_FRAME'lik parçalar + boş bitiş.
    #[test]
    fn query_history_chunks_and_clamps() {
        let hub = Arc::new(Hub::default());
        let (mut w, mut rd) = client(serve(&hub, SLOT_LOCAL, Arc::new(History(0))));
        let mut buf = [0u8; MAX_FRAME];
        write_frame(
            &mut w,
            &C2S::QueryHistory {
                from_ms: 7,
                to_ms: 9,
                points: u16::MAX,
            },
        )
        .unwrap();
        let mut n = 0;
        loop {
            match read_frame::<_, S2C>(&mut rd, &mut buf).unwrap() {
                S2C::History { points, .. } if points.is_empty() => break,
                S2C::History {
                    from_ms,
                    step_ms,
                    points,
                } => {
                    assert_eq!((from_ms, step_ms), (7, 1000));
                    assert!(points.len() <= HIST_PER_FRAME);
                    n += points.len();
                }
                m => panic!("beklenmeyen {m:?}"),
            }
        }
        assert_eq!(n, usize::from(HIST_POINTS_MAX));
    }

    struct Locks(std::sync::atomic::AtomicU32);
    impl Backend for Locks {
        fn audio(&self, _: AudioCmd) {}
        fn media(&self, _: MediaCmd) {}
        fn lock(&self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// C2S::Lock (ADR-0008) backend'e iner; yanıt yok, bağlantı açık kalır.
    #[test]
    fn lock_reaches_backend() {
        let hub = Arc::new(Hub::default());
        let b = Arc::new(Locks(Default::default()));
        let (mut w, mut rd) = client(serve(&hub, SLOT_LOCAL, b.clone()));
        let mut buf = [0u8; MAX_FRAME];
        write_frame(&mut w, &C2S::Lock).unwrap();
        write_frame(&mut w, &C2S::Ping(9)).unwrap();
        loop {
            if let S2C::Pong(9) = read_frame::<_, S2C>(&mut rd, &mut buf).unwrap() {
                break;
            }
        }
        assert_eq!(b.0.load(std::sync::atomic::Ordering::Relaxed), 1);
    }

    struct Power;
    impl Backend for Power {
        fn audio(&self, _: AudioCmd) {}
        fn media(&self, _: MediaCmd) {}
        fn power(&self, cmd: PowerCmd) -> (i32, u16) {
            (POWER_OK, if cmd == PowerCmd::Shutdown { 10 } else { 0 })
        }
    }

    /// C2S::Power (ADR-0044): backend sonucu `PowerResult` ile döner; `power = false` → `POWER_DISABLED`.
    #[test]
    fn power_result_and_disabled() {
        let hub = Arc::new(Hub::default());
        let (mut w, mut rd) = client(serve(&hub, SLOT_LOCAL, Arc::new(Power)));
        let mut buf = [0u8; MAX_FRAME];
        let mut next = |w: &mut _, cmd| {
            write_frame(w, &C2S::Power(cmd)).unwrap();
            loop {
                if let r @ S2C::PowerResult { .. } =
                    read_frame::<_, S2C>(&mut rd, &mut buf).unwrap()
                {
                    return r;
                }
            }
        };
        assert_eq!(
            next(&mut w, PowerCmd::Shutdown),
            S2C::PowerResult {
                cmd: PowerCmd::Shutdown,
                code: POWER_OK,
                delay_s: 10
            }
        );
        hub.power_off
            .store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(
            next(&mut w, PowerCmd::Sleep),
            S2C::PowerResult {
                cmd: PowerCmd::Sleep,
                code: POWER_DISABLED,
                delay_s: 0
            }
        );
    }

    /// `deck.toml`'da `power` yoksa açık (eski dosyalar).
    #[test]
    fn power_defaults_on() {
        let c: Config = toml::from_str("bind = \"1.2.3.4\"\ntoken = \"t\"\n").unwrap();
        assert!(c.power);
        let c: Config =
            toml::from_str("bind = \"1.2.3.4\"\ntoken = \"t\"\npower = false\n").unwrap();
        assert!(!c.power);
    }

    /// QueryEvents: EVENTS_PER_FRAME'lik parçalar + boş bitiş çerçevesi.
    #[test]
    fn query_events_chunks_and_terminates() {
        let hub = Arc::new(Hub::default());
        let (mut w, mut rd) = client(serve(
            &hub,
            SLOT_LOCAL,
            Arc::new(History(EVENTS_PER_FRAME * 2 + 3)),
        ));
        let mut buf = [0u8; MAX_FRAME];
        write_frame(
            &mut w,
            &C2S::QueryEvents {
                from_ms: 100,
                to_ms: 200,
            },
        )
        .unwrap();
        let mut sizes = Vec::new();
        loop {
            match read_frame::<_, S2C>(&mut rd, &mut buf).unwrap() {
                S2C::Events(v) if v.is_empty() => break,
                S2C::Events(v) => sizes.push(v.len()),
                m => panic!("beklenmeyen {m:?}"),
            }
        }
        assert_eq!(sizes, [EVENTS_PER_FRAME, EVENTS_PER_FRAME, 3]);
    }

    /// Hello zaman aşımı oturuma taşmamalı (Windows'ta try_clone'lu handle timeout'u paylaşmıyor).
    #[test]
    fn idle_session_survives_hello_timeout() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            let hub = Hub::default();
            let _ = handle(l.accept().unwrap().0, "t", &hub, &Null);
        });
        let s = TcpStream::connect(addr).unwrap();
        let mut w = BufWriter::new(s.try_clone().unwrap());
        write_frame(
            &mut w,
            &C2S::Hello {
                proto: PROTO_VERSION,
                token: "t".into(),
                name: "x".into(),
            },
        )
        .unwrap();
        let mut rd = BufReader::new(s);
        let mut buf = [0u8; MAX_FRAME];
        for _ in 0..3 {
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap(); // Welcome, Audio, Media
        }
        std::thread::sleep(HELLO_TIMEOUT * 2);
        write_frame(&mut w, &C2S::Ping(7)).unwrap();
        assert_eq!(
            read_frame::<_, S2C>(&mut rd, &mut buf).unwrap(),
            S2C::Pong(7)
        );
    }

    /// Yeniden yükleme: stop() dinleyiciyi gerçekten kapatır, aynı port hemen tekrar açılır.
    #[test]
    fn reload_rebinds_same_port() {
        let hub = Arc::new(Hub::default());
        let backend: Arc<dyn Backend> = Arc::new(Null);
        let cfg = Config {
            bind: "127.0.0.1".into(),
            port: 0,
            token: "t".into(),
            power: true,
        };
        let r = listen(cfg, &hub, &backend).unwrap();
        let port = r.addrs[0].port();
        r.stop();
        let again = Config {
            bind: "127.0.0.1".into(),
            port,
            token: "t".into(),
            power: true,
        };
        listen(again, &hub, &backend)
            .expect("aynı port yeniden açılmalı")
            .stop();
    }

    /// Running::reload: yeni ayar açılamazsa eski ayarla dinlemeye döner.
    #[test]
    fn reload_falls_back_to_old() {
        let busy = TcpListener::bind("127.0.0.1:0").unwrap();
        let cfg = Config {
            bind: "127.0.0.1".into(),
            port: 0,
            token: "t".into(),
            power: true,
        };
        let mut r = Running {
            hub: Arc::new(Hub::default()),
            backend: Arc::new(Null),
            listeners: None,
        };
        r.reload(cfg).unwrap();
        let old = r.config().unwrap().clone();
        let bad = Config {
            port: busy.local_addr().unwrap().port(),
            ..old.clone()
        };
        assert!(r.reload(bad).unwrap_err().contains("Eski ayarla devam"));
        assert_eq!(r.config(), Some(&old));
        r.stop();
    }

    /// deck.toml yoksa agent.cfg'den taşınır (eski dosya kalır), sonra deck.toml okunur; ikisi de yoksa yeni.
    #[test]
    fn config_migrates_from_agent_cfg() {
        let dir = std::env::temp_dir().join(format!("lowmon-deck-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (deck, legacy) = (
            dir.join("LowMonitor").join("deck.toml"),
            dir.join("agent.cfg"),
        );
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            &legacy,
            "# yorum
bind=192.168.1.20
port=47812
token=abc
",
        )
        .unwrap();
        let want = Config {
            bind: "192.168.1.20".into(),
            port: 47812,
            token: "abc".into(),
            power: true,
        };
        assert_eq!(load_or_create(&deck, &legacy).unwrap(), want);
        assert!(legacy.exists(), "eski dosya silinmez");
        std::fs::write(
            &legacy,
            "bind=x
token=y
",
        )
        .unwrap(); // artık okunmaz
        assert_eq!(load_or_create(&deck, &legacy).unwrap(), want);
        std::fs::write(
            &deck,
            "bind = \"10.0.0.2\"
token = \"t\"
",
        )
        .unwrap();
        assert_eq!(load_or_create(&deck, &legacy).unwrap().port, DEFAULT_PORT);
        std::fs::write(
            &deck,
            "bind = \"\"
token = \"t\"
",
        )
        .unwrap();
        assert!(load_or_create(&deck, &legacy).is_err());
        let (fresh, none) = (dir.join("new.toml"), dir.join("yok.cfg"));
        let c = load_or_create(&fresh, &none).unwrap();
        assert_eq!((c.port, c.token.len()), (DEFAULT_PORT, 16));
        assert_eq!(load_or_create(&fresh, &none).unwrap(), c);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn bind_error_explains_wrong_ip() {
        let cfg = Config {
            bind: "192.0.2.1".into(),
            port: 47810,
            token: "t".into(),
            power: true,
        };
        let e = std::io::Error::from_raw_os_error(10049); // WSAEADDRNOTAVAIL
        assert!(
            bind_error(&cfg, &e).contains("bu PC'nin adresi değil"),
            "{}",
            bind_error(&cfg, &e)
        );
    }

    #[test]
    fn stale_bind_falls_back_to_lan_ip() {
        let hub = Arc::new(Hub::default());
        let backend: Arc<dyn Backend> = Arc::new(Null);
        // TEST-NET adresi bu PC'de yok → AddrNotAvailable → lan_ip()
        let cfg = Config {
            bind: "192.0.2.1".into(),
            port: 0,
            token: "t".into(),
            power: true,
        };
        let r = listen(cfg, &hub, &backend).expect("lan_ip'ye düşmeli");
        assert_eq!(r.cfg.bind, lan_ip());
        r.stop();
    }

    #[test]
    fn bad_token() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            let hub = Hub::default();
            let _ = handle(l.accept().unwrap().0, "t", &hub, &Null);
        });
        let s = TcpStream::connect(addr).unwrap();
        write_frame(
            &mut BufWriter::new(s.try_clone().unwrap()),
            &C2S::Hello {
                proto: PROTO_VERSION,
                token: "x".into(),
                name: "x".into(),
            },
        )
        .unwrap();
        let mut buf = [0u8; MAX_FRAME];
        assert_eq!(
            read_frame::<_, S2C>(&mut BufReader::new(s), &mut buf).unwrap(),
            S2C::Error(ErrorCode::BadToken)
        );
    }
}
