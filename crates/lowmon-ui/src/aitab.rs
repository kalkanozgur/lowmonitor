//! AI panosu (ADR-0032 Faz 5, ADR-0054, ADR-0084): kotalar, sağlayıcılar arası token defteri (`lowmon_ai::ledger`)
//! üzerinden harcama grafiği, proje / model sıralaması, ısı haritası ve oturumlar. Dosyalar arka iş parçacığında
//! okunur; süzgeç değişimi yalnız yeniden çizer.
use crate::{
    AI_SLOT, AcctChip, Ai, AiStat, CHARTS, GroupRow, LegendItem, MainWindow, QuotaCard, RankRow,
    SessRow, fmt_time, render_slot, unix_now,
};
use lowmon_ai::breakdown::{Session, group_label};
use lowmon_ai::ledger::{self, PROVIDERS, Provider, Use};
use lowmon_ai::report::{self, Data, View, format_tokens};
use lowmon_ai::text::{Lang, lang, tr};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::{Cell, RefCell};

/// Sütun: başlangıç (Unix s), genişlik (s), seri başına efektif token.
type Column = (i64, i64, Vec<(&'static str, f64)>);

/// Panonun taradığı en çok Claude dökümü (30 gün + önceki dönem); önbellekli.
const SESSIONS: usize = 400;
const DAY: i64 = 86_400;

thread_local! {
    static DATA: RefCell<Option<Data>> = const { RefCell::new(None) };
    /// Claude dışındaki sağlayıcıların satırları
    static OTHERS: RefCell<Vec<Use>> = const { RefCell::new(Vec::new()) };
    static QUOTAS: RefCell<Vec<lowmon_ai::antigravity::QuotaGroup>> = const { RefCell::new(Vec::new()) };
    static CODEX: RefCell<lowmon_ai::State> = RefCell::new(lowmon_ai::State::default());
    static COLORS: RefCell<lowmon_ai::usage::Colors> = RefCell::new(Default::default());
    /// Son çizilen sütunlar; hover bunu kullanır.
    static BARS: RefCell<Vec<Column>> = const { RefCell::new(Vec::new()) };
    /// Süren kurulum: `Some(kotalar dahil mi)`
    static BUSY: Cell<Option<bool>> = const { Cell::new(None) };
    /// Kotasız kurulum sürerken istenen yenileme (yerel saat farkı); bitince çalışır
    static AGAIN: Cell<Option<i64>> = const { Cell::new(None) };
    /// Canlı bandı için son rapor kurulumu (Unix s)
    static LIVE_AT: Cell<i64> = const { Cell::new(0) };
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

/// `quotas`: kotalar ve Claude dışı token satırları da okunsun; Canlı bandı ikisini de göstermez.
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
            cfg.report_sessions.max(SESSIONS),
            unix_now(),
        );
        let others = quotas.then(|| {
            std::env::var_os("USERPROFILE")
                .map(|h| ledger::others(h.as_ref(), unix_now() - 60 * DAY))
                .unwrap_or_default()
        });
        let q = groups.map(|g| {
            let codex =
                lowmon_ai::codex::state(&lowmon_ai::codex::home_dir().join("sessions"), unix_now());
            (g.join().ok().flatten(), codex)
        });
        let _ = w.upgrade_in_event_loop(move |ui| {
            BUSY.set(None);
            DATA.set(Some(d));
            if let Some(o) = others {
                OTHERS.set(o);
            }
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

/// 1·2·5×10^k yukarı yuvarlar (ölçek etiketi düzgün).
fn nice(v: f64) -> f64 {
    let p = 10f64.powf(v.max(1.0).log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * p)
        .find(|x| *x >= v)
        .unwrap_or(10.0 * p)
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

/// Claude proje etiketi klasör adından gelir ("software-lowmonitor"; ayraç kaybı): diğer sağlayıcıların
/// bildiği bir adla bitiyorsa o ad kullanılır.
fn unify<'a>(label: &'a str, known: &'a [String]) -> &'a str {
    known
        .iter()
        .filter(|k| {
            label == k.as_str()
                || label
                    .strip_suffix(k.as_str())
                    .is_some_and(|head| head.ends_with('-'))
        })
        .max_by_key(|k| k.len())
        .map_or(label, String::as_str)
}

/// Pencere: (başlangıç, sütun genişliği s, sütun sayısı); sütunlar yerel saate hizalı.
fn window(range: i32, now: i64, offset: i64) -> (i64, i64, i64) {
    let (step, n) = match range {
        0 => (3600, 24),
        1 => (4 * 3600, 42),
        _ => (DAY, 30),
    };
    let end = ((now + offset).div_euclid(step) + 1) * step - offset;
    (end - step * n, step, n)
}

/// Ada göre toplam (sağlayıcı başına efektif + ham sayaç), büyükten küçüğe.
struct Rank {
    name: String,
    by: [f64; 4],
    raw: [f64; 4],
}

impl Rank {
    fn total(&self) -> f64 {
        self.by.iter().sum()
    }
}

fn rank<'a>(rows: impl Iterator<Item = &'a Use>, key: fn(&Use) -> &str) -> Vec<Rank> {
    let mut out: Vec<Rank> = Vec::new();
    for u in rows {
        let name = key(u);
        let i = out.iter().position(|r| r.name == name).unwrap_or_else(|| {
            out.push(Rank {
                name: name.to_string(),
                by: [0.0; 4],
                raw: [0.0; 4],
            });
            out.len() - 1
        });
        out[i].by[u.provider as usize] += u.effective();
        for (r, v) in out[i]
            .raw
            .iter_mut()
            .zip([u.input, u.cache_write, u.output, u.cache_read])
        {
            *r += v;
        }
    }
    out.sort_by(|a, b| b.total().total_cmp(&a.total()));
    out
}

fn type_names() -> [&'static str; 4] {
    [
        tr("girdi", "input"),
        tr("önb. yazma", "cache write"),
        tr("çıktı", "output"),
        tr("önb. okuma", "cache read"),
    ]
}

/// Token türü başına efektif (ağırlıklı) pay; sıra `type_names`.
fn by_type(u: &Use) -> [f64; 4] {
    let only = |input, cache_write, output, cache_read| {
        Use {
            input,
            cache_write,
            output,
            cache_read,
            ..Default::default()
        }
        .effective()
    };
    [
        only(u.input, 0.0, 0.0, 0.0),
        only(0.0, u.cache_write, 0.0, 0.0),
        only(0.0, 0.0, u.output, 0.0),
        only(0.0, 0.0, 0.0, u.cache_read),
    ]
}

/// Yığılmış sütun: tüm sağlayıcılar seçiliyken sağlayıcıya, tek sağlayıcıda token türüne göre.
fn chart(ui: &MainWindow, rows: &[&Use], by_provider: bool, start: i64, step: i64, n: i64) {
    let names: [&'static str; 4] = if by_provider {
        PROVIDERS.map(Provider::name)
    } else {
        type_names()
    };
    let mut cols = vec![[0.0f64; 4]; n as usize];
    for u in rows {
        let Some(c) = cols.get_mut((u.at - start).div_euclid(step) as usize) else {
            continue;
        };
        if by_provider {
            c[u.provider as usize] += u.effective();
        } else {
            for (a, b) in c.iter_mut().zip(by_type(u)) {
                *a += b;
            }
        }
    }
    let peak = cols.iter().map(|c| c.iter().sum()).fold(0.0, f64::max);
    let scale = nice(peak);
    let w = 1.0 / n as f32;
    let mut bars = Vec::new();
    for (i, c) in cols.iter().enumerate() {
        let mut y = 0.0f32;
        for (s, v) in c.iter().enumerate().filter(|(_, v)| **v > 0.0) {
            let h = (v / scale) as f32;
            bars.push(((i as f32 + 0.12) * w, (i as f32 + 0.88) * w, y, y + h, s));
            y += h;
        }
    }
    let legend: Vec<LegendItem> = (0..4)
        .filter(|&s| cols.iter().any(|c| c[s] > 0.0))
        .map(|s| LegendItem {
            name: names[s].into(),
            color: s as i32,
        })
        .collect();
    BARS.set(
        cols.iter()
            .enumerate()
            .map(|(i, c)| {
                let parts = (0..4)
                    .filter(|&s| c[s] > 0.0)
                    .map(|s| (names[s], c[s]))
                    .collect();
                (start + i as i64 * step, step, parts)
            })
            .collect(),
    );
    CHARTS.with_borrow_mut(|(slots, _)| {
        slots[AI_SLOT].lines.clear();
        slots[AI_SLOT].bars = bars;
    });
    let g = ui.global::<Ai>();
    g.set_legend(ModelRc::new(VecModel::from(legend)));
    g.set_scale(
        if peak > 0.0 {
            format_tokens(scale, lang())
        } else {
            String::new()
        }
        .into(),
    );
    render_slot(ui, AI_SLOT);
}

fn level(snap: &lowmon_ai::api::Snapshot, now: i64, colors: &lowmon_ai::usage::Colors) -> [i32; 2] {
    use lowmon_ai::usage::{Level, levels};
    let (a, b) = levels(snap, now, colors, false);
    [a, b].map(|l| match l {
        Level::Critical => 2,
        Level::Warn => 1,
        _ => 0,
    })
}

fn quota_card(
    name: &str,
    color: Provider,
    snap: &lowmon_ai::api::Snapshot,
    now: i64,
    colors: &lowmon_ai::usage::Colors,
    note: String,
) -> QuotaCard {
    let [s_level, w_level] = level(snap, now, colors);
    let pct =
        |w: Option<lowmon_ai::api::Window>| w.map_or(-1.0, |w| (w.utilization / 100.0) as f32);
    let text = |w: Option<lowmon_ai::api::Window>| {
        w.map_or(String::new(), |w| {
            lowmon_ai::text::pct(lang(), w.utilization)
        })
    };
    // En yakın sıfırlanma (kısa pencere önce)
    let reset = [snap.five_hour, snap.seven_day]
        .into_iter()
        .flatten()
        .find_map(|w| w.resets_at.filter(|&at| at > now))
        .map(|at| format!("{} {}", tr("sıfırlanma", "resets in"), left(at - now)));
    QuotaCard {
        name: name.into(),
        color: color as i32,
        s_pct: pct(snap.five_hour),
        s_text: text(snap.five_hour).into(),
        s_level,
        w_pct: pct(snap.seven_day),
        w_text: text(snap.seven_day).into(),
        w_level,
        note: [reset.unwrap_or_default(), note]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
            .into(),
    }
}

fn age(at: i64, now: i64) -> String {
    format!("{} {}", (now - at).max(0) / 60, tr("dk önce", "min ago"))
}

/// Canlı olaylarla gelen Claude kotası değişince kart yenilenir.
pub fn refresh_quotas(ui: &MainWindow) {
    DATA.with_borrow(|d| {
        if let Some(d) = d {
            render_quotas(ui, unix_now().max(d.now), &d.samples);
        }
    });
}

/// Claude: tray'in canlı değeri (deck olayı), yoksa son CSV örneği.
fn claude_card(now: i64, samples: &[report::Sample]) -> Option<QuotaCard> {
    let live = crate::LAST_AI.with_borrow(|a| {
        a.as_ref().map(|a| {
            let w = |w: &Option<lowdeck_proto::AiWindow>| {
                w.map(|w| {
                    (
                        w.pct as f64 / 10.0,
                        w.resets_at as i64,
                        i32::from(w.level.min(2)),
                    )
                })
            };
            (w(&a.session), w(&a.week), a.fetched_at as i64)
        })
    });
    let (session, week, at) = live.or_else(|| {
        samples.last().map(|s| {
            let w = |p: Option<f64>| {
                p.map(|p| {
                    let level = if p >= 90.0 {
                        2
                    } else if p >= 75.0 {
                        1
                    } else {
                        0
                    };
                    (p, 0, level)
                })
            };
            (w(s.session_pct), w(s.week_pct), s.ts)
        })
    })?;
    let pct = |w: Option<(f64, i64, i32)>| w.map_or(-1.0, |w| (w.0 / 100.0) as f32);
    let text =
        |w: Option<(f64, i64, i32)>| w.map_or(String::new(), |w| lowmon_ai::text::pct(lang(), w.0));
    let full = session.and_then(|w| {
        eta(samples, |s| s.session_pct, w.0, now, 3600).map(|sec| {
            format!(
                "{} {} {} {} {}",
                tr("dolar:", "full in"),
                sec / 3600,
                tr("sa", "h"),
                sec % 3600 / 60,
                tr("dk", "min")
            )
        })
    });
    let reset = session
        .filter(|w| w.1 > now)
        .map(|w| format!("{} {}", tr("sıfırlanma", "resets in"), left(w.1 - now)));
    Some(QuotaCard {
        name: "Claude".into(),
        color: Provider::Claude as i32,
        s_pct: pct(session),
        s_text: text(session).into(),
        s_level: session.map_or(0, |w| w.2),
        w_pct: pct(week),
        w_text: text(week).into(),
        w_level: week.map_or(0, |w| w.2),
        note: [full.or(reset).unwrap_or_default(), age(at, now)]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
            .into(),
    })
}

/// Kalan süre: "4 g 13 sa" / "15 sa 20 dk".
fn left(sec: i64) -> String {
    let m = sec / 60;
    if m >= 1440 {
        format!(
            "{} {} {} {}",
            m / 1440,
            tr("g", "d"),
            m % 1440 / 60,
            tr("sa", "h")
        )
    } else {
        format!(
            "{} {} {} {}",
            m / 60,
            tr("sa", "h"),
            m % 60,
            tr("dk", "min")
        )
    }
}

fn render_quotas(ui: &MainWindow, now: i64, samples: &[report::Sample]) {
    let mut cards: Vec<QuotaCard> = claude_card(now, samples).into_iter().collect();
    COLORS.with_borrow(|colors| {
        CODEX.with_borrow(|st| {
            if let Some(snap) = &st.snapshot {
                let note = if st.active {
                    tr("etkin", "active").into()
                } else {
                    age(st.fetched_at, now)
                };
                cards.push(quota_card(
                    "Codex",
                    Provider::Codex,
                    snap,
                    now,
                    colors,
                    note,
                ));
            }
        });
        QUOTAS.with_borrow(|qs| {
            for q in qs {
                cards.push(quota_card(
                    &q.name,
                    Provider::Antigravity,
                    &q.snapshot,
                    now,
                    colors,
                    age(q.fetched_at, now),
                ));
            }
        });
    });
    ui.global::<Ai>()
        .set_quotas(ModelRc::new(VecModel::from(cards)));
}

fn render(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Ai>();
    DATA.with_borrow(|d| {
        let Some(d) = d else { return };
        render_quotas(ui, d.now, &d.samples);
        let filtered;
        let d = match by_account(ui, d) {
            // Hesap süzgeci yalnız Claude görünümünde
            Some(f) if g.get_provider() == 1 => {
                filtered = f;
                &filtered
            }
            _ => d,
        };
        let only = PROVIDERS.get((g.get_provider() - 1) as usize).copied();
        let mut rows = OTHERS.with_borrow(|o| o.clone());
        let mut known: Vec<String> = rows.iter().map(|u| u.project.clone()).collect();
        known.sort_unstable();
        known.dedup();
        known.retain(|k| !k.is_empty());
        rows.extend(
            ledger::claude(&d.sessions, d.now - 60 * DAY, project_label)
                .into_iter()
                .map(|mut u| {
                    u.project = unify(&u.project, &known).to_string();
                    u
                }),
        );
        rows.retain(|u| only.is_none_or(|p| u.provider == p));
        for u in &mut rows {
            if u.project.is_empty() {
                u.project = "—".into();
            }
            u.model = model_name(&u.model).to_string();
        }

        let range = g.get_range().clamp(0, 2);
        let (start, step, n) = window(range, d.now, offset);
        let len = step * n;
        let in_range: Vec<&Use> = rows.iter().filter(|u| u.at >= start).collect();
        let projects = rank(in_range.iter().copied(), |u| &u.project);
        let mut sel = g.get_project().to_string();
        if !sel.is_empty() && !projects.iter().any(|p| p.name == sel) {
            sel.clear(); // aralıkta yok
            g.set_project("".into());
        }
        let chosen = |u: &&Use| sel.is_empty() || u.project == sel;
        let shown: Vec<&Use> = in_range.iter().copied().filter(chosen).collect();
        let previous: f64 = rows
            .iter()
            .filter(|u| u.at >= start - len && u.at < start)
            .filter(chosen)
            .map(Use::effective)
            .sum();
        let t = |v: f64| format_tokens(v, lang());

        let effective: f64 = shown.iter().map(|u| u.effective()).sum();
        let output: f64 = shown.iter().map(|u| u.output).sum();
        let cached: f64 = shown.iter().map(|u| u.cache_read).sum();
        let prompt: f64 = shown
            .iter()
            .map(|u| u.input + u.cache_read + u.cache_write)
            .sum();
        let hour: f64 = rows
            .iter()
            .filter(|u| u.at >= d.now - 3600)
            .filter(chosen)
            .map(Use::effective)
            .sum();
        let delta = if previous > 0.0 {
            format!(
                "{:+.0}% {}",
                100.0 * (effective - previous) / previous,
                tr("önceki döneme göre", "vs previous")
            )
        } else {
            String::new()
        };
        let stat = |label: &str, value: String, note: String| AiStat {
            label: label.into(),
            value: value.into(),
            note: note.into(),
        };
        let stats = vec![
            stat(tr("Efektif token", "Effective tokens"), t(effective), delta),
            stat(
                tr("Çıktı", "Output"),
                t(output),
                format!("{} {}", tr("toplam girdi", "prompt"), t(prompt)),
            ),
            stat(
                tr("Önbellekten", "From cache"),
                if prompt > 0.0 {
                    pct1(cached / prompt)
                } else {
                    "—".into()
                },
                tr("girdinin payı", "share of prompt").into(),
            ),
            stat(
                tr("Son 1 saat", "Last hour"),
                t(hour),
                format!("{}/{}", t(hour / 60.0), tr("dk", "min")),
            ),
        ];
        g.set_stats(ModelRc::new(VecModel::from(stats)));

        chart(ui, &shown, only.is_none(), start, step, n);
        g.set_bin(
            [
                tr("saatlik", "hourly"),
                tr("4 saatlik", "4-hour"),
                tr("günlük", "daily"),
            ][range as usize]
                .into(),
        );

        let ranked = |list: &[Rank], limit: usize, sel: &str| -> Vec<RankRow> {
            let top = list.first().map_or(1.0, Rank::total).max(1.0);
            list.iter()
                .take(limit)
                .map(|r| RankRow {
                    name: r.name.as_str().into(),
                    value: t(r.total()).into(),
                    note: type_names()
                        .iter()
                        .zip(r.raw)
                        .filter(|(_, v)| *v > 0.0)
                        .map(|(n, v)| format!("{n} {}", t(v)))
                        .collect::<Vec<_>>()
                        .join(" · ")
                        .into(),
                    parts: ModelRc::new(VecModel::from(r.by.map(|v| (v / top) as f32).to_vec())),
                    selected: r.name == sel,
                })
                .collect()
        };
        g.set_projects(ModelRc::new(VecModel::from(ranked(&projects, 10, &sel))));
        let models = rank(shown.iter().copied(), |u| &u.model);
        g.set_models(ModelRc::new(VecModel::from(ranked(&models, 10, ""))));

        // Isı haritası: son 30 gün, yerel gün (Pzt = 0) × saat
        let mut heat = [0.0f64; 168];
        for u in rows
            .iter()
            .filter(|u| u.at >= d.now - 30 * DAY)
            .filter(chosen)
        {
            let local = u.at + offset;
            let day = (local.div_euclid(DAY) + 3).rem_euclid(7); // 1970-01-01 perşembe
            heat[(day * 24 + local.rem_euclid(DAY) / 3600) as usize] += u.effective();
        }
        let top = heat.iter().copied().fold(0.0, f64::max);
        let days = [
            tr("Pzt", "Mon"),
            tr("Sal", "Tue"),
            tr("Çar", "Wed"),
            tr("Per", "Thu"),
            tr("Cum", "Fri"),
            tr("Cmt", "Sat"),
            tr("Paz", "Sun"),
        ];
        let tips: Vec<slint::SharedString> = heat
            .iter()
            .enumerate()
            .map(|(i, v)| format!("{} {:02}:00 · {}", days[i / 24], i % 24, t(*v)).into())
            .collect();
        g.set_heat_tips(ModelRc::new(VecModel::from(tips)));
        g.set_heat(ModelRc::new(VecModel::from(
            // Karekök: tek uç saat diğerlerini silmesin
            heat.map(|v| {
                if top > 0.0 {
                    (v / top).sqrt() as f32
                } else {
                    0.0
                }
            })
            .to_vec(),
        )));

        // Oturumlar: en pahalı 12
        let mut sessions: Vec<(&Use, i64, f64)> = Vec::new();
        for u in &shown {
            match sessions
                .iter_mut()
                .find(|(s, ..)| s.provider == u.provider && s.session == u.session)
            {
                Some((_, end, eff)) => {
                    *end = (*end).max(u.at);
                    *eff += u.effective();
                }
                None => sessions.push((u, u.at, u.effective())),
            }
        }
        sessions.sort_by(|a, b| b.2.total_cmp(&a.2));
        let sessions: Vec<SessRow> = sessions
            .iter()
            .take(12)
            .map(|(u, end, eff)| SessRow {
                // "MM-DD HH:MM"
                end: fmt_time(*end as u64 * 1000, offset)[5..16].into(),
                project: u.project.as_str().into(),
                model: u.model.as_str().into(),
                color: u.provider as i32,
                tokens: t(*eff).into(),
            })
            .collect();
        g.set_sessions(ModelRc::new(VecModel::from(sessions)));

        // Claude araç grupları (oturum bütünü; bağlam dökümü yalnız Claude'da var)
        let groups = if only == Some(Provider::Claude) {
            let list: Vec<&Session> = report::sessions_in(&d.sessions, View::Week, start)
                .into_iter()
                .filter(|s| sel.is_empty() || unify(project_label(&s.project), &known) == sel)
                .collect();
            let total = report::merge(&list);
            let top = total.groups.first().map_or(1.0, |g| g.effective);
            total
                .groups
                .iter()
                .take(8)
                .map(|g| GroupRow {
                    name: group_label(lang(), &g.name).into(),
                    pct: pct1(g.share).into(),
                    tokens: t(g.effective).into(),
                    fill: (g.effective / top) as f32,
                    active: true,
                })
                .collect()
        } else {
            Vec::new()
        };
        g.set_groups(ModelRc::new(VecModel::from(groups)));
        g.set_status(
            if rows.is_empty() {
                tr("Veri yok", "No data")
            } else {
                ""
            }
            .into(),
        );
    });
}

/// Grafik hover kutucuğu: imleçteki sütunun zamanı + seri başına efektif token.
pub fn hover_text(frac: f32, offset: i64) -> String {
    BARS.with_borrow(|bars| {
        let n = bars.len();
        if n == 0 {
            return String::new();
        }
        let (at, step, parts) = &bars[((frac.clamp(0.0, 1.0) * n as f32) as usize).min(n - 1)];
        let t = |s: i64| fmt_time(s as u64 * 1000, offset);
        let when = if *step >= DAY {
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
                body.join("\n")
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
        let known = vec!["lowmonitor".to_string(), "monitor".to_string()];
        assert_eq!(unify("software-lowmonitor", &known), "lowmonitor");
        assert_eq!(unify("agema", &known), "agema");
        assert_eq!(window(1, 100_000, 0).1, 14_400);
        assert_eq!(nice(0.0), 1.0);
        assert_eq!(nice(1_234.0), 2_000.0);
        assert_eq!(nice(5_000_000.0), 5_000_000.0);
    }
}
