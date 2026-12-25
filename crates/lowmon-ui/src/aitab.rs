//! AI sekmesi (ADR-0032 Faz 5, ADR-0054): token harcaması (bugün / hafta / hız), zamana göre sütun grafiği, model / araç grubu /
//! proje özeti, oturum tablosu. Rapor `lowmon_ai::report` (dosyalardan, arka iş parçacığında);
//! görünüm / proje değişimi yalnız yeniden çizer.
use crate::{
    AI_SLOT, AcctChip, Ai, AiStat, CHARTS, GroupRow, MainWindow, ModelRow, ProjRow, QuotaRow,
    SessRow, fmt_time, render_slot, unix_now,
};
use lowmon_ai::breakdown::{Session, Spend, group_label};
use lowmon_ai::report::{self, Data, View, format_tokens};
use lowmon_ai::text::{Lang, lang, tr};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::{Cell, RefCell};

/// Sütun: başlangıç (Unix s), genişlik (s), model başına efektif token.
type Column = (i64, i64, Vec<(String, f64)>);

thread_local! {
    static DATA: RefCell<Option<Data>> = const { RefCell::new(None) };
    static QUOTAS: RefCell<Vec<lowmon_ai::antigravity::QuotaGroup>> = const { RefCell::new(Vec::new()) };
    static CODEX: RefCell<lowmon_ai::State> = RefCell::new(lowmon_ai::State::default());
    static COLORS: RefCell<lowmon_ai::usage::Colors> = RefCell::new(Default::default());
    /// Son çizilen sütunlar: (başlangıç, genişlik s, model başına efektif); hover bunu kullanır.
    static BARS: RefCell<Vec<Column>> = const { RefCell::new(Vec::new()) };
    /// Süren kurulum: `Some(kotalar dahil mi)`
    static BUSY: Cell<Option<bool>> = const { Cell::new(None) };
    /// Kotasız kurulum sürerken istenen yenileme (yerel saat farkı); bitince çalışır
    static AGAIN: Cell<Option<i64>> = const { Cell::new(None) };
    /// Canlı bandı için son rapor kurulumu (Unix s)
    static LIVE_AT: Cell<i64> = const { Cell::new(0) };
    /// Son çizilen grafik aralığı (unix s); hover bunu kullanır.
    static RANGE: Cell<(i64, i64)> = const { Cell::new((0, 0)) };
}

pub fn init(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Ai>();
    let w = ui.as_weak();
    g.on_report(move |rebuild| {
        let Some(ui) = w.upgrade() else { return };
        if rebuild {
            refresh(&ui, offset);
        } else {
            render(&ui, offset);
        }
    });
    let w = ui.as_weak();
    g.on_rename(move |label, name| {
        let Some(ui) = w.upgrade() else { return };
        match rename(&label, name.trim()) {
            Ok(()) => {
                // Taskbar rozeti görünen adın baş harfi: tray yeniden okusun
                #[cfg(windows)]
                crate::win::tray_reload(1);
                render(&ui, offset);
            }
            Err(e) => ui.global::<Ai>().set_status(e.into()),
        }
    });
}

/// `ai.toml` `[account_names] <label> = "<ad>"`; boş ad anahtarı kaldırır. Yorumlar korunur.
fn rename(label: &str, name: &str) -> Result<(), String> {
    // Giriş adı klasör adından gelir; anahtar yoluna girmeden önce biçim denetimi
    if label.is_empty()
        || !label
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    {
        return Err(tr("Geçersiz hesap", "Invalid account").into());
    }
    if name.chars().count() > 24 {
        return Err(tr("Ad en çok 24 karakter", "Name: at most 24 characters").into());
    }
    let val = if name.is_empty() {
        crate::settings::Val::Remove
    } else {
        crate::settings::Val::Str(name.into())
    };
    let path: [&str; 2] = ["account_names", label];
    crate::settings::write(&lowmon_ai::config_path(), &[(&path, val)], |s| {
        lowmon_ai::Config::parse(s).map(|_| ())
    })
}

