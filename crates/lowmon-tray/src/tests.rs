use super::*;

#[test]
fn tooltip_format() {
    let l = Live {
        cpu: 1234,
        ram_kb: 8 << 20,
        rx_bps: 3 << 19,
        tx_bps: 0,
        ..Live::default()
    };
    assert_eq!(
        tooltip(Some(l), 16 << 20, &[], None, None),
        "CPU 12% · RAM 50% · ↓1.5 MB/s"
    );
    assert_eq!(
        tooltip(
            Some(l),
            16 << 20,
            &["cpu_high".into(), "wan_rx".into()],
            Some("toco"),
            None
        ),
        "CPU 12% · RAM 50% · ↓1.5 MB/s · 📱 toco · ⚠ cpu_high, wan_rx"
    );
    // issue #101: uzun alarm listesinde AI hatası 127 UTF-16 sınırının içinde kalır
    let err = format!("⚠ {}", "OAuth: token süresi dolmuş");
    let many: Vec<String> = (0..12).map(|i| format!("alarm_{i}")).collect();
    let tip = tooltip(Some(l), 16 << 20, &many, Some("Pixel 9 Pro XL"), Some(&err));
    let head: String = char::decode_utf16(tip.encode_utf16().take(127))
        .map(|c| c.unwrap_or('?'))
        .collect();
    assert!(head.contains("AI ⚠ OAuth: token süresi dolmuş"), "{head}");
    assert_eq!(
        tooltip(Some(Live { rx_bps: 2048, ..l }), 0, &[], None, None),
        "CPU 12% · RAM 0% · ↓2 KB/s"
    );
    assert_eq!(
        tooltip(None, 1, &["x".into()], Some("toco"), None),
        "LowMonitor: servise bağlı değil · 📱 toco"
    );
}

#[test]
fn cpu_is_a_mean_of_the_last_three_samples() {
    let mut last = Vec::new();
    // tek örneklik sıçrama "%100" olmaz; süren yük 3 örnekte %100'e ulaşır
    let shown: Vec<u16> = [1000, 10_000, 1000, 10_000, 10_000, 10_000]
        .iter()
        .map(|&v| smooth_cpu(&mut last, v))
        .collect();
    assert_eq!(shown, [1000, 5500, 4000, 7000, 7000, 10_000]);
}

#[test]
fn events_update_active_list() {
    let mut a = vec!["old".to_string()];
    let b = on_event(&mut a, EventKind::AlarmRaise, "cpu_high", 9350);
    assert_eq!(b.as_deref(), Some("cpu_high: 93.5"));
    on_event(&mut a, EventKind::AlarmRaise, "cpu_high", 9400); // yinelenen Raise
    assert_eq!(a, ["old", "cpu_high"]);
    assert_eq!(on_event(&mut a, EventKind::AlarmClear, "old", 0), None);
    assert_eq!(on_event(&mut a, EventKind::System, "write_error", 0), None);
    assert_eq!(a, ["cpu_high"]);
    assert_eq!(snapshot_text(&[]), None);
    assert_eq!(snapshot_text(&a).as_deref(), Some("Aktif alarm: cpu_high"));
}

#[test]
fn indicator_menu_writes() {
    // ADR-0053: kök `font_pt` ve `[sys]` hücre anahtarı, mevcut dosyada doğru yere yazılır
    let text = "font_pt = 9.0\n\n[sys]\nmonitor = \"left\"\n";
    let check = |s: &str| lowmon_taskbar::Config::parse(s).map(|_| ());
    let out = lowmon_deck::tomlw::apply(
        text,
        &[
            (&["font_pt"], Val::Float(10.5)),
            (&["sys", "show_gpu"], Val::Bool(false)),
        ],
        check,
    )
    .unwrap();
    let c = lowmon_taskbar::Config::parse(&out).unwrap();
    assert_eq!(c.font_pt, 10.5);
    assert!(!c.sys.show_gpu && c.sys.show_cpu);
    let fresh = lowmon_deck::tomlw::apply("", &[(&["font_pt"], Val::Float(12.0))], check);
    assert_eq!(
        lowmon_taskbar::Config::parse(&fresh.unwrap())
            .unwrap()
            .font_pt,
        12.0
    );
    assert_eq!(ID_CELL_LAST, 68);
    assert_eq!(ID_SIZE_LAST, 73);
}

/// Aynı pencerede iki zamanlayıcı aynı kimliği alırsa ilk `match` kolu ikisini de yutar.
#[test]
fn timer_ids_are_distinct() {
    let mut ids = [
        ai::TIMER,
        ai::TIMER_BLINK,
        ai::TIMER_FADE,
        ai::TIMER_ROT,
        ai::TIMER_HOVER,
        ai::TIMER_LINGER,
        ai::TIMER_SCREEN,
        ai::TIMER_PANEL,
        TIMER_UPDATE,
        TIMER_DISPLAY,
    ];
    ids.sort_unstable();
    assert!(ids.windows(2).all(|w| w[0] != w[1]), "{ids:x?}");
}

#[test]
fn icon_cells() {
    let at = |p: &[u32], x: usize, y: usize| p[y * 16 + x];
    let p = pixels(16, Some((30.0, 95.0)), false, false);
    // CPU %30: alt bölme dolu, ikinci bölmenin yalnız alt satırı
    assert_eq!(at(&p, 0, 14), 0xFFF4_F4F4);
    assert_eq!(at(&p, 0, 10), 0xFFF4_F4F4);
    assert_eq!(at(&p, 0, 9) >> 24, 0x40);
    // RAM ≥%90: kesintisiz kırmızı blok, ortası yarık
    assert!((0..15).all(|y| at(&p, 10, y) == 0xFFFF_3B4E && at(&p, 15, y) == 0xFFFF_3B4E));
    assert_eq!((at(&p, 12, 0), at(&p, 7, 0)), (0, 0));
    let q = pixels(16, Some((65.0, 80.0)), true, true);
    assert_eq!(at(&q, 0, 14), 0xFFB5_8900, "≥%60 sarı");
    assert_eq!(at(&q, 10, 14), 0xFFE8_590C, "≥%75 turuncu");
    assert_eq!(at(&q, 7, 0), 0xFF8B_2BE2, "AI çalışıyor");
    let off = pixels(16, None, false, true);
    assert_eq!(at(&off, 6, 6), 0xFFFF_3B4E, "çarpı");
    assert_eq!(
        (at(&off, 1, 13), at(&off, 7, 0)),
        (0, 0),
        "boş çerçeve, AI yok"
    );
    for n in [20, 24, 32] {
        assert_eq!(pixels(n, Some((100.0, 100.0)), false, true).len(), n * n);
        pixels(n, None, false, false);
    }
}

#[test]
fn core_bars_are_sorted_then_smoothed() {
    let (c, n) = sorted_cores(&[0, 200, 40, 10]);
    assert_eq!((n, &c[..4]), (4, &[200, 40, 10, 0][..]));
    // 32 iş parçacığı 16 çubuğa: en yoğunu hep görünür
    let mut load = [0u8; 32];
    load[31] = 200;
    let (c, n) = sorted_cores(&load);
    assert_eq!((n, c[0], c[1]), (16, 200, 0));
    // yük çekirdek değiştirse de sıralı ilk çubuk dolu kalır
    let mut last = Vec::new();
    for load in [[200, 0], [0, 200], [200, 0]] {
        assert_eq!(
            smooth_cores(&mut last, sorted_cores(&load).0)[..2],
            [200, 0]
        );
    }
}
