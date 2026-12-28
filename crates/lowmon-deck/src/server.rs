//! Dinleyiciler, keşif ve istemci oturumu.
use super::*;

pub(super) fn server_name() -> String {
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

/// Hello için toplam süre: soket zaman aşımı okuma başınadır, bayt damlatan bağlantı onu hiç doldurmaz.
struct Until<'a>(&'a mut BufReader<TcpStream>, std::time::Instant);

impl std::io::Read for Until<'_> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        let left = self.1.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.0.get_ref().set_read_timeout(Some(left))?;
        self.0.read(b)
    }
}

/// Yuva yerel adresten: loopback dinleyici → PC arayüzü, diğeri → telefon (ADR-0003).
pub(super) fn handle(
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

pub(super) fn handle_in(
    stream: TcpStream,
    slot: usize,
    token: &str,
    hub: &Hub,
    backend: &dyn Backend,
) -> Result<(), FrameError> {
    let peer = stream.peer_addr().ok();
    let waiting = match peer.filter(|_| slot == SLOT_LAN) {
        Some(p) => match hub.admit(p.ip()) {
            Some(w) => Some(w),
            None => return Ok(()),
        },
        None => None,
    };
    stream.set_nodelay(true).ok();
    stream.set_write_timeout(Some(WRITE_TIMEOUT)).ok();
    // Timeout'lar okuyan handle'a: Windows'ta try_clone'lu handle SO_RCVTIMEO'yu paylaşmıyor.
    let mut rd = BufReader::new(stream.try_clone()?);
    let mut buf = [0u8; MAX_FRAME];

    let until = std::time::Instant::now() + HELLO_TIMEOUT;
    match read_frame::<_, C2S>(&mut Until(&mut rd, until), &mut buf)? {
        C2S::Hello {
            proto,
            token: t,
            name,
        } => {
            let err = if proto != PROTO_VERSION {
                Some(ErrorCode::BadVersion)
            } else if t != token {
                // shortcut: sabit zamanlı karşılaştırma yok; LAN + eşleştirme gelince (PROTOCOL §5).
                if let Some(p) = peer.filter(|_| slot == SLOT_LAN) {
                    hub.bad_token(p.ip());
                }
                Some(ErrorCode::BadToken)
            } else {
                None
            };
            if let Some(e) = err {
                log!("- reddedildi: {peer:?} ({e:?})");
                write_frame(&mut BufWriter::new(stream), &S2C::Error(e))?;
                return Ok(());
            }
            drop(waiting);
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

pub(super) fn session(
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

/// Varsayılan rotanın yerel adresi. UDP `connect` paket göndermez; 192.0.2.1 TEST-NET (RFC 5737).
pub(super) fn lan_ip() -> String {
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("192.0.2.1:9").map(|_| s))
        .and_then(|s| s.local_addr())
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".into())
}

/// Dinlenecek adres: `deck.toml` `bind`; o adres artık bu PC'de yoksa (10049, DHCP değiştirdi) şu anki LAN IP'si.
/// Başka hata (yanlış yazılmış adres) LAN'a düşürmez, dinlerken kullanıcıya görünür.
pub(super) fn bind_ip(requested: &str) -> String {
    match UdpSocket::bind((requested, 0)) {
        Err(e) if e.kind() == std::io::ErrorKind::AddrNotAvailable => lan_ip(),
        _ => requested.into(),
    }
}

/// Çalışan deck: hub + arka uç + dinleyiciler. Arka uç ve LowMonitor thread'leri süreç boyunca yaşar.
pub struct Running {
    pub hub: Arc<Hub>,
    pub(super) backend: Arc<dyn Backend>,
    pub(super) listeners: Option<Listeners>,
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
    /// Dinleme yoksa `false` (reload hatası menüde).
    pub fn bind_stale(&self) -> bool {
        self.listeners
            .as_ref()
            .is_some_and(|l| bind_ip(&l.requested) != l.cfg.bind)
    }

    /// Dinlemeyi (yeniden) aç. "Ayarı yeniden yükle": eskiyi durdur, telefonları düşür, yeniyi aç; olmazsa eskiye dön.
    pub fn reload(&mut self, new: Config) -> Result<(), String> {
        let old = self.listeners.take().map(|r| {
            let cfg = r.cfg.clone();
            r.stop();
            cfg
        });
        // Telefon yeni adres/token ile yeniden bağlansın; arayüzün bağlantısı yalnız anahtar değiştiyse kopar
        self.hub
            .kick(old.as_ref().is_none_or(|o| o.token != new.token));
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
pub(super) struct Listeners {
    pub(super) cfg: Config,
    /// `deck.toml` `bind`'i (düşmeden önce); `cfg.bind` dinlenen adres.
    requested: String,
    /// İlki `bind` (LAN), varsa ikincisi loopback.
    #[cfg(test)]
    pub(super) addrs: Vec<std::net::SocketAddr>,
    /// Dinleyicilerin soketleri (`stop` bekleyen çağrıyı iptal eder). Paylaşımlı: thread biterken tutamaç
    /// kapanıp numarası başka nesneye geçmesin.
    socks: Vec<Arc<dyn Sock>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

/// Bekleyen `accept` / `recv_from`'u iptal edilebilen soket.
pub(super) trait Sock: Send + Sync {
    fn cancel(&self);
}

#[cfg(windows)]
impl<T: std::os::windows::io::AsRawSocket + Send + Sync> Sock for T {
    fn cancel(&self) {
        use windows::Win32::{Foundation::HANDLE, System::IO::CancelIoEx};
        // SAFETY: soket `self` yaşadıkça açık; bekleyen çağrı yoksa yalnız hata döner.
        let _ = unsafe { CancelIoEx(HANDLE(self.as_raw_socket() as *mut _), None) };
    }
}

#[cfg(not(windows))]
impl<T: Send + Sync> Sock for T {
    fn cancel(&self) {}
}

impl Listeners {
    /// Tray'in UI thread'inde çalışır, sonsuz beklememeli. Kendine bağlanarak uyandırmak yetmiyordu: ağ
    /// değişince dinlenen adres PC'den silinmiş oluyor, bağlantı kurulamıyor, tray donuyordu (ADR-0075).
    pub(super) fn stop(self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let until = std::time::Instant::now() + Duration::from_secs(2);
        // Döngü: thread bayrak denetimi ile çağrı arasındaysa ilk iptal boşa düşer
        while self.threads.iter().any(|t| !t.is_finished()) {
            if std::time::Instant::now() > until {
                log!("dinleyici durdurulamadı, bırakıldı");
                return;
            }
            self.socks.iter().for_each(|s| s.cancel());
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// 0.0.0.0 değil: seçilen arayüz (ADR-0002) + PC arayüzü için 127.0.0.1 (ADR-0003, firewall gerekmez).
/// Loopback açılamazsa telefon tarafı yine çalışır.
pub(super) fn listen(
    mut cfg: Config,
    hub: &Arc<Hub>,
    backend: &Arc<dyn Backend>,
) -> std::io::Result<Listeners> {
    let requested = cfg.bind.clone();
    // Keşif telefona yeni adresi bildirir; cfg dosyası değişmez
    cfg.bind = bind_ip(&requested);
    if cfg.bind != requested {
        log!("{requested} bu PC'de yok, {} kullanılıyor", cfg.bind);
    }
    let lan = TcpListener::bind((cfg.bind.as_str(), cfg.port))?;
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
    let mut socks: Vec<Arc<dyn Sock>> = Vec::new();
    for listener in listeners {
        addrs.push(listener.local_addr()?);
        let listener = Arc::new(listener);
        socks.push(listener.clone());
        let (token, hub, backend, s) = (token.clone(), hub.clone(), backend.clone(), stop.clone());
        threads.push(
            std::thread::Builder::new()
                .name("lowdeck-accept".into())
                .spawn(move || accept_loop(&listener, token, hub, backend, s))?,
        );
    }
    // Keşif (ADR-0007): yalnız LAN bind'inde (loopback'te telefon yok). Sorgu gelmezse uyanma yok.
    let mut discovery = false;
    if !lan_addr.ip().is_loopback() {
        match UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) {
            Ok(u) => {
                let beacon = Beacon {
                    proto: PROTO_VERSION,
                    host: cfg.bind.clone(),
                    port: lan_addr.port(),
                    name: server_name(),
                };
                let (u, s) = (Arc::new(u), stop.clone());
                socks.push(u.clone());
                threads.push(
                    std::thread::Builder::new()
                        .name("lowdeck-discovery".into())
                        .stack_size(64 * 1024)
                        .spawn(move || discovery_loop(&u, &beacon, &s))?,
                );
                discovery = true;
            }
            Err(e) => log!("keşif dinlenemedi (UDP {DISCOVERY_PORT}): {e}"),
        }
    }
    log!(
        "dinleniyor: {addrs:?}, keşif: {}",
        if discovery { "açık" } else { "kapalı" }
    );
    Ok(Listeners {
        cfg,
        requested,
        #[cfg(test)]
        addrs,
        socks,
        stop,
        threads,
    })
}

/// Keşif yanıtlayıcı: yalnız `DISCOVER_REQ`'e, kaynağa tek datagram. Yanıt arası ≥ 100 ms (yansıtma sınırı).
pub(super) fn discovery_loop(
    sock: &UdpSocket,
    beacon: &Beacon,
    stop: &std::sync::atomic::AtomicBool,
) {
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
    listener: &TcpListener,
    token: Arc<str>,
    hub: Arc<Hub>,
    backend: Arc<dyn Backend>,
    stop: Arc<std::sync::atomic::AtomicBool>,
) {
    for conn in listener.incoming() {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        let Ok(s) = conn else {
            // Ağ düşerken `accept` art arda hata verebilir: çekirdeği doldurmasın
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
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