/// Raporu arka planda kurar; sürerken ikinci istek yok sayılır.
pub fn refresh(ui: &MainWindow, offset: i64) {
    ui.global::<Ai>()
        .set_status(tr("Yükleniyor…", "Loading…").into());
    if BUSY.get() == Some(false) {
        return AGAIN.set(Some(offset));
    }
    build(ui, true, move |ui| render(ui, offset));
}

/// Canlı sekmesi: en fazla 2 dakikada bir raporu arka planda yeniden kurar (önbellekli; yalnız değişen
/// döküm ayrıştırılır). Bitince `done` (bant metni) çağrılır.
pub fn poll_live(ui: &MainWindow, done: fn(&MainWindow)) {
    let now = unix_now();
    // Kurulum ~20–60 ms (2026-12-13 ölçümü); harcama kovası 10 dk olduğundan 2 dk yeterli
    if (now - LIVE_AT.get()).abs() < 120 {
        return;
    }
    LIVE_AT.set(now);
    build(ui, false, done);
}

/// `quotas`: Antigravity (RPC, yedekte `agy` süreci) ve Codex de okunsun; Canlı bandı ikisini de göstermez.
fn build(ui: &MainWindow, quotas: bool, then: impl FnOnce(&MainWindow) + Send + 'static) {
    if BUSY.get().is_some() {
        return;
    }
    BUSY.set(Some(quotas));
    let w = ui.as_weak();
    std::thread::spawn(move || {
        // ai.toml bozuksa tray zaten hata gösterir; rapor varsayılanla çıkar.
        let cfg = lowmon_ai::Config::load(&lowmon_ai::config_path()).unwrap_or_default();
        // Antigravity RPC rapora paralel (yerel sunucu yanıtsızsa süreler toplanmasın)
        let groups = quotas.then(|| {
            let r = cfg.refresh_sec;
            std::thread::spawn(move || lowmon_ai::antigravity::fetch_groups(r).ok())
        });
        let d = report::build(
            &lowmon_ai::report_paths(&cfg),
            cfg.report_sessions,
            unix_now(),
        );
        let q = groups.map(|g| {
            let codex =
                lowmon_ai::codex::state(&lowmon_ai::codex::home_dir().join("sessions"), unix_now());
            (g.join().ok().flatten(), codex)
        });
        let _ = w.upgrade_in_event_loop(move |ui| {
            BUSY.set(None);
            DATA.set(Some(d));
            if let Some((groups, codex)) = q {
                // Okunamadıysa son kota kalır (kartta kendi zamanı yazar)
                if let Some(g) = groups {
                    QUOTAS.set(g);
                }
                CODEX.set(codex);
            }
            COLORS.set(cfg.colors);
            then(&ui);
            if let Some(offset) = AGAIN.take() {
                refresh(&ui, offset);
            }
        });
    });
}

/// Canlı bandı: "Tüketim 12,3 K/dk · bugün 14,3 M" (tüm hesaplar, efektif token). Rapor yoksa "".
pub fn live_rate(now: i64, offset: i64) -> String {
    DATA.with_borrow(|d| {
        let Some(d) = d else { return String::new() };
        let spend = || d.sessions.iter().flat_map(|s| &s.spend);
        // Son ~10–20 dk: içinde bulunulan 10 dk kova + bir önceki
        let from = now
            - now.rem_euclid(lowmon_ai::breakdown::BUCKET_SEC)
            - lowmon_ai::breakdown::BUCKET_SEC;
        let recent: f64 = spend().filter(|b| b.at >= from).map(|b| b.effective).sum();
        let today = report::range_from(View::Today, now, offset);
        let total: f64 = spend().filter(|b| b.at >= today).map(|b| b.effective).sum();
        let t = |v: f64| format_tokens(v, lang());
        format!(
            "{} {}/{} · {} {}",
            tr("Tüketim", "Spend"),
            t(recent / ((now - from).max(60) as f64 / 60.0)),
            tr("dk", "min"),
            tr("bugün", "today"),
            t(total)
        )
    })
}

