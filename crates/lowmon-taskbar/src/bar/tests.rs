use super::*;
use crate::{Line, Provider};

/// Çizim yolunun parça maliyetleri (µs / çağrı); pencere göstermez.
/// `cargo test --release -p lowmon-taskbar cost -- --ignored --nocapture`
#[test]
#[ignore = "ölçüm"]
fn cost() {
    /// Sürecin CPU süresi (15,6 ms çözünürlük; "taskbar" thread'i dahil).
    fn cpu_us() -> f64 {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetProcessTimes(
                h: isize,
                t: *mut [u64; 4],
                e: *mut u64,
                k: *mut u64,
                u: *mut u64,
            ) -> i32;
        }
        let (mut t, mut k, mut u) = ([0u64; 4], 0, 0);
        let e = unsafe { (&raw mut t).cast::<u64>().add(1) };
        // SAFETY: -1 = kendi sürecimiz; çıktılar yerel.
        unsafe { GetProcessTimes(-1, &mut t, e, &mut k, &mut u) };
        (k + u) as f64 / 10.0
    }
    fn t(name: &str, n: u32, mut f: impl FnMut()) {
        f(); // ısınma: font önbelleği, DLL yüklemesi
        let (s, c) = (std::time::Instant::now(), cpu_us());
        for _ in 0..n {
            f();
        }
        let (wall, cpu) = (s.elapsed().as_secs_f64() * 1e6, cpu_us() - c);
        let n = f64::from(n);
        println!("{name:<30}{:>8.1} µs   CPU {:>7.1} µs", wall / n, cpu / n);
    }
    let mut gdip = 0;
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        ..Default::default()
    };
    // SAFETY: jeton test sonunda kapatılır.
    unsafe { GdiplusStartup(&mut gdip, &input, null_mut()) };
    let cfg = Config::default();
    let fam = font_family(&cfg.font);
    let line = |s: &str| Line {
        text: s.into(),
        rgb: 0xFFFFFF,
    };
    let ai = Grid::lines([line("S 33% 2h 10m"), line("W 68% 3d 4h")])
        .with_icon(Provider::Claude, 0xFFB74D);
    let mut cols = Vec::new();
    t("draw (AI bloğu)", 500, || {
        assert!(draw(&ai, 48, 96, &cfg, fam, &mut cols).is_some());
    });
    let rows = |status: &str| {
        let row = |key| PanelRow {
            key,
            cells: ["⬤", "lowmonitor", status, "6 dk", "w"].map(line),
            pass: true,
            ..Default::default()
        };
        vec![row(1), row(2), row(3)]
    };
    let text = "Bash… · Adım 3/7 · testleri yaz";
    t("draw_rows (3 satır)", 500, || {
        assert!(draw_rows(&rows(text), None, false, 96, &cfg, fam).is_some());
    });
    t("font ailesi + font", 500, || unsafe {
        let (mut fam, mut font) = (null_mut(), null_mut());
        GdipCreateFontFamilyFromName(wide(&cfg.font).as_ptr(), null_mut(), &mut fam);
        GdipCreateFont(fam, 12.0, FontStyleRegular, UnitPixel, &mut font);
        GdipDeleteFont(font);
        GdipDeleteFontFamily(fam);
    });
    t("presentation()", 500, || {
        presentation();
    });
    t("light_theme()", 2000, || {
        light_theme();
    });
    t("widget_possible()", 2000, || {
        widget_possible();
    });
    // SAFETY: test başındaki jeton; GDI+ nesneleri silindi.
    unsafe {
        GdipDeleteFontFamily(fam);
        GdiplusShutdown(gdip);
    }

    // Uçtan uca: ekran dışında, başka thread'in penceresi taskbar yerine geçer (explorer gibi)
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            wide("Static").as_ptr(),
            null(),
            WS_POPUP | WS_VISIBLE,
            -9000,
            -9000,
            1920,
            48,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        tx.send(h as usize).unwrap();
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    });
    let tb = rx.recv().unwrap() as HWND;
    let mut bar = Bar::new(null_mut(), WM_NULL, Config::default(), &[None; 4]);
    for b in &mut bar.blocks {
        b.taskbar = tb;
        // SAFETY: üst pencere yukarıda oluşturuldu; Bar düşünce yok edilir.
        b.hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY,
                wide(CLASS).as_ptr(),
                null(),
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                tb,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        assert!(!b.hwnd.is_null());
    }
    for i in 0..4 {
        bar.show(i, ai.clone());
    }
    bar.list(1, rows(text), false);
    assert!(
        bar.list_front() == Some(3),
        "liste çizilmedi (sunum ayarı: {}, blok: {:?})",
        presentation(),
        (bar.blocks[1].w, bar.alive())
    );
    let h = bar.blocks[1].hwnd;
    t("SetWindowPos(HWND_TOP)", 400, || unsafe {
        let f = SWP_NOSIZE | SWP_NOACTIVATE;
        SetWindowPos(bar.blocks[1].hwnd, HWND_TOP, 500, 0, 0, 0, f);
        SetWindowPos(bar.blocks[2].hwnd, HWND_TOP, 700, 0, 0, 0, f);
    });
    t("ShowWindow (görünür)", 400, || unsafe {
        ShowWindow(h, SW_SHOWNA);
    });
    let mut n = 0u32;
    t("yanıp sönme karesi (2 blok)", 400, || {
        n += 1;
        for i in 1..3 {
            let rgb = 0xFFFFFF - 0x10 * (n % 5);
            bar.show(
                i,
                ai.clone().with_icon(Provider::Claude, rgb).with_badge('w'),
            );
        }
    });
    t("liste: metin değişti", 400, || {
        n += 1;
        bar.list(1, rows(&format!("{text} {n}")), false);
    });
    t("liste: aynı içerik", 400, || {
        bar.list(1, rows(text), false);
    });
}

