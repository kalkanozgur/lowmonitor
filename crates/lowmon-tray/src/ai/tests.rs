use super::*;

#[test]
fn blink_is_smooth_and_time_based() {
    assert_eq!(blink(0xFFFFFF, 0), 0xFFFFFF);
    assert_eq!(blink(0xFFFFFF, 1000), 0xFFB74D);
    assert_eq!(blink(0xFFFFFF, 2000), 0xFFFFFF);
    assert_eq!(blink(0xFFFFFF, -1000), 0xFFB74D);
    let mid = blink(0xFFFFFF, 500); // yarı yolda
    assert!((0xB7..0xFF).contains(&((mid >> 8) & 0xFF)), "{mid:06X}");
    // kademeli: 2 s'lik turda en çok 5 renk, 8 değişim (30 tik değil)
    let tones: Vec<u32> = (0..2000)
        .step_by(BLINK_STEP_MS as usize)
        .map(|t| blink(0xFFFFFF, t))
        .collect();
    let changes = tones.windows(2).filter(|w| w[0] != w[1]).count();
    let mut distinct = tones.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert!(
        distinct.len() == 5 && changes <= 8,
        "{distinct:06X?} {changes}"
    );
}

/// 5 dk girdi yoksa animasyon durur; tik sayacının dönmesi "yok" saydırmaz.
/// İki oturum balonu sırayla alırken kayan yazı yine iki turda biter: 5 dakikada kare sayısı sınırlı.
#[test]
fn scroll_ends_while_two_sessions_alternate() {
    use lowmon_ai::activity::{FRAME_MS, step_frame};
    let step = |i: usize| {
        Some((
            i,
            5,
            format!("{i}. adım: kırk karakterden uzun bir plan adımı metni"),
        ))
    };
    let mut seen = Vec::new();
    let moving = (0..300_000 / FRAME_MS)
        .map(|k| k * FRAME_MS)
        .filter(|now| {
            let s = step((now / 3000 % 2) as usize); // balon 3 s'de bir el değiştirir
            let text = s.as_ref().unwrap().2.clone();
            let (t0, _) = step_start(&mut seen, s, *now);
            step_frame(&text, Some(((now - t0) / FRAME_MS) as u32)).1
        })
        .count();
    assert!((1..=150).contains(&moving), "{moving} / 1200 kare");
}

#[test]
fn step_animation_resumes_and_new_step_starts_over() {
    let s = |i| Some((i, 9, "adım".to_string()));
    let mut seen = Vec::new();
    assert_eq!(step_start(&mut seen, s(0), 10), (10, true));
    assert_eq!(step_start(&mut seen, s(0), 20), (10, false));
    assert_eq!(step_start(&mut seen, s(1), 30), (30, true));
    assert_eq!(step_start(&mut seen, s(0), 40), (10, true));
    for i in 2..20 {
        step_start(&mut seen, s(i), 50);
    }
    assert!(seen.len() <= 8);
    assert_eq!(step_start(&mut seen, s(0), 60), (60, true)); // çoktan unutuldu
}

#[test]
fn away_after_five_minutes_without_input() {
    assert!(!is_away(1000, 1000 + 299_999));
    assert!(is_away(1000, 1000 + 300_000));
    assert!(!is_away(u32::MAX - 10, 10));
}

#[test]
fn colors() {
    assert_eq!(color(Level::Normal, false), 0xFFFFFF);
    assert_eq!(color(Level::Normal, true), 0x1A1A1A);
    assert_eq!(color(Level::Critical, true), 0xE5484D);
    assert_eq!(color(Level::Dim, false), 0x9A9A9A);
}

#[test]
fn empty_is_dim() {
    let s = lowmon_ai::api::Snapshot::default();
    let cfg = Config::default();
    assert_eq!(
        usage::levels(&s, 0, &cfg.colors, true),
        (Level::Dim, Level::Dim)
    );
    assert_eq!(
        text::taskbar(&s, 0, text::Lang::En, true, false),
        ["S —", "W —"]
    );
}

#[test]
fn short_line() {
    use lowmon_ai::api::{Snapshot, Window};
    let w = |u| {
        Some(Window {
            utilization: u,
            resets_at: None,
        })
    };
    let s = Snapshot {
        five_hour: w(33.4),
        seven_day: w(68.0),
        ..Default::default()
    };
    assert_eq!(short_of(&s, text::Lang::Tr).as_deref(), Some("%33/%68"));
    let s = Snapshot {
        five_hour: None,
        ..s
    };
    assert_eq!(short_of(&s, text::Lang::En).as_deref(), Some("–/68%"));
    assert_eq!(short_of(&Snapshot::default(), text::Lang::Tr), None);
}