/// Limite kalan süre (s): `win` içindeki yüzde artışından doğrusal. Artış yok, veri
/// az ya da pencerede sıfırlanma varsa None. `live`: tray'in şu anki yüzdesi; örnekle uyuşmazsa
/// (başka hesap) tahmin yok.
fn eta(
    samples: &[report::Sample],
    pick: fn(&report::Sample) -> Option<f64>,
    live: f64,
    now: i64,
    win: i64,
) -> Option<i64> {
    let pts: Vec<(i64, f64)> = samples
        .iter()
        .filter(|s| s.ts >= now - win)
        .filter_map(|s| pick(s).map(|p| (s.ts, p)))
        .collect();
    let (&(t0, p0), &(t1, p1)) = (pts.first()?, pts.last()?);
    if t1 - t0 < win / 3 || p1 <= p0 || (p1 - live).abs() > 3.0 {
        return None;
    }
    if pts.windows(2).any(|w| w[1].1 < w[0].1 - 1.0) {
        return None;
    }
    let rate = (p1 - p0) / (t1 - t0) as f64;
    Some(((100.0 - live).max(0.0) / rate) as i64)
}

/// Bant satırı eki: " · ~1s20dk'da dolar" / " · sıfırlanmaya dek yeter"; tahmin yoksa "".
/// `session`: true = 5 sa penceresi (son 1 sa'e bakılır), false = hafta (son 24 sa).
pub fn eta_text(session: bool, pct: f64, resets_at: i64, now: i64) -> String {
    DATA.with_borrow(|d| {
        let Some(d) = d else { return String::new() };
        let (pick, win): (fn(&report::Sample) -> Option<f64>, i64) = if session {
            (|s| s.session_pct, 3600)
        } else {
            (|s| s.week_pct, 86_400)
        };
        match eta(&d.samples, pick, pct, now, win) {
            Some(e) if resets_at > 0 && now + e >= resets_at => {
                format!(" · {}", tr("sıfırlanmaya dek yeter", "lasts until reset"))
            }
            Some(e) => format!(
                " · ~{} {}",
                lowmon_ai::text::remaining(lang(), e),
                tr("sonra dolar", "to limit")
            ),
            None => String::new(),
        }
    })
}

/// "%47,7" / "47.7%"
fn pct1(share: f64) -> String {
    let v = format!("{:.1}", 100.0 * share);
    if lang() == Lang::En {
        format!("{v}%")
    } else {
        format!("%{}", v.replace('.', ","))
    }
}

/// Claude proje klasörü adı (yol, ayraçlar "-") → okunur ad: worktree'ler ana projeye katılır,
/// "...-Projects-" öncesi atılır. "E--Documents-Projects-agema--claude-worktrees-x" → "agema".
fn project_label(dir: &str) -> &str {
    let base = dir.split("--claude-worktrees-").next().unwrap_or(dir);
    // Claude masaüstünün kendi klasörleri (yan oturum notları vb.) tek satır
    if base.contains("-Claude-Data-") {
        return "Claude Desktop";
    }
    match base.rfind("-Projects-") {
        Some(i) => &base[i + "-Projects-".len()..],
        // Sürücü öneki ("C--") atılır
        None => base.split_once("--").map_or(base, |(_, rest)| rest),
    }
}

/// "claude-opus-4-5-20251101" → "opus-4-5"
fn model_name(m: &str) -> &str {
    let m = m.strip_prefix("claude-").unwrap_or(m);
    match m.rsplit_once('-') {
        Some((head, date)) if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => m,
    }
}

/// Model başına toplam, büyükten küçüğe.
fn by_model<'a>(spend: impl Iterator<Item = &'a Spend>) -> Vec<(String, f64)> {
    let mut by: Vec<(String, f64)> = Vec::new();
    for b in spend {
        let name = model_name(&b.model);
        match by.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) => *v += b.effective,
            None => by.push((name.to_string(), b.effective)),
        }
    }
    by.sort_by(|a, b| b.1.total_cmp(&a.1));
    by
}

