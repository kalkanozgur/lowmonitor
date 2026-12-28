//! Hub: son durum, istemciler, abonelikler; yalnız gerçekten değişince push.
use super::*;
use std::sync::Mutex;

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
    /// LAN'dan bağlanıp henüz geçerli Hello göndermemiş adresler (`admit`).
    waiting: Mutex<Vec<IpAddr>>,
    /// LAN'dan gelen hatalı anahtarlar, son `BAD_TOKEN_WINDOW` (`admit`).
    bad_tokens: Mutex<Vec<(IpAddr, std::time::Instant)>>,
}

/// Her bekleyen bağlantı bir thread tutar; IP sınırı, tek cihazın telefonun yerini kapatmasını önler.
const MAX_WAITING: usize = 16;
const MAX_WAITING_PER_IP: usize = 4;
/// Bir IP bu sürede bu kadar hatalı anahtar gönderirse süre dolana dek bağlanamaz (ADR-0102).
const BAD_TOKEN_WINDOW: Duration = Duration::from_secs(60);
pub(super) const MAX_BAD_TOKENS: usize = 5;

/// Bekleyen bağlantının yeri; düşünce açılır.
pub(super) struct Waiting<'a>(&'a Hub, IpAddr);

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let mut g = self.0.waiting.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = g.iter().position(|ip| *ip == self.1) {
            g.swap_remove(i);
        }
    }
}

/// Koşul değişkenli bayrak: lowmon thread abonelik yokken burada uyur (sıfır uyanma).
#[derive(Default)]
pub struct Want {
    pub(super) on: Mutex<bool>,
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

pub(super) struct Client {
    pub(super) id: u64,
    pub(super) slot: usize,
    /// Uzak adres: aynı IP'den yeni LAN bağlantısı = aynı telefonun yeniden bağlanışı (ADR-0036).
    pub(super) ip: Option<IpAddr>,
    pub(super) name: String,
    pub(super) w: BufWriter<TcpStream>,
    metrics: bool,
    events: bool,
    ai: bool,
    sensors: bool,
    pub(super) procs: bool,
    /// Süreç görünümü (`C2S::ProcView`): sıralama + küçük harf süzgeç.
    pub(super) sort: procs::SortBy,
    pub(super) filter: String,
}

/// Yuva = dinleyici (ADR-0003): LAN (telefon) ve loopback (PC arayüzü) birbirini düşürmez.
pub const SLOT_LAN: usize = 0;
pub const SLOT_LOCAL: usize = 1;
/// LAN yuvasında aynı anda en çok bu kadar telefon (ADR-0036; `lowmon-net` `max_clients` ile aynı).
pub(super) const MAX_PHONES: usize = 4;
/// Loopback yuvasında aynı anda en çok bu kadar pencere (arayüz, yükseltilmiş ayar kopyası; ADR-0103).
pub(super) const MAX_LOCAL: usize = 4;

#[derive(Default)]
pub(super) struct HubInner {
    pub(super) audio: AudioState,
    media: MediaState,
    next_id: u64,
    clients: Vec<Client>,
    /// LowMonitor aktif alarm listesi (pipe `Alarms` + olaylar); yeni olay abonesine ilk çerçeve.
    pub(super) alarms: Vec<String>,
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
    pub(super) fn send_to(&mut self, msg: &S2C, pick: impl Fn(&Client) -> bool) -> bool {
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
    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, HubInner> {
        // Zehirlenmiş kilit: içerik yalnız önbellek + soket, kullanmaya devam etmek güvenli.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn bad_token(&self, ip: IpAddr) {
        let mut g = self.bad_tokens.lock().unwrap_or_else(|e| e.into_inner());
        g.push((ip, std::time::Instant::now()));
    }

    /// LAN bağlantısına Hello bekleme yeri; dolu ya da çok hatalı anahtar → `None` (bağlantı kapatılır).
    pub(super) fn admit(&self, ip: IpAddr) -> Option<Waiting<'_>> {
        {
            let mut bad = self.bad_tokens.lock().unwrap_or_else(|e| e.into_inner());
            bad.retain(|b| b.1.elapsed() < BAD_TOKEN_WINDOW);
            if bad.iter().filter(|b| b.0 == ip).count() >= MAX_BAD_TOKENS {
                return None;
            }
        }
        let mut g = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        let same = g.iter().filter(|w| **w == ip).count();
        if g.len() >= MAX_WAITING || same >= MAX_WAITING_PER_IP {
            return None;
        }
        g.push(ip);
        Some(Waiting(self, ip))
    }

