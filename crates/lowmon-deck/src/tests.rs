use super::*;
use std::net::TcpListener;

struct Null;
impl Backend for Null {
    fn audio(&self, _: AudioCmd) {}
    fn media(&self, _: MediaCmd) {}
}

/// Hello → tam durum; değişmeyen durum push edilmez; ikinci pencere ilkini düşürmez.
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
    hub.set_audio_level(60, true);
    assert!(matches!(
        read_frame::<_, S2C>(&mut a, &mut buf).unwrap(),
        S2C::Audio(s) if s.volume == 60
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

/// ADR-0003, ADR-0103: telefon (LAN) ve PC arayüzü birbirini düşürmez; ikinci pencere (yönetici kopyası) de
/// ilkini düşürmez. Yuva doluysa yeni gelen reddedilir: en eskisi düşseydi hepsi sırayla kopup bağlanırdı.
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
    let _more: Vec<_> = (1..MAX_LOCAL).map(|_| client(local)).collect();
    let extra = TcpStream::connect(local).unwrap();
    let hello = C2S::Hello {
        proto: PROTO_VERSION,
        token: "t".into(),
        name: "x".into(),
    };
    write_frame(&mut BufWriter::new(extra.try_clone().unwrap()), &hello).unwrap();
    assert!(
        read_frame::<_, S2C>(&mut BufReader::new(extra), &mut buf).is_err(),
        "yuva dolu"
    );
    hub.set_audio_level(15, false);
    for rd in [&mut a, &mut b] {
        assert!(matches!(
            read_frame::<_, S2C>(rd, &mut buf).unwrap(),
            S2C::Audio(_)
        ));
    }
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
    // Tray'in kendi alarmı servis listesiyle silinmez; kapatılmışsa geri gelmez
    hub.push_event(EventItem {
        name: "Temp.CPU".into(),
        ..Default::default()
    });
    hub.set_alarms(vec!["disk".into()]);
    assert_eq!(hub.lock().alarms, ["disk", "Temp.CPU"]);
    hub.dismiss_alarms();
    hub.set_alarms(Vec::new());
    assert!(hub.lock().alarms.is_empty());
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
        ..Default::default()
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
    let sock = Arc::new(UdpSocket::bind("127.0.0.1:0").unwrap());
    let addr = sock.local_addr().unwrap();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let b = Beacon {
        proto: PROTO_VERSION,
        host: "192.168.1.20".into(),
        port: 47810,
        name: "pc".into(),
    };
    let t = {
        let (sock, stop, b) = (sock.clone(), stop.clone(), b.clone());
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
    // Bekleyen `recv_from` datagram göndermeden uyanır (`Listeners::stop`)
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let until = std::time::Instant::now() + Duration::from_secs(1);
    while !t.is_finished() {
        assert!(std::time::Instant::now() < until, "recv_from uyanmadı");
        sock.cancel();
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn firewall_rule() {
    let a = firewall_args(
        47810,
        r"C:\Users\a b\AppData\Local\LowDeck\lowdeck-agent.exe",
    );
    assert!(a.starts_with("/c netsh advfirewall firewall delete rule name=\"LowMonitor deck\""));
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
            if let r @ S2C::PowerResult { .. } = read_frame::<_, S2C>(&mut rd, &mut buf).unwrap() {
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
    let c: Config = toml::from_str("bind = \"1.2.3.4\"\ntoken = \"t\"\npower = false\n").unwrap();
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

/// Hello göndermeyen bağlantılar sınırlı: IP başına 4, toplam 16; yer boşalınca yenisi girer.
#[test]
fn unauthenticated_connections_are_capped() {
    let hub = Hub::default();
    let ip = |n: u8| IpAddr::from([192, 168, 1, n]);
    let mut held: Vec<_> = (0..4).map(|_| hub.admit(ip(1)).unwrap()).collect();
    assert!(hub.admit(ip(1)).is_none());
    for n in 2..5 {
        held.extend((0..4).map(|_| hub.admit(ip(n)).unwrap()));
    }
    assert!(hub.admit(ip(9)).is_none());
    held.pop();
    assert!(hub.admit(ip(9)).is_some());
}

/// Aynı adresten 5 hatalı anahtar: bağlantı kabul edilmez; başka adres etkilenmez, ayar yenilenince açılır.
#[test]
fn repeated_bad_tokens_are_refused() {
    let hub = Hub::default();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let ip = l.local_addr().unwrap().ip();
    for _ in 0..MAX_BAD_TOKENS {
        assert!(hub.admit(ip).is_some());
        let s = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let hello = C2S::Hello {
            proto: PROTO_VERSION,
            token: "x".into(),
            name: "x".into(),
        };
        write_frame(&mut BufWriter::new(s), &hello).unwrap();
        handle_in(l.accept().unwrap().0, SLOT_LAN, "t", &hub, &Null).unwrap();
    }
    assert!(hub.admit(ip).is_none());
    assert!(hub.admit(IpAddr::from([192, 168, 1, 9])).is_some());
    hub.kick(false);
    assert!(hub.admit(ip).is_some());
}

/// ADR-0103: ağ adresi değişince (yeniden yükleme) telefon düşer, arayüzün bağlantısı kopmaz; anahtar
/// değişince ikisi de düşer.
#[test]
fn reload_keeps_the_interface_connected() {
    let mut r = Running {
        hub: Arc::new(Hub::default()),
        backend: Arc::new(Null),
        listeners: None,
    };
    let cfg = Config {
        bind: "127.0.0.1".into(),
        port: 0,
        token: "t".into(),
        power: true,
    };
    r.reload(cfg.clone()).unwrap();
    let (_wa, mut phone) = client(serve(&r.hub, SLOT_LAN, Arc::new(Null)));
    let (mut w, mut ui) = client(serve(&r.hub, SLOT_LOCAL, Arc::new(Null)));
    let mut buf = [0u8; MAX_FRAME];
    r.reload(cfg.clone()).unwrap();
    assert!(read_frame::<_, S2C>(&mut phone, &mut buf).is_err());
    write_frame(&mut w, &C2S::Ping(7)).unwrap();
    assert_eq!(
        read_frame::<_, S2C>(&mut ui, &mut buf).unwrap(),
        S2C::Pong(7)
    );
    r.reload(Config {
        token: "yeni".into(),
        ..cfg
    })
    .unwrap();
    assert!(read_frame::<_, S2C>(&mut ui, &mut buf).is_err());
    r.stop();
}

/// Bayt damlatan bağlantı da `HELLO_TIMEOUT` sonunda düşer.
#[test]
fn trickled_hello_times_out() {
    use std::io::Write;
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut s = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    std::thread::spawn(move || {
        // Uzunluğu büyük bir çerçeve: baytlar geldikçe okuma zaman aşımı yenilenirdi
        while s.write_all(&[1]).is_ok() {
            std::thread::sleep(HELLO_TIMEOUT / 6);
        }
    });
    let t = std::time::Instant::now();
    let r = handle_in(l.accept().unwrap().0, SLOT_LAN, "t", &Hub::default(), &Null);
    assert!(r.is_err());
    assert!(t.elapsed() < HELLO_TIMEOUT * 2, "{:?}", t.elapsed());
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

/// Gerçek LAN adresi dinlenmez: her yeni test exe'si güvenlik duvarı penceresi açtırırdı.
#[test]
fn stale_bind_falls_back_to_lan_ip() {
    assert_eq!(bind_ip("192.0.2.1"), lan_ip()); // TEST-NET: bu PC'de yok
    assert_eq!(bind_ip("127.0.0.1"), "127.0.0.1");
    assert_eq!(bind_ip(&lan_ip()), lan_ip());
    assert_eq!(bind_ip("a\0b"), "a\0b"); // bozuk adres LAN'a açılmaz
}

/// `stop` bağlantı kurmadan uyandırır (ağ değişince adrese ulaşılamaz), hemen döner ve port boşalır.
#[test]
fn stop_wakes_listeners_without_connecting() {
    let hub = Arc::new(Hub::default());
    let backend: Arc<dyn Backend> = Arc::new(Null);
    let cfg = |port| Config {
        bind: "127.0.0.1".into(),
        port,
        token: "t".into(),
        power: true,
    };
    let r = listen(cfg(0), &hub, &backend).unwrap();
    let port = r.addrs[0].port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        r.stop();
        let _ = tx.send(());
    });
    rx.recv_timeout(Duration::from_secs(1))
        .expect("stop takıldı");
    listen(cfg(port), &hub, &backend)
        .expect("port boşalmalı")
        .stop();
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