/// Üst kartlar: bugün / bu hafta / son 1 sa hızı (tüm projeler, efektif token).
fn stats(ui: &MainWindow, d: &Data, offset: i64) {
    let spend: Vec<&Spend> = d.sessions.iter().flat_map(|s| &s.spend).collect();
    let sum = |from: i64| {
        spend
            .iter()
            .filter(|b| b.at >= from)
            .map(|b| b.effective)
            .sum::<f64>()
    };
    let lead = |from: i64| {
        by_model(spend.iter().copied().filter(|b| b.at >= from))
            .first()
            .map(|(m, _)| format!("{} {m}", tr("En çok:", "Top:")))
            .unwrap_or_default()
    };
    let today = report::range_from(View::Today, d.now, offset);
    let week = d.now - 7 * 86_400;
    // 10 dk kovalar: içinde bulunulan + önceki 6 ≈ son 1 sa
    let hour = sum(d.now - d.now.rem_euclid(lowmon_ai::breakdown::BUCKET_SEC) - 3600);
    let t = |v: f64| format_tokens(v, lang());
    let stats = vec![
        AiStat {
            label: tr("Bugün", "Today").into(),
            value: t(sum(today)).into(),
            note: lead(today).into(),
        },
        AiStat {
            label: tr("Bu hafta", "This week").into(),
            value: t(sum(week)).into(),
            note: lead(week).into(),
        },
        AiStat {
            label: tr("Hız (son 1 sa)", "Rate (last 1 h)").into(),
            value: format!("{}/{}", t(hour / 60.0), tr("dk", "min")).into(),
            note: format!("{} {}", t(hour), tr("token / sa", "tokens / h")).into(),
        },
    ];
    ui.global::<Ai>()
        .set_stats(ModelRc::new(VecModel::from(stats)));
}

/// 1·2·5×10^k yukarı yuvarlar (ölçek etiketi düzgün).
fn nice(v: f64) -> f64 {
    let p = 10f64.powf(v.max(1.0).log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * p)
        .find(|x| *x >= v)
        .unwrap_or(10.0 * p)
}

/// Token grafiği (yuva `AI_SLOT`): yığılmış sütun; en çok kullanılan 2 model seri 0–1, kalanı seri 2.
/// Son oturum 10 dk, Bugün 1 sa, Hafta 1 gün (yerel) sütun. Dönüş: lejant (seri sırasıyla).
fn chart(
    ui: &MainWindow,
    spend: &[&Spend],
    view: View,
    from: i64,
    to: i64,
    offset: i64,
) -> Vec<String> {
    let step = match view {
        View::LastSession => lowmon_ai::breakdown::BUCKET_SEC,
        View::Today => 3600,
        View::Week => 86_400,
    };
    let start = if step == 86_400 {
        (from + offset).div_euclid(step) * step - offset
    } else {
        from - from.rem_euclid(step)
    };
    let n = (to - start).div_euclid(step) as usize + 1;
    let inside: Vec<&Spend> = spend
        .iter()
        .copied()
        .filter(|b| b.at >= start && b.at < to)
        .collect();
    let order = by_model(inside.iter().copied());
    let series = |m: &str| order.iter().position(|(n, _)| n == m).unwrap_or(2).min(2);
    let mut cols: Vec<Vec<(String, f64)>> = vec![Vec::new(); n];
    for b in &inside {
        let Some(c) = cols.get_mut(((b.at - start) / step) as usize) else {
            continue;
        };
        let name = model_name(&b.model);
        match c.iter_mut().find(|(m, _)| m == name) {
            Some((_, v)) => *v += b.effective,
            None => c.push((name.to_string(), b.effective)),
        }
    }
    let peak = cols
        .iter()
        .map(|c| c.iter().map(|(_, v)| v).sum::<f64>())
        .fold(0.0, f64::max);
    let scale = nice(peak);
    let w = 1.0 / n as f32;
    let mut bars = Vec::new();
    for (i, c) in cols.iter_mut().enumerate() {
        c.sort_by_key(|(m, _)| series(m));
        let mut y = 0.0f32;
        for (m, v) in c.iter() {
            let h = (v / scale) as f32;
            // Sütunlar arası %20 boşluk
            bars.push((
                (i as f32 + 0.1) * w,
                (i as f32 + 0.9) * w,
                y,
                y + h,
                series(m),
            ));
            y += h;
        }
    }
    BARS.set(
        cols.into_iter()
            .enumerate()
            .map(|(i, c)| (start + i as i64 * step, step, c))
            .collect(),
    );
    CHARTS.with_borrow_mut(|(slots, _)| {
        slots[AI_SLOT].lines.clear();
        slots[AI_SLOT].bars = bars;
    });
    ui.global::<Ai>().set_scale(
        if peak > 0.0 {
            format_tokens(scale, lang())
        } else {
            String::new()
        }
        .into(),
    );
    render_slot(ui, AI_SLOT);
    let mut legend: Vec<String> = order.iter().take(2).map(|(m, _)| m.clone()).collect();
    if order.len() > 2 {
        legend.push(tr("diğer", "other").into());
    }
    legend
}