#[test]
fn account_blocks_and_badge() {
    let cfg = Config::default();
    let acc = |l: &str| lowmon_ai::Account {
        label: l.into(),
        ..Default::default()
    };
    let st = State {
        accounts: vec![acc("claude"), acc("work")],
        ..Default::default()
    };
    LABELS.set(vec!["claude".into(), "work".into()]);
    let mut cfg = cfg;
    cfg.account_names.insert("work".into(), "İş".into());
    let g = account_grid(&st, 1, &cfg, 0, false, None);
    assert_eq!(g.icon.and_then(|i| i.badge), Some('i'));
    assert_eq!(
        slots_of(&[Provider::Claude, Provider::Codex]),
        vec![
            (Provider::Claude, 0),
            (Provider::Claude, 1),
            (Provider::Codex, 0)
        ]
    );
    assert_eq!(account_lines(&st)[1], "work · —");
    LABELS.set(Vec::new());
}

#[test]
fn session_in_other_desktop_profile() {
    let root = std::env::temp_dir().join(format!("lowmon-test-prof-{}", std::process::id()));
    let d = root.join("Claude-personal/claude-code-sessions/u/org");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("local_a.json"), "{}").unwrap();
    std::fs::create_dir_all(root.join("Claude/claude-code-sessions/u/org")).unwrap();
    std::fs::write(
        root.join("Claude/claude-code-sessions/u/org/local_b.json"),
        "{}",
    )
    .unwrap();
    assert_eq!(
        other_profile(&root, "local_a"),
        Some(root.join("Claude-personal"))
    );
    assert_eq!(other_profile(&root, "local_b"), None); // varsayılan profil
    assert_eq!(other_profile(&root, "local_c"), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn session_in_msix_package_profile() {
    let root = std::env::temp_dir().join(format!("lowmon-test-msix-{}", std::process::id()));
    let appdata = root.join("AppData/Roaming");
    let msix = root.join("LocalAppData/Packages/Claude_x/LocalCache/Roaming");
    let d = msix.join("Claude-personal/claude-code-sessions/a/b");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("local_msix.json"), "{}").unwrap();
    assert_eq!(
        other_profile(&msix, "local_msix"),
        Some(msix.join("Claude-personal"))
    );
    // `--user-data-dir` yalnız klasör adını kullanır: %APPDATA%\Claude-personal
    let found = other_profile(&msix, "local_msix").unwrap();
    assert_eq!(
        appdata.join(found.file_name().unwrap()),
        appdata.join("Claude-personal")
    );
    assert_eq!(other_profile(&msix, "local_yok"), None);
    let _ = std::fs::remove_dir_all(&root);
}

/// Elle, bir Claude masaüstü oturumunun içinden (o oturumu 4 kez öne getirir):
/// `cargo test -p lowmon-tray -- --ignored claude_link`
#[test]
#[ignore = "Claude penceresini açar"]
fn claude_link_leaves_no_handles() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
    let host = std::env::var("CLAUDE_CODE_HOST_SESSION_ID").unwrap();
    let open = || {
        open_host_session(&host);
        std::thread::sleep(std::time::Duration::from_millis(1800));
        let mut n = 0;
        // SAFETY: kendi sürecimizin sahte tutamacı ve yığındaki sayaç.
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut n) };
        n
    };
    let first = open(); // ilk çağrı kabuk kitaplıklarını yükler
    let counts = [open(), open(), open()];
    assert!(counts[2] <= first + 6, "{first} → {counts:?}");
}

#[test]
fn every_account_block_blinks_together() {
    use lowmon_ai::activity::{Event, Hook};
    let ev = |session: &str, org: &str| Event {
        source: lowmon_ai::activity::Source::Claude,
        session: session.into(),
        hook: Hook::UserPromptSubmit,
        interrupted: false,
        tool: String::new(),
        project: String::new(),
        detail: String::new(),
        bg: 0,
        window: 0,
        host: String::new(),
        org: org.into(),
        plan: None,
        step: None,
        arg_keys: String::new(),
        agent: String::new(),
        tool_use_id: String::new(),
    };
    LABELS.set(vec!["personal".into(), "work".into()]);
    ORG_LABELS.set([("o-work".to_string(), "work".to_string())].into());
    ACTIVITY.with_borrow_mut(|a| {
        a.apply(&ev("p", ""), 10);
        a.apply(&ev("w", "o-work"), 11);
    });
    // İkisi de çalışıyor: ikisi de yanar (kademe zamana bağlı, `blink`)
    assert!(account_rgb(0, false).is_some());
    assert!(account_rgb(1, false).is_some());
    ACTIVITY.set(Default::default());
    assert_eq!(account_rgb(1, false), None);
    LABELS.set(Vec::new());
    ORG_LABELS.set(Default::default());
}

