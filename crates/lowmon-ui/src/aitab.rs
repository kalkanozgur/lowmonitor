//! AI panosu (ADR-0032 Faz 5, ADR-0054, ADR-0084): kotalar, sağlayıcılar arası token defteri (`lowmon_ai::ledger`)
//! üzerinden harcama grafiği, proje / model sıralaması, ısı haritası ve oturumlar. Dosyalar arka iş parçacığında
//! okunur; süzgeç değişimi yalnız yeniden çizer.
use crate::{
    AI_SLOT, AcctChip, Ai, AiStat, CHARTS, GroupRow, Insight, LegendItem, MainWindow, QuotaCard,
    RankRow, SessRow, fmt_time, render_slot, unix_now,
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
const SESSIONS: usize = 600;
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
    /// Süren kurulum: `Some(diğer sağlayıcılar dahil mi)`
    static BUSY: Cell<Option<bool>> = const { Cell::new(None) };
    /// Süren canlı kota sorgusu (`agy usage` saniyeler sürebilir; ikincisi başlamasın)
    static FETCHING: Cell<bool> = const { Cell::new(false) };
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
    g.on_column(move |frac| {
        let Some(ui) = w.upgrade() else { return };
        let hit = BARS.with_borrow(|b| {
            let n = b.len();
            (n > 0).then(|| {
                let (at, step, _) = &b[((frac.clamp(0.0, 1.0) * n as f32) as usize).min(n - 1)];
                (*at as i32, *step as i32)
            })
        });
        let Some((at, step)) = hit else { return };
        let g = ui.global::<Ai>();
        // Aynı sütuna tekrar tıklamak süzgeci kaldırır
        if g.get_len() > 0 && g.get_from() == at {
            g.set_len(0);
        } else {
            g.set_from(at);
            g.set_len(step);
        }
        render(&ui, offset);
    });
    let w = ui.as_weak();
    g.on_insight(move |kind, arg| {
        let Some(ui) = w.upgrade() else { return };
        let g = ui.global::<Ai>();
        match kind {
            1 => g.set_project(arg),
            2 => g.set_open(arg),
            3 => {
                let step = BARS.with_borrow(|b| b.first().map_or(0, |b| b.1 as i32));
                g.set_from(arg.parse().unwrap_or(0));
                g.set_len(step);
            }
            _ => return,
        }
        render(&ui, offset);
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
    limits(ui, true);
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
    limits(ui, false);
    build(ui, false, done);
}

/// Kota kartları (ADR-0093): önce saklı değerler (dosyadan, hemen); `live` ise ardından Antigravity'nin
/// canlı sorgusu. Raporu beklemez, rapor da bunu beklemez.
pub fn limits(ui: &MainWindow, live: bool) {
    let live = live && !FETCHING.replace(true);
    let w = ui.as_weak();
    std::thread::spawn(move || {
        let cfg = lowmon_ai::Config::load(&lowmon_ai::config_path()).unwrap_or_default();
        let codex =
            lowmon_ai::codex::state(&lowmon_ai::codex::home_dir().join("sessions"), unix_now());
        let saved = lowmon_ai::antigravity::last_groups();
        let colors = cfg.colors;
        let _ = w.upgrade_in_event_loop(move |ui| {
            CODEX.set(codex);
            // Saklı dosyayı tray de yazar: eldekinden yeniyse alınır
            QUOTAS.with_borrow_mut(|q| {
                let newest =
                    |g: &[lowmon_ai::antigravity::QuotaGroup]| g.iter().map(|g| g.fetched_at).max();
                if newest(&saved) > newest(q) {
                    *q = saved;
                }
            });
            COLORS.set(colors);
            refresh_quotas(&ui);
        });
        if live {
            let groups = lowmon_ai::antigravity::fetch_groups(cfg.refresh_sec).ok();
            let _ = w.upgrade_in_event_loop(move |ui| {
                FETCHING.set(false);
                // Okunamadıysa son kota kalır (kartta kendi zamanı yazar)
                if let Some(g) = groups {
                    QUOTAS.set(g);
                    refresh_quotas(&ui);
                }
            });
        }
    });
}

/// `full`: Claude dışı token satırları da okunsun; Canlı sekmesi onları göstermez.
fn build(ui: &MainWindow, full: bool, then: impl FnOnce(&MainWindow) + Send + 'static) {
    if BUSY.get().is_some() {
        return;
    }
    BUSY.set(Some(full));
    let w = ui.as_weak();
    std::thread::spawn(move || {
        // ai.toml bozuksa tray zaten hata gösterir; rapor varsayılanla çıkar.
        let cfg = lowmon_ai::Config::load(&lowmon_ai::config_path()).unwrap_or_default();
        // Diğer sağlayıcılar rapora paralel (süreler toplanmasın)
        let others = full.then(|| {
            std::thread::spawn(|| {
                std::env::var_os("USERPROFILE")
                    .map(|h| {
                        let cache = lowmon_ai::data_dir().join("ledger-cache-v1.json");
                        ledger::others(h.as_ref(), unix_now() - 60 * DAY, &cache)
                    })
                    .unwrap_or_default()
            })
        });
        let d = report::build(
            &lowmon_ai::report_paths(&cfg),
            cfg.report_sessions.max(SESSIONS),
            unix_now(),
        );
        let others = others.and_then(|t| t.join().ok());
        let _ = w.upgrade_in_event_loop(move |ui| {
            BUSY.set(None);
            DATA.set(Some(d));
            if let Some(o) = others {
                OTHERS.set(o);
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

struct Sess<'a> {
    first: &'a Use,
    start: i64,
    end: i64,
    eff: f64,
}

/// Satırları (sağlayıcı, oturum) başına toplar, pahalıdan ucuza.
fn by_session<'a>(rows: &[&'a Use]) -> Vec<Sess<'a>> {
    let mut map = std::collections::HashMap::new();
    for &u in rows {
        let s = map
            .entry((u.provider as u8, u.session.as_str()))
            .or_insert(Sess {
                first: u,
                start: u.at,
                end: u.at,
                eff: 0.0,
            });
        s.start = s.start.min(u.at);
        s.end = s.end.max(u.at);
        s.eff += u.effective();
    }
    let mut out: Vec<Sess> = map.into_values().collect();
    out.sort_by(|a, b| b.eff.total_cmp(&a.eff).then(b.end.cmp(&a.end)));
    out
}

/// Yığılmış sütun: tüm sağlayıcılar seçiliyken sağlayıcıya, tek sağlayıcıda token türüne göre.
fn chart(
    ui: &MainWindow,
    rows: &[&Use],
    by_provider: bool,
    start: i64,
    step: i64,
    n: i64,
    picked: Option<i64>,
) {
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
            let dim = picked.is_some_and(|p| (p - start).div_euclid(step) != i as i64);
            let color = if dim { s + 4 } else { s };
            bars.push((
                (i as f32 + 0.12) * w,
                (i as f32 + 0.88) * w,
                y,
                y + h,
                color,
            ));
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

/// Pencerenin geçen payı (-1 = bilinmiyor) ve ortalama hızla tahmin: `Some(Some(s))` = s saniye sonra
/// dolar (sıfırlanmadan önce), `Some(None)` = sıfırlanmaya yeter, `None` = söylemek için erken.
fn pace(pct: f64, resets_at: i64, len: i64, at: i64) -> (f32, Option<Option<i64>>) {
    let left = resets_at - at;
    if left <= 0 || left > len {
        return (-1.0, None);
    }
    let elapsed = len - left;
    let tick = elapsed as f32 / len as f32;
    if elapsed < len / 10 || pct < 5.0 {
        return (tick, None);
    }
    let full = ((100.0 - pct).max(0.0) * elapsed as f64 / pct) as i64;
    (tick, Some((full < left).then_some(full)))
}

const SHORT_WINDOW: i64 = 5 * 3600;
const LONG_WINDOW: i64 = 7 * DAY;

/// İki pencerenin işaretleri ve tek satırlık tahmin (dolacak olan öncelikli).
fn paces(
    session: Option<(f64, i64)>,
    week: Option<(f64, i64)>,
    at: i64,
    now: i64,
) -> (f32, f32, String) {
    let one = |w: Option<(f64, i64)>, len| w.map_or((-1.0, None), |(p, r)| pace(p, r, len, at));
    let (s, w) = (one(session, SHORT_WINDOW), one(week, LONG_WINDOW));
    let full = [(tr("kısa", "short"), s.1), (tr("hafta", "week"), w.1)]
        .into_iter()
        .find_map(|(name, p)| p.flatten().map(|sec| (name, sec)));
    let text = if now - at > 3600 {
        String::new() // bayat okuma: tahmin yok
    } else if let Some((name, sec)) = full {
        format!("{name}: {} {}", tr("dolar ~", "full in ~"), left(sec))
    } else {
        String::new() // yetiyorsa çubuktaki işaret yeter
    };
    (s.0, w.0, text)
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
    at: i64,
    note: String,
) -> QuotaCard {
    let win =
        |w: Option<lowmon_ai::api::Window>| w.and_then(|w| w.resets_at.map(|r| (w.utilization, r)));
    let (s_tick, w_tick, forecast) = paces(win(snap.five_hour), win(snap.seven_day), at, now);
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
        s_tick,
        w_tick,
        note: [forecast, reset.unwrap_or_default(), note]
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

/// Kota kartları yeniden çizilir; rapor henüz yoksa Claude yalnız canlı değerden.
pub fn refresh_quotas(ui: &MainWindow) {
    DATA.with_borrow(|d| {
        let (now, samples) = d.as_ref().map_or((unix_now(), &[][..]), |d| {
            (unix_now().max(d.now), &d.samples[..])
        });
        render_quotas(ui, now, samples);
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
    let win = |w: Option<(f64, i64, i32)>| w.map(|w| (w.0, w.1));
    let (s_tick, w_tick, forecast) = paces(win(session), win(week), at, now);
    Some(QuotaCard {
        name: "Claude".into(),
        color: Provider::Claude as i32,
        s_pct: pct(session),
        s_text: text(session).into(),
        s_level: session.map_or(0, |w| w.2),
        w_pct: pct(week),
        w_text: text(week).into(),
        w_level: week.map_or(0, |w| w.2),
        s_tick,
        w_tick,
        note: [
            full.unwrap_or(forecast),
            reset.unwrap_or_default(),
            age(at, now),
        ]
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
            if let Some(snap) = st.measured(now) {
                let note = if st.active {
                    tr("etkin", "active").into()
                } else {
                    age(st.fetched_at, now)
                };
                cards.push(quota_card(
                    "Codex",
                    Provider::Codex,
                    &snap,
                    now,
                    colors,
                    st.fetched_at,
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
                    q.fetched_at,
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
        g.set_ready(true);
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
        let span = step * n;
        let in_range: Vec<&Use> = rows.iter().filter(|u| u.at >= start).collect();
        // Aralıkta karşılığı kalmayan süzgeç düşer
        let mut sel = g.get_project().to_string();
        if !sel.is_empty() && !in_range.iter().any(|u| u.project == sel) {
            sel.clear();
            g.set_project("".into());
        }
        let mut model = g.get_model().to_string();
        if !model.is_empty() && !in_range.iter().any(|u| u.model == model) {
            model.clear();
            g.set_model("".into());
        }
        let time = (g.get_len() > 0)
            .then(|| (i64::from(g.get_from()), i64::from(g.get_len())))
            .filter(|t| t.0 >= start && t.0 < start + span);
        if time.is_none() {
            g.set_len(0);
        }
        let by_project = |u: &&Use| sel.is_empty() || u.project == sel;
        let by_model = |u: &&Use| model.is_empty() || u.model == model;
        let by_time = |u: &&Use| time.is_none_or(|(a, len)| u.at >= a && u.at < a + len);
        let chosen = |u: &&Use| by_project(u) && by_model(u);
        let t = |v: f64| format_tokens(v, lang());
        let when = |a: i64| {
            let s = fmt_time(a as u64 * 1000, offset);
            if step >= DAY {
                s[5..10].to_string()
            } else {
                s[5..16].to_string()
            }
        };
        g.set_time_label(time.map_or(String::new(), |(a, _)| when(a)).into());

        let charted: Vec<&Use> = in_range.iter().copied().filter(chosen).collect();
        let shown: Vec<&Use> = charted.iter().copied().filter(by_time).collect();
        // Önceki dönem: aynı geçen süre; zaman süzgecinde ya da tarama sınırı dolmuşken yok
        let comparable = time.is_none()
            && (only.is_some_and(|p| p != Provider::Claude) || d.sessions.len() < SESSIONS);
        let previous: Vec<&Use> = rows
            .iter()
            .filter(|u| comparable && u.at >= start - span && u.at <= d.now - span)
            .filter(chosen)
            .collect();
        let sum = |l: &[&Use]| l.iter().map(|u| u.effective()).sum::<f64>();
        let share = |l: &[&Use]| {
            let prompt: f64 = l
                .iter()
                .map(|u| u.input + u.cache_read + u.cache_write)
                .sum();
            (prompt > 0.0).then(|| l.iter().map(|u| u.cache_read).sum::<f64>() / prompt)
        };

        let effective = sum(&shown);
        let before = sum(&previous);
        let output: f64 = shown.iter().map(|u| u.output).sum();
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
        let delta = if before > 0.0 {
            format!(
                "{:+.0}% {}",
                100.0 * (effective - before) / before,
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
                share(&shown).map_or_else(|| "—".into(), pct1),
                tr("girdinin payı", "share of prompt").into(),
            ),
            stat(
                tr("Son 1 saat", "Last hour"),
                t(hour),
                format!("{}/{}", t(hour / 60.0), tr("dk", "min")),
            ),
        ];
        g.set_stats(ModelRc::new(VecModel::from(stats)));

        chart(
            ui,
            &charted,
            only.is_none(),
            start,
            step,
            n,
            time.map(|t| t.0),
        );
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
        // Her liste kendi süzgeci dışındakilerle: seçim değiştirilebilsin
        let projects = rank(
            in_range.iter().copied().filter(by_model).filter(by_time),
            |u| &u.project,
        );
        g.set_projects(ModelRc::new(VecModel::from(ranked(&projects, 10, &sel))));
        let models = rank(
            in_range.iter().copied().filter(by_project).filter(by_time),
            |u| &u.model,
        );
        g.set_models(ModelRc::new(VecModel::from(ranked(&models, 10, &model))));

        let sessions = by_session(&shown);
        let key = |u: &Use| format!("{}/{}", u.provider as i32, u.session);

        // Kurala dayalı en çok 3 cümle
        let mut insights: Vec<Insight> = Vec::new();
        let mut add = |text: String, kind: i32, arg: String| {
            insights.push(Insight {
                text: text.into(),
                kind,
                arg: arg.into(),
            })
        };
        if time.is_none() && effective > 0.0 {
            // Önceki dönem çok küçükse fark yanıltır
            if sel.is_empty() && before > 0.1 * effective {
                let was = rank(previous.iter().copied(), |u| &u.project);
                let grew = rank(shown.iter().copied(), |u| &u.project)
                    .iter()
                    .map(|p| {
                        let old = was.iter().find(|w| w.name == p.name);
                        (p.name.clone(), p.total() - old.map_or(0.0, Rank::total))
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((name, up)) = grew.filter(|g| g.1 > 0.05 * effective) {
                    add(
                        format!(
                            "{name}: +{} {}",
                            t(up),
                            tr(
                                "ile önceki döneme göre en çok artan",
                                "vs previous, the biggest rise"
                            )
                        ),
                        1,
                        name,
                    );
                }
            }
            if let Some(s) = sessions.first().filter(|s| s.eff >= 0.2 * effective) {
                add(
                    format!(
                        "{} {}: {}",
                        tr("Tek oturum, toplamın", "One session is"),
                        pct1(s.eff / effective),
                        s.first.project
                    ),
                    2,
                    key(s.first),
                );
            }
            if let (Some(a), Some(b)) = (share(&previous), share(&shown))
                && a - b >= 0.05
            {
                add(
                    format!(
                        "{} {} → {}",
                        tr("Önbellek payı düştü:", "Cache share fell:"),
                        pct1(a),
                        pct1(b)
                    ),
                    0,
                    String::new(),
                );
            }
            let peak = BARS.with_borrow(|b| {
                b.iter()
                    .map(|(at, _, parts)| (*at, parts.iter().map(|p| p.1).sum::<f64>()))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
            });
            if let Some((at, v)) = peak.filter(|p| p.1 >= 0.15 * effective) {
                add(
                    format!(
                        "{} {}: {}",
                        tr("En yoğun dilim", "Busiest slot"),
                        when(at),
                        pct1(v / effective)
                    ),
                    3,
                    at.to_string(),
                );
            }
        }
        insights.truncate(3);
        g.set_insights(ModelRc::new(VecModel::from(insights)));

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

        // Oturumlar: en pahalı 12; açık olanın ayrıntısı
        let open = g.get_open();
        let rows_out: Vec<SessRow> = sessions
            .iter()
            .take(12)
            .map(|s| {
                let u = s.first;
                let k = key(u);
                let is_open = open == k.as_str();
                let mut detail: Vec<slint::SharedString> = Vec::new();
                let mut strip = Vec::new();
                let mut split = Vec::new();
                let mut labels: Vec<slint::SharedString> = Vec::new();
                if is_open {
                    let own: Vec<&Use> = shown
                        .iter()
                        .copied()
                        .filter(|x| x.provider == u.provider && x.session == u.session)
                        .collect();
                    let raw = rank(own.iter().copied(), |_| "");
                    let parts = own.iter().map(|x| by_type(x)).fold([0.0; 4], |mut a, b| {
                        a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
                        a
                    });
                    split = parts.map(|v| (v / s.eff.max(1.0)) as f32).to_vec();
                    labels = type_names()
                        .iter()
                        .zip(raw.first().map_or([0.0; 4], |r| r.raw))
                        .map(|(n, v)| format!("{n} {}", t(v)).into())
                        .collect();
                    if u.provider == Provider::OpenCode {
                        detail.push(
                            tr(
                                "Yalnız oturum toplamı var; zaman çizelgesi yok.",
                                "Session totals only; no timeline.",
                            )
                            .into(),
                        );
                    } else {
                        let mins = (s.end - s.start) / 60;
                        detail.push(
                            format!(
                                "{} – {} · {} {} {} {} · {} {}",
                                when(s.start),
                                when(s.end),
                                mins / 60,
                                tr("sa", "h"),
                                mins % 60,
                                tr("dk", "min"),
                                tr("önbellekten", "from cache"),
                                share(&own).map_or_else(|| "—".into(), pct1),
                            )
                            .into(),
                        );
                        if s.end > s.start {
                            let mut bins = [0.0f64; 32];
                            for x in &own {
                                let i = (x.at - s.start) * 31 / (s.end - s.start);
                                bins[i.clamp(0, 31) as usize] += x.effective();
                            }
                            let top = bins.iter().copied().fold(1.0, f64::max);
                            strip = bins.map(|v| (v / top) as f32).to_vec();
                        }
                    }
                    let mut used: Vec<&str> = own.iter().map(|x| x.model.as_str()).collect();
                    used.sort_unstable();
                    used.dedup();
                    detail.push(used.join(", ").into());
                    if let Some(c) = d
                        .sessions
                        .iter()
                        .find(|c| u.provider == Provider::Claude && c.session_id == u.session)
                    {
                        let tools: Vec<String> = c
                            .groups
                            .iter()
                            .take(5)
                            .map(|x| {
                                format!(
                                    "{} {}",
                                    group_label(lang(), &x.name),
                                    pct1(x.effective / c.total_effective.max(1.0))
                                )
                            })
                            .collect();
                        detail.push(
                            format!(
                                "{} {}",
                                tr("Bağlam (oturumun tamamı):", "Context (whole session):"),
                                tools.join(" · ")
                            )
                            .into(),
                        );
                    }
                }
                SessRow {
                    key: k.into(),
                    // "MM-DD HH:MM"
                    end: fmt_time(s.end as u64 * 1000, offset)[5..16].into(),
                    project: u.project.as_str().into(),
                    model: u.model.as_str().into(),
                    color: u.provider as i32,
                    tokens: t(s.eff).into(),
                    open: is_open,
                    detail: ModelRc::new(VecModel::from(detail)),
                    strip: ModelRc::new(VecModel::from(strip)),
                    split: ModelRc::new(VecModel::from(split)),
                    labels: ModelRc::new(VecModel::from(labels)),
                }
            })
            .collect();
        g.set_sessions(ModelRc::new(VecModel::from(rows_out)));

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
        // Pencerenin yarısında %80: kalan 20 puan 2250 s'de dolar; %40 ise yeter
        assert_eq!(pace(80.0, 18_000, 18_000, 9_000), (0.5, Some(Some(2_250))));
        assert_eq!(pace(40.0, 18_000, 18_000, 9_000), (0.5, Some(None)));
        assert_eq!(pace(80.0, 18_000, 18_000, 600).1, None);
        assert_eq!(pace(80.0, 100, 18_000, 200).0, -1.0);
        assert_eq!(nice(0.0), 1.0);
        assert_eq!(nice(1_234.0), 2_000.0);
        assert_eq!(nice(5_000_000.0), 5_000_000.0);
    }
}