/// Hesap çipleri (ADR-0059): "Tüm Claude hesapları" açık ve ≥ 2 hesabın oturumu varsa. Seçili hesap
/// varsa yalnız onun oturumlarıyla veri kopyası döner. Eşlemesi olmayan (eski) oturumlar "bilinmiyor".
fn by_account(ui: &MainWindow, d: &Data) -> Option<Data> {
    let g = ui.global::<Ai>();
    let cfg = lowmon_ai::Config::load(&lowmon_ai::config_path());
    let on = cfg.as_ref().is_ok_and(|c| c.all_accounts);
    let map = if on {
        lowmon_ai::session_accounts()
    } else {
        Default::default()
    };
    let cfg = cfg.unwrap_or_default();
    let label = |s: &Session| map.get(&s.session_id).map_or("?", String::as_str);
    let mut names: Vec<&str> = d.sessions.iter().map(label).collect();
    names.sort_unstable();
    names.dedup();
    if names.len() < 2 {
        names.clear();
    }
    let sel = g.get_account().to_string();
    let sel = if names.contains(&sel.as_str()) {
        sel
    } else {
        g.set_account("".into());
        String::new()
    };
    // Bilinmeyen ("?") en sonda
    names.sort_by_key(|&n| n == "?");
    g.set_accounts(ModelRc::new(VecModel::from(
        names
            .iter()
            .map(|&n| AcctChip {
                label: n.into(),
                name: cfg.account_name(n).into(),
            })
            .collect::<Vec<_>>(),
    )));
    (!sel.is_empty()).then(|| Data {
        sessions: d
            .sessions
            .iter()
            .filter(|s| label(s) == sel)
            .cloned()
            .collect(),
        ..d.clone()
    })
}

fn quota_row(
    name: &str,
    detail: &str,
    snap: &lowmon_ai::api::Snapshot,
    now: i64,
    colors: &lowmon_ai::usage::Colors,
) -> QuotaRow {
    use lowmon_ai::usage::{Level, levels};
    let lvl = |l: Level| match l {
        Level::Critical => 2,
        Level::Warn => 1,
        _ => 0,
    };
    let [s, w] = lowmon_ai::text::lines(snap, now, lang());
    let (l1, l2) = levels(snap, now, colors, false);
    let pct = snap
        .five_hour
        .map_or(0.0, |x| x.utilization)
        .max(snap.seven_day.map_or(0.0, |x| x.utilization));
    QuotaRow {
        name: name.into(),
        detail: detail.into(),
        session: s.into(),
        week: w.into(),
        fill: (pct / 100.0).clamp(0.0, 1.0) as f32,
        level: lvl(l1).max(lvl(l2)),
    }
}

fn peak_stat(
    label: &str,
    qs: &[lowmon_ai::antigravity::QuotaGroup],
    pick: fn(&lowmon_ai::api::Snapshot) -> Option<lowmon_ai::api::Window>,
) -> AiStat {
    let best = qs
        .iter()
        .filter_map(|q| pick(&q.snapshot).map(|w| (w.utilization, q.name.as_str())))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    match best {
        Some((pct, name)) => AiStat {
            label: label.into(),
            value: lowmon_ai::text::pct(lang(), pct).into(),
            note: name.into(),
        },
        None => AiStat {
            label: label.into(),
            value: "—".into(),
            note: String::new().into(),
        },
    }
}