#[test]
fn codex_reset_is_dim_and_omitted_from_deck() {
    let cfg = Config::default();
    let st = State {
        source: "Codex",
        fetched_at: 100,
        snapshot: lowmon_ai::codex::parse_line(
            r#"{"payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":14,"window_minutes":300,"resets_at":110},"secondary":{"used_percent":0,"window_minutes":10080,"resets_at":900}}}}"#,
            100,
        ),
        ..Default::default()
    };
    // Önbellekteki ölçüm, iki dosya taraması arasında sıfırlandı.
    let grid = provider_grid(Provider::Codex, &st, &cfg, 110, false, None);
    assert_eq!(grid.rows[0][0].text, "↻");
    assert_eq!(grid.rows[0][0].rgb, color(Level::Dim, false));
    assert_eq!(grid.rows[1][0].rgb, color(Level::Normal, false));
    let u = usage_of(&st, &cfg, 110).unwrap();
    assert!(u.session.is_none());
    assert_eq!(u.week.unwrap().pct, 0);
    assert!(!u.stale);
}

#[test]
fn usage_for_deck() {
    use lowmon_ai::api::Snapshot;
    let cfg = Config::default();
    let now = 1_000_000;
    let mut st = State {
        snapshot: Some(Snapshot {
            five_hour: Some(Window {
                utilization: 33.44,
                resets_at: Some(now + 4 * 3600),
            }),
            seven_day: Some(Window {
                utilization: 95.0,
                resets_at: None,
            }),
            ..Default::default()
        }),
        fetched_at: now - 10,
        source: "OAuth",
        active: true,
        ..Default::default()
    };
    let u = usage_of(&st, &cfg, now).unwrap();
    let s = u.session.unwrap();
    assert_eq!(
        (s.pct, s.resets_at, s.level),
        (334, now as u64 + 4 * 3600, 1)
    ); // beklenen %20 → tempo önde
    let w = u.week.unwrap();
    assert_eq!((w.pct, w.resets_at, w.level), (950, 0, 2));
    assert!(!u.stale && u.error.is_empty() && u.source == "OAuth");
    st.active = false;
    assert!(usage_of(&st, &cfg, now).unwrap().stale);
    st.snapshot = None;
    assert_eq!(usage_of(&st, &cfg, now), None);
}

#[test]
fn status_line() {
    let mut st = State::default();
    assert_eq!(status(&st, 100, None), "Claude kapalı · sorgu yok");
    st.active = true;
    assert_eq!(status(&st, 100, None), "Sorgulanıyor…");
    st.fetched_at = 1000;
    st.source = "OAuth";
    assert_eq!(status(&st, 1130, None), "OAuth · 2 dk önce");
    st.active = false;
    assert_eq!(status(&st, 1000, None), "OAuth · 0 dk önce · Claude kapalı");
    st.error = "x".repeat(100);
    assert_eq!(status(&st, 1000, None).chars().count(), 80);
    assert!(status(&st, 0, Some("ai.toml: bozuk")).starts_with("Ayar hatası"));
}

#[test]
fn login_hint() {
    assert!(hint("OAuth: token süresi dolmuş").is_some());
    assert!(hint("OAuth yenileme: HTTP 400 | Web: sessionKey kayıtlı değil").is_some());
    assert!(hint("OAuth: HTTP 503").is_none());
    assert!(hint("").is_none());
}

#[test]
fn filters_antigravity_pools() {
    use lowmon_ai::antigravity::QuotaGroup;
    let mk = |name: &str| QuotaGroup {
        name: name.into(),
        ..Default::default()
    };
    let all = || vec![mk("Gemini"), mk("Claude and GPT")];
    assert_eq!(filter_gemini_groups(all(), true, true).len(), 2);
    let g = filter_gemini_groups(all(), true, false);
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].name, "Gemini");
    let c = filter_gemini_groups(all(), false, true);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "Claude and GPT");
    assert_eq!(filter_gemini_groups(all(), false, false).len(), 2);
}