    /// İstemci ya da aboneliği değişti: tray + lowmon'a bildir. Kilit dışında çağrılır.
    fn changed(&self) {
        let g = self.lock();
        let want = g.clients.iter().any(|c| c.metrics || c.events);
        let want_procs = g.clients.iter().any(|c| c.procs);
        let names: Vec<&str> = g.phones().map(|c| c.name.as_str()).collect();
        *self.phones.lock().unwrap_or_else(|e| e.into_inner()) =
            (!names.is_empty()).then(|| names.join(", "));
        self.want.set(want);
        self.want_procs.set(want_procs);
        drop(g); // hepsi kilit altında yazılır: eşzamanlı iki `changed` eskisini bırakmasın
        if let Some(f) = self.on_client.get() {
            f();
        }
    }

    pub(super) fn subscribe(&self, id: u64, t: Topics) {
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
    pub(super) fn set_view(&self, id: u64, sort: u8, filter: &str) {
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

    /// Pipe `Alarms`: önbellek + olay abonelerine. Tray'in kendi alarmları servis listesinde olmaz, korunur.
    pub fn set_alarms(&self, mut alarms: Vec<String>) {
        // `lowmon-tray` `sys.rs` `TEMP_NAMES`, `ai/bubble.rs` `input_alarm`
        let local = |a: &String| a.starts_with("Temp.") || a == "Claude.Input";
        let mut g = self.lock();
        alarms.retain(|a| !local(a));
        alarms.extend(g.alarms.iter().filter(|a| local(a)).cloned());
        g.dismissed.retain(|d| alarms.contains(d));
        alarms.retain(|a| !g.dismissed.contains(a));
        // Servis yokken 2 s'de bir boş liste gelir: değişmediyse gönderilmez
        if g.alarms == alarms {
            return;
        }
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

    pub(super) fn push(&self, msg: S2C) {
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
    /// LAN'da aynı IP'li önceki istemci kapatılır (ADR-0036); loopback'te pencereler yan yana durur (ADR-0103).
    /// Yuva dolu → `None`, yeni bağlantı kapanır. Dönen id ile `reply`/`detach` yapılır.
    pub(super) fn attach(
        &self,
        slot: usize,
        ip: Option<IpAddr>,
        name: String,
        mut w: BufWriter<TcpStream>,
    ) -> Option<u64> {
        let mut g = self.lock();
        let same = |c: &Client| slot == SLOT_LAN && c.slot == SLOT_LAN && c.ip == ip;
        let max = if slot == SLOT_LAN {
            MAX_PHONES
        } else {
            MAX_LOCAL
        };
        let others = g.clients.iter().filter(|c| c.slot == slot && !same(c));
        if others.count() >= max {
            log!("- yuva {slot} dolu ({max}): {ip:?} reddedildi");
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

    pub(super) fn reply(&self, id: u64, msg: &S2C) {
        if !self.lock().send_to(msg, |c| c.id == id) {
            self.changed();
        }
    }

    /// Telefonları düşürür (ayar yeniden yüklendi). `local`: PC arayüzü de; ağ adresi değişince gerekmez,
    /// yalnız anahtar değişince (ADR-0103).
    pub(super) fn kick(&self, local: bool) {
        // Anahtar değişmiş olabilir: telefon beklemeden yeniden denesin
        let mut bad = self.bad_tokens.lock().unwrap_or_else(|e| e.into_inner());
        bad.clear();
        drop(bad);
        let mut g = self.lock();
        let n = g.clients.len();
        g.clients.retain(|c| {
            let keep = c.slot == SLOT_LOCAL && !local;
            if !keep {
                let _ = c.w.get_ref().shutdown(Shutdown::Both);
            }
            keep
        });
        let dropped = g.clients.len() != n;
        drop(g);
        if dropped {
            self.changed();
        }
    }

    pub(super) fn detach(&self, id: u64) {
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