fn render_quotas(ui: &MainWindow, now: i64) {
    let g = ui.global::<Ai>();
    COLORS.with_borrow(|colors| {
        QUOTAS.with_borrow(|qs| {
            let rows: Vec<QuotaRow> = qs
                .iter()
                .map(|q| {
                    let detail = if q.name.to_ascii_lowercase().contains("gemini") {
                        tr("Gemini modelleri", "Gemini models")
                    } else {
                        tr(
                            "Antigravity içi Claude / GPT",
                            "Claude / GPT inside Antigravity",
                        )
                    };
                    quota_row(&q.name, detail, &q.snapshot, now, colors)
                })
                .collect();
            let src = qs.first().map(|q| match q.source {
                "agy" => ("agy CLI", tr("agy CLI", "agy CLI")),
                _ => (tr("Yerel RPC", "Local RPC"), tr("yerel RPC", "local RPC")),
            });
            let stats = vec![
                AiStat {
                    label: tr("Kaynak", "Source").into(),
                    value: src.map_or(tr("Kapalı", "Off"), |s| s.0).into(),
                    note: if qs.is_empty() {
                        tr(
                            "Antigravity / agy bekleniyor",
                            "Waiting for Antigravity / agy",
                        )
                        .into()
                    } else {
                        // Saklı değer olabilir (ADR-0077): yaşı yazılır
                        format!(
                            "{} {} · {} {}",
                            qs.len(),
                            tr("havuz", "pools"),
                            (now - qs[0].fetched_at).max(0) / 60,
                            tr("dk önce", "min ago")
                        )
                        .into()
                    },
                },
                peak_stat(tr("En yüksek (S)", "Peak (5 h)"), qs, |s| s.five_hour),
                peak_stat(tr("En yüksek (W)", "Peak (Week)"), qs, |s| s.seven_day),
            ];
            g.set_ag_note(src.map_or("", |s| s.1).into());
            g.set_ag_stats(ModelRc::new(VecModel::from(stats)));
            g.set_antigravity(ModelRc::new(VecModel::from(rows)));
        });

        CODEX.with_borrow(|st| {
            let (rows, status) = match &st.snapshot {
                Some(snap) => {
                    let row = quota_row("Codex", "rollout-*.jsonl", snap, now, colors);
                    let status = if st.active {
                        tr("Etkin", "Active").into()
                    } else {
                        format!(
                            "{} · {} {}",
                            tr("Boşta", "Idle"),
                            (now - st.fetched_at).max(0) / 60,
                            tr("dk önce", "min ago")
                        )
                    };
                    (vec![row], status)
                }
                None => (Vec::new(), tr("Veri yok", "No data").into()),
            };
            g.set_codex_status(status.into());
            g.set_codex(ModelRc::new(VecModel::from(rows)));
        });
    });
}