#[test]
fn wave_phase_steps() {
    assert_eq!(wave_phase(0), 0);
    assert_eq!(wave_phase(250), 1);
    assert_eq!(wave_phase(1000), 4);
    assert_eq!(wave_phase(1750), 7);
    assert_eq!(wave_phase(2000), 0);
    assert_eq!(wave_phase(-250), 7);
}

#[test]
fn hook_state_keeps_marker_and_opt_out() {
    let (m, off) = super::hooks::parse_state("12 C:\\x\\lowmon-tray.exe\ncodex,gemini\n");
    assert_eq!(m, "12 C:\\x\\lowmon-tray.exe");
    assert_eq!(off, ["codex", "gemini"]);
    assert_eq!(super::hooks::parse_state(""), (String::new(), Vec::new()));
}

fn panel_row(key: usize, kind: lowmon_ai::activity::Kind) -> lowmon_ai::activity::PanelRow {
    lowmon_ai::activity::PanelRow {
        key,
        source: lowmon_ai::activity::Source::Codex,
        org: String::new(),
        kind,
        head: String::new(),
        status: String::new(),
        elapsed: String::new(),
        agents: Vec::new(),
        openable: true,
    }
}

#[test]
fn open_panel_keeps_rows_in_place() {
    let mut order = Vec::new();
    let mut run = |keys: &[usize]| {
        let row = |&k| panel_row(k, lowmon_ai::activity::Kind::Working);
        let mut l: Vec<_> = keys.iter().map(row).collect();
        keep_order(&mut l, &mut order);
        order.clone()
    };
    assert_eq!(run(&[3, 1, 2]), [3, 1, 2]); // açılış: öncelik sırası
    assert_eq!(run(&[2, 3, 1]), [3, 1, 2]); // öncelik değişti, satırlar yerinde
    assert_eq!(run(&[2, 9, 1]), [9, 1, 2]); // yeni oturum üste, kapanan düşer
}

#[test]
fn panel_rows_mark_state_and_groups() {
    use lowmon_ai::activity::Kind::*;
    let mut list = [(1, Waiting), (2, Working), (3, Done), (4, Done)].map(|(k, s)| panel_row(k, s));
    list[1].agents = vec![("tarama".into(), "1 dk".into())];
    let rows = rows_of(&list, 2, false);
    let keys: Vec<_> = rows.iter().map(|r| r.key).collect();
    assert_eq!(keys, [1, 2, 2, 3, 4, 0]); // alt ajan üst oturumu açar, "+2" tıklanmaz
    let rules: Vec<_> = rows.iter().filter(|r| r.rule).map(|r| r.key).collect();
    assert_eq!(rules, [3]); // tek çizgi, bitenlerin başında
    assert!(rows[0].accent.is_some() && rows[1].accent.is_none());
    let mut marks: Vec<_> = [Waiting, Error, Working, Done]
        .map(|k| {
            rows_of(&[panel_row(1, k)], 0, false)[0].cells[0]
                .text
                .clone()
        })
        .into();
    marks.dedup();
    assert_eq!(marks.len(), 4); // durum renksiz de ayrılır
    // yalnız bitenler, ya da açıkken sıraya karışmış biten: çizgi yok
    assert!(rows_of(&list[2..], 0, false).iter().all(|r| !r.rule));
    list.swap(1, 3);
    list.swap(2, 3);
    assert!(rows_of(&list[..3], 0, false).iter().all(|r| !r.rule));
}

/// WCAG AA: panel yazısı düz ve vurgulu zeminde en az 4,5:1.
#[test]
fn panel_colors_are_readable() {
    use lowmon_ai::activity::Kind::*;
    let lum = |c: u32| {
        let ch = |s: u32| {
            let v = f64::from((c >> s) & 0xFF) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
    };
    // `lowmon-taskbar` `body_colors` zemini ve %9 vurgusu
    for (light, grounds) in [(false, [0x2B2B2B, 0x3F3F3F]), (true, [0xF3F3F3, 0xDCDCDC])] {
        for kind in [None, Some(Waiting), Some(Error), Some(Working), Some(Done)] {
            for bg in grounds {
                let (a, b) = (lum(panel_rgb(kind, light)) + 0.05, lum(bg) + 0.05);
                let ratio = a.max(b) / a.min(b);
                // simge (biten ✓) yazı değil: 3:1 yeter
                let need = if kind == Some(Done) { 3.0 } else { 4.5 };
                assert!(ratio >= need, "{kind:?} açık={light} {bg:06x}: {ratio:.2}");
            }
        }
    }
}