/// Küçük listede çalışan satır fareyi alta bırakır, dikkat isteyen satır tıklanır; büyükte hepsi tıklanır.
#[test]
fn small_list_lets_clicks_through_working_rows() {
    let row = |key, pass| PanelRow {
        key,
        pass,
        ..Default::default()
    };
    let p = |hover, faint, through| Pointer {
        hover,
        faint,
        through,
    };
    let working = [row(0, false), row(1, true)];
    assert_eq!(pointer(&working, false, false, None), p(None, false, true));
    assert_eq!(pointer(&working, false, true, None), p(None, true, true));
    assert_eq!(
        pointer(&working, true, true, Some(1)),
        p(Some(1), false, false)
    );
    let mixed = [row(1, true), row(2, false)];
    assert_eq!(pointer(&mixed, false, false, None), p(None, false, false)); // hızlı tık kaçmasın
    assert_eq!(pointer(&mixed, false, true, Some(1)), p(None, true, true));
    assert_eq!(
        pointer(&mixed, false, true, Some(2)),
        p(Some(2), false, false)
    );
    assert_eq!(pointer(&mixed, false, true, None), p(None, false, false)); // kenar boşluğu
}

#[test]
fn icon_only_block_has_room_for_the_icon() {
    let cfg = Config::default();
    let mut token = 0;
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        ..Default::default()
    };
    // SAFETY: girdi geçerli; jeton aşağıda kapatılır.
    unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
    let empty = || crate::Line {
        text: String::new(),
        rgb: 0,
    };
    let grid = Grid::lines([empty(), empty()]).with_icon(crate::Provider::OpenCode, 0);
    let fam = draw::font_family(&cfg.font);
    let w = draw::draw(&grid, 40, 96, &cfg, fam, &mut Vec::new()).map_or(0, |i| i.w);
    // SAFETY: yukarıda alınanlar, bir kez.
    unsafe {
        GdipDeleteFontFamily(fam);
        GdiplusShutdown(token);
    }
    assert!(w >= 18, "genişlik {w}");
}

#[test]
fn counts_are_drawn_above_the_icon() {
    use windows_sys::Win32::Graphics::Gdi::GetPixel;
    let cfg = Config::default();
    let mut token = 0;
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        ..Default::default()
    };
    // SAFETY: girdi geçerli; jeton aşağıda kapatılır.
    unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
    let line = || crate::Line {
        text: "42% · 2h".into(),
        rgb: 0x00FF00,
    };
    let fam = draw::font_family(&cfg.font);
    // simgenin üstündeki alanda kırmızı (COLORREF alt baytı) piksel
    let red_on_top = |counts| {
        let grid = Grid::lines([line(), line()])
            .with_icon(crate::Provider::Claude, 0x0000FF)
            .with_counts(counts);
        let img = draw::draw(&grid, 48, 96, &cfg, fam, &mut Vec::new()).unwrap();
        // SAFETY: DC görüntüyle birlikte yaşar.
        (0..12).any(|y| (0..24).any(|x| unsafe { GetPixel(img.dc, x, y) } & 0xFF > 0x80))
    };
    let (some, none) = (
        red_on_top([(2, 0xFF0000), (0, 0), (0, 0)]),
        red_on_top(Default::default()),
    );
    // SAFETY: yukarıda alınanlar, bir kez.
    unsafe {
        GdipDeleteFontFamily(fam);
        GdiplusShutdown(token);
    }
    assert!(some && !none, "{some} {none}");
}