fn render(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Ai>();
    DATA.with_borrow(|d| {
        let Some(d) = d else { return };
        render_quotas(ui, d.now);
        let filtered;
        let d = match by_account(ui, d) {
            Some(f) => {
                filtered = f;
                &filtered
            }
            None => d,
        };
        let view = [View::LastSession, View::Today, View::Week][g.get_view().clamp(0, 2) as usize];
        let from = report::range_from(view, d.now, offset);
        let to = d.now.max(from + 60);
        RANGE.set((from, to));
        stats(ui, d, offset);

        let in_view = report::sessions_in(&d.sessions, view, from);
        // Projeler: görünümdeki tüm oturumlar; seçili proje diğer kartları süzer
        let all = report::merge(&in_view);
        let mut projects: Vec<(&str, Vec<&Session>)> = Vec::new();
        for s in &in_view {
            let p = project_label(&s.project);
            match projects.iter_mut().find(|(q, _)| *q == p) {
                Some((_, v)) => v.push(s),
                None => projects.push((p, vec![s])),
            }
        }
        let mut projects: Vec<(&str, Session, usize)> = projects
            .into_iter()
            .map(|(p, v)| (p, report::merge(&v), v.len()))
            .collect();
        projects.sort_by(|a, b| b.1.total_effective.total_cmp(&a.1.total_effective));
        let mut sel = g.get_project().to_string();
        if !sel.is_empty() && !projects.iter().any(|(p, ..)| *p == sel) {
            sel.clear(); // görünüm değişti, proje bu aralıkta yok
            g.set_project("".into());
        }
        let top_p = projects
            .first()
            .map_or(1.0, |p| p.1.total_effective)
            .max(1.0);
        let proj_rows: Vec<ProjRow> = projects
            .iter()
            .map(|(p, s, n)| ProjRow {
                name: if p.is_empty() { "—" } else { p }.into(),
                sessions: n.to_string().into(),
                requests: s.request_count.to_string().into(),
                tokens: format_tokens(s.total_effective, lang()).into(),
                pct: pct1(if all.total_effective > 0.0 {
                    s.total_effective / all.total_effective
                } else {
                    0.0
                })
                .into(),
                fill: (s.total_effective / top_p) as f32,
                selected: *p == sel,
            })
            .collect();

        let sessions: Vec<&Session> = in_view
            .iter()
            .copied()
            .filter(|s| sel.is_empty() || project_label(&s.project) == sel)
            .collect();
        let total = report::merge(&sessions);
        // Grafik: seçili projenin (yoksa tümünün) kovaları, oturum bitişine değil kova zamanına göre
        let spend: Vec<&Spend> = d
            .sessions
            .iter()
            .filter(|s| sel.is_empty() || project_label(&s.project) == sel)
            .flat_map(|s| &s.spend)
            .collect();
        let legend: Vec<slint::SharedString> = chart(ui, &spend, view, from, to, offset)
            .into_iter()
            .map(Into::into)
            .collect();
        g.set_legend(ModelRc::new(VecModel::from(legend)));

        let top_g = total.groups.first().map_or(1.0, |g| g.effective);
        let mut groups: Vec<GroupRow> = total
            .groups
            .iter()
            .filter(|g| g.effective > 0.0)
            .map(|g| GroupRow {
                name: group_label(lang(), &g.name).into(),
                pct: pct1(g.share).into(),
                tokens: format_tokens(g.effective, lang()).into(),
                fill: (g.effective / top_g) as f32,
                active: true,
            })
            .collect();
        // İlk 8 + "Diğer (N)": uzun bağlayıcı listesi sayfayı uzatmasın
        const GROUPS_SHOWN: usize = 8;
        if groups.len() > GROUPS_SHOWN {
            let rest = &total.groups[GROUPS_SHOWN..];
            let (eff, share) = rest
                .iter()
                .fold((0.0, 0.0), |(e, s), g| (e + g.effective, s + g.share));
            groups.truncate(GROUPS_SHOWN);
            groups.push(GroupRow {
                name: format!("{} ({})", tr("Diğer", "Other"), rest.len()).into(),
                pct: pct1(share).into(),
                tokens: format_tokens(eff, lang()).into(),
                fill: (eff / top_g) as f32,
                active: true,
            });
        }

        let raw: f64 = total.models.iter().map(|m| m.total()).sum();
        let top_m = total.models.first().map_or(1.0, |m| m.total()).max(1.0);
        let t = |v: f64| format_tokens(v, lang());
        let models: Vec<ModelRow> = total
            .models
            .iter()
            .map(|m| ModelRow {
                name: model_name(&m.model).into(),
                requests: format!("{} {}", m.requests, tr("istek", "req.")).into(),
                tokens: t(m.total()).into(),
                detail: format!(
                    "{} {} · {} {} · {} {} · {} {}",
                    tr("girdi", "in"),
                    t(m.input),
                    tr("önb. okuma", "cache read"),
                    t(m.cache_read),
                    tr("önb. yazma", "cache write"),
                    t(m.cache_write),
                    tr("çıktı", "out"),
                    t(m.output)
                )
                .into(),
                fill: (m.total() / top_m) as f32,
            })
            .collect();

        let rows: Vec<SessRow> = sessions
            .iter()
            .map(|s| SessRow {
                // "MM-DD HH:MM"
                end: s
                    .ended_at
                    .map_or("—".into(), |e| {
                        fmt_time(e as u64 * 1000, offset)[5..16].to_string()
                    })
                    .into(),
                project: match project_label(&s.project) {
                    "" => "—",
                    p => p,
                }
                .into(),
                requests: s.request_count.to_string().into(),
                tokens: format_tokens(s.total_effective, lang()).into(),
                top: s
                    .groups
                    .first()
                    .map_or("—".into(), |g| {
                        format!("{} {}", group_label(lang(), &g.name), pct1(g.share))
                    })
                    .into(),
            })
            .collect();

        g.set_total(
            if raw > 0.0 {
                format!("{} {} token", tr("Toplam", "Total"), t(raw))
            } else {
                String::new()
            }
            .into(),
        );
        g.set_sub(
            format!(
                "{} {} · {} {} · {} {}",
                sessions.len(),
                tr("oturum", "sessions"),
                total.request_count,
                tr("istek", "requests"),
                tr("efektif", "effective"),
                format_tokens(total.total_effective, lang())
            )
            .into(),
        );
        g.set_status(
            if in_view.is_empty() && d.samples.is_empty() {
                tr("Veri yok", "No data")
            } else {
                ""
            }
            .into(),
        );
        g.set_models(ModelRc::new(VecModel::from(models)));
        g.set_groups(ModelRc::new(VecModel::from(groups)));
        g.set_projects(ModelRc::new(VecModel::from(proj_rows)));
        g.set_sessions(ModelRc::new(VecModel::from(rows)));
    });
}

