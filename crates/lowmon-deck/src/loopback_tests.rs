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