#[test]
fn bars_are_drawn() {
    use windows_sys::Win32::Graphics::Gdi::GetPixel;
    let cfg = Config::default();
    let mut token = 0;
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        ..Default::default()
    };
    // SAFETY: girdi geçerli; jeton aşağıda kapatılır.
    unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
    let line = |s: &str| crate::Line {
        text: s.into(),
        rgb: 0x00FF00,
    };
    let fam = draw::font_family(&cfg.font);
    let draw = |bars: Vec<(u8, u32)>| {
        let grid = Grid {
            rows: [vec![line("CPU: 5 %")], vec![line("CPU: 48 °C")]],
            right: false,
            icon: None,
            bars,
        };
        draw::draw(&grid, 48, 96, &cfg, fam, &mut Vec::new()).unwrap()
    };
    let none = draw(Vec::new()).w;
    // kırmızı tam çubuk (COLORREF alt baytı)
    let img = draw(vec![(10, 0xFF0000), (0, 0xFF0000)]);
    // SAFETY: DC görüntüyle birlikte yaşar.
    let red = |x, y| unsafe { GetPixel(img.dc, x, y) } & 0xFF > 0x80;
    let (full, idle_low, idle_high) = (red(3, 24), red(6, 24), img.w - none);
    // SAFETY: yukarıda alınanlar, bir kez.
    unsafe {
        GdipDeleteFontFamily(fam);
        GdiplusShutdown(token);
    }
    assert!(full && !idle_low, "{full} {idle_low}");
    assert_eq!(idle_high, 2 * 2 + 1 + 4, "iki çubuk + boşluk");
}

#[test]
fn panel_rows_are_drawn_and_hit() {
    use windows_sys::Win32::Graphics::Gdi::GetPixel;
    let cfg = Config::default();
    let mut token = 0;
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        ..Default::default()
    };
    // SAFETY: girdi geçerli; jeton aşağıda kapatılır.
    unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
    let fam = draw::font_family(&cfg.font);
    let row = |key, text: &str| PanelRow {
        key,
        cells: ["●", text, "Bitti", "2 dk", ""].map(|t| Line {
            text: t.into(),
            rgb: 0xFF0000,
        }),
        hint: "Aç".into(),
        ..Default::default()
    };
    let mut rows = [
        row(7, "kısa"),
        row(7, ""),
        row(9, "çok daha uzun başlık"),
        row(0, "+2"),
    ];
    rows[1].agent = true;
    let draw = |r: &[PanelRow], hover| draw::draw_rows(r, hover, false, 96, &cfg, fam).unwrap();
    let (img, hit) = draw(&rows, None);
    let (lit, _) = draw(&rows, Some(9));
    let narrow = draw(&rows[..1], None).0.w;
    let mid = |i: usize| hit.rows[i].0 - 10;
    // SAFETY: DC'ler görüntülerle birlikte yaşar.
    let px = |i: &Image, y| unsafe { GetPixel(i.dc, 8, y) };
    let lit_rows = [0, 1, 2].map(|i| px(&img, mid(i)) != px(&lit, mid(i)));
    let (w, h) = ((img.w, lit.w), img.h);
    drop((img, lit));
    // SAFETY: yukarıda alınanlar, bir kez.
    unsafe {
        GdipDeleteFontFamily(fam);
        GdiplusShutdown(token);
    }
    assert!(w.0 > narrow && w.0 == w.1, "{w:?} {narrow}"); // ipucu genişletmez
    assert_eq!(lit_rows, [false, false, true]);
    let at = [0, 1, 2, 3].map(|i| hit.at(mid(i)));
    assert_eq!(at, [Some(7), Some(7), Some(9), None]);
    assert_eq!((hit.at(0), hit.at(h - 1)), (None, None)); // kenar boşluğu satır değil
}