/// Grafik hover kutucuğu: imleçteki sütunun zamanı + model başına token.
pub fn hover_text(frac: f32, offset: i64) -> String {
    BARS.with_borrow(|bars| {
        let n = bars.len();
        if n == 0 {
            return String::new();
        }
        let (at, step, parts) = &bars[((frac.clamp(0.0, 1.0) * n as f32) as usize).min(n - 1)];
        let t = |s: i64| fmt_time(s as u64 * 1000, offset);
        let when = if *step >= 86_400 {
            t(*at)[5..10].to_string()
        } else {
            format!("{}–{}", &t(*at)[5..16], &t(at + step)[11..16])
        };
        let body: Vec<String> = parts
            .iter()
            .map(|(m, v)| format!("{m} {}", format_tokens(*v, lang())))
            .collect();
        format!(
            "{when}\n{}",
            if body.is_empty() {
                "—".into()
            } else {
                body.join("  ")
            }
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eta_linear() {
        let s = |ts: i64, p: f64| report::Sample {
            ts,
            session_pct: Some(p),
            week_pct: None,
        };
        let pick: fn(&report::Sample) -> Option<f64> = |s| s.session_pct;
        // 60 dk'da %10 → %40: kalan %60 = 120 dk
        let v = [s(0, 10.0), s(1800, 25.0), s(3600, 40.0)];
        assert_eq!(eta(&v, pick, 40.0, 3600, 3600), Some(7200));
        // sıfırlanma, artış yok, başka hesabın yüzdesi
        assert_eq!(
            eta(&[s(0, 80.0), s(3600, 5.0)], pick, 5.0, 3600, 3600),
            None
        );
        assert_eq!(
            eta(&[s(0, 10.0), s(3600, 10.0)], pick, 10.0, 3600, 3600),
            None
        );
        assert_eq!(eta(&v, pick, 70.0, 3600, 3600), None);
    }

    #[test]
    fn names() {
        assert_eq!(model_name("claude-opus-4-5-20251101"), "opus-4-5");
        assert_eq!(model_name("claude-fable-5-2"), "fable-5-2");
        assert_eq!(model_name("gpt-x"), "gpt-x");
        assert_eq!(
            project_label("E--Documents-Projects-software-lowmonitor"),
            "software-lowmonitor"
        );
        assert_eq!(
            project_label("E--Documents-Projects-agema--claude-worktrees-fix-x"),
            "agema"
        );
        assert_eq!(project_label("C--Users-x-notes"), "Users-x-notes");
        assert_eq!(
            project_label("C--Users-x-AppData-Local-Claude-Data-claude-ab-notes"),
            "Claude Desktop"
        );
        assert_eq!(project_label("Widget (bulut)"), "Widget (bulut)");
        assert_eq!(nice(0.0), 1.0);
        assert_eq!(nice(1_234.0), 2_000.0);
        assert_eq!(nice(5_000_000.0), 5_000_000.0);
    }
}
