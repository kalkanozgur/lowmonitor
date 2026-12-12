//! AI sekmesi (ADR-0032 Faz 5, ADR-0054): limit göstergeleri + yakım hızı, limit grafiği, model / araç grubu /
//! proje özeti, oturum tablosu. Rapor `lowmon_ai::report` (dosyalardan, arka iş parçacığında);
//! görünüm / proje değişimi yalnız yeniden çizer.
use crate::{
    AI_SLOT, Ai, AiGauge, CHARTS, GroupRow, MainWindow, ModelRow, ProjRow, SessRow, chart,
    fmt_time, render_slot, unix_now,
};
use lowdeck_proto::{AiUsage, AiWindow};
use lowmon_ai::breakdown::{Session, group_label};
use lowmon_ai::report::{self, Data, View, format_tokens};
use lowmon_ai::text::{Lang, lang, pct, remaining, tr};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::{Cell, RefCell};

thread_local! {
    static DATA: RefCell<Option<Data>> = const { RefCell::new(None) };
    /// Son canlı limit verisi (göstergeler).
    static LIVE: RefCell<Option<AiUsage>> = const { RefCell::new(None) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    /// Son çizilen grafik aralığı (unix s); hover bunu kullanır.
    static RANGE: Cell<(i64, i64)> = const { Cell::new((0, 0)) };
}

pub fn init(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Ai>();
    g.set_gauges(ModelRc::new(VecModel::from(vec![AiGauge::default(); 2])));
    let w = ui.as_weak();
    g.on_report(move |rebuild| {
        let Some(ui) = w.upgrade() else { return };
        if rebuild {
            refresh(&ui, offset);
        } else {
            render(&ui, offset);
        }
    });
}

/// Raporu arka planda kurar; sürerken ikinci istek yok sayılır.
pub fn refresh(ui: &MainWindow, offset: i64) {
    if BUSY.replace(true) {
        return;
    }
    ui.global::<Ai>()
        .set_status(tr("Yükleniyor…", "Loading…").into());
    let w = ui.as_weak();
    std::thread::spawn(move || {
        // ai.toml bozuksa tray zaten hata gösterir; rapor varsayılanla çıkar.
        let cfg = lowmon_ai::Config::load(&lowmon_ai::config_path()).unwrap_or_default();
        let d = report::build(
            &lowmon_ai::report_paths(&cfg),
            cfg.report_sessions,
            unix_now(),
        );
        let _ = w.upgrade_in_event_loop(move |ui| {
            BUSY.set(false);
            DATA.set(Some(d));
            render(&ui, offset);
        });
    });
}

/// Canlı limit verisi geldi (tray, ≈ dakikada bir).
pub fn live(ui: &MainWindow, a: Option<&AiUsage>) {
    LIVE.set(a.cloned());
    gauges(ui);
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

/// Hız metni: "Hız %12/sa · ~2s10dk'da dolar" / "sıfırlanmadan dolmaz"; veri azsa "".
fn rate_text(w: &AiWindow, rate: Option<f64>, now: i64) -> String {
    let Some(r) = rate else { return String::new() };
    let head = format!("{} {}/{}", tr("Hız", "Rate"), pct(lang(), r), tr("sa", "h"));
    let used = w.pct as f64 / 10.0;
    if r < 0.5 || used >= 100.0 {
        return format!("{head} · {}", tr("sabit", "flat"));
    }
    let eta = ((100.0 - used) / r * 3600.0) as i64;
    let left = w.resets_at as i64 - now;
    if w.resets_at > 0 && eta >= left {
        format!(
            "{head} · {}",
            tr("sıfırlanmadan dolmaz", "won't fill before reset")
        )
    } else {
        format!(
            "{head} · ~{} {}",
            remaining(lang(), eta),
            tr("içinde dolar", "to full")
        )
    }
}

fn gauges(ui: &MainWindow) {
    let g = ui.global::<Ai>();
    let now = unix_now();
    LIVE.with_borrow(|a| {
        let Some(a) = a else {
            g.set_has_gauges(false);
            return;
        };
        let samples =
            DATA.with_borrow(|d| d.as_ref().map(|d| d.samples.clone()).unwrap_or_default());
        let one = |label: &str, w: &Option<AiWindow>, pick: fn(&report::Sample) -> Option<f64>| {
            let Some(w) = w else {
                return AiGauge {
                    label: label.into(),
                    value: "—".into(),
                    ..Default::default()
                };
            };
            AiGauge {
                label: label.into(),
                value: pct(lang(), w.pct as f64 / 10.0).into(),
                frac: w.pct as f32 / 1000.0,
                level: if a.stale { 3 } else { w.level.min(2) as i32 },
                reset: if w.resets_at == 0 {
                    "".into()
                } else {
                    format!(
                        "{} {}",
                        tr("Sıfırlanma", "Resets in"),
                        remaining(lang(), w.resets_at as i64 - now)
                    )
                    .into()
                },
                rate: rate_text(w, report::burn_rate(&samples, now, pick), now).into(),
            }
        };
        let m = g.get_gauges();
        m.set_row_data(
            0,
            one(tr("Oturum (5 sa)", "Session (5 h)"), &a.session, |s| {
                s.session_pct
            }),
        );
        m.set_row_data(1, one(tr("Hafta", "Week"), &a.week, |s| s.week_pct));
        g.set_has_gauges(true);
    });
}

/// Limit grafiği (yuva `AI_SLOT`): oturum = seri 0, hafta = seri 1.
fn chart(ui: &MainWindow, d: &Data, from: i64, to: i64) {
    let span = (to - from).max(1) as f32;
    let line = |pick: fn(&report::Sample) -> Option<f64>, color| {
        let mut pts: Vec<chart::Pt> = Vec::new();
        let mut prev: Option<i64> = None;
        for s in d.samples.iter().filter(|s| s.ts >= from && s.ts <= to) {
            let Some(v) = pick(s) else { continue };
            if prev.is_some_and(|p| s.ts - p > report::GAP_SEC) {
                pts.push(None);
            }
            pts.push(Some(((s.ts - from) as f32 / span, (v / 100.0) as f32)));
            prev = Some(s.ts);
        }
        chart::Line {
            pts,
            color,
            fill: color == 0,
        }
    };
    CHARTS.with_borrow_mut(|(slots, _)| {
        slots[AI_SLOT].lines = vec![line(|s| s.week_pct, 1), line(|s| s.session_pct, 0)];
    });
    render_slot(ui, AI_SLOT);
}

fn render(ui: &MainWindow, offset: i64) {
    let g = ui.global::<Ai>();
    gauges(ui);
    DATA.with_borrow(|d| {
        let Some(d) = d else { return };
        let view = [View::LastSession, View::Today, View::Week][g.get_view().clamp(0, 2) as usize];
        let from = report::range_from(view, d.now, offset);
        let to = d.now.max(from + 60);
        RANGE.set((from, to));
        chart(ui, d, from, to);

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

/// Limit grafiği hover kutucuğu: imlece en yakın örneğin tarih-saati + oturum / hafta %.
pub fn hover_text(frac: f32, offset: i64) -> String {
    let (from, to) = RANGE.get();
    DATA.with_borrow(|d| {
        let Some(d) = d else { return String::new() };
        let t = from + ((to - from) as f64 * frac.clamp(0.0, 1.0) as f64) as i64;
        let Some(s) = d
            .samples
            .iter()
            .filter(|s| s.ts >= from && s.ts <= to)
            .min_by_key(|s| (s.ts - t).abs())
        else {
            return String::new();
        };
        let p = |v: Option<f64>| v.map_or("—".into(), |v| format!("{v:.0} %"));
        format!(
            "{}\n{} {}  {} {}",
            &fmt_time(s.ts as u64 * 1000, offset)[5..16],
            tr("oturum", "session"),
            p(s.session_pct),
            tr("hafta", "week"),
            p(s.week_pct)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_rate() {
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
        let w = AiWindow {
            pct: 500,
            resets_at: 10_000,
            level: 0,
        };
        assert_eq!(rate_text(&w, None, 0), "");
        // %50 + %25/sa → 2 sa'te dolar; sıfırlanma 10 000 s sonra → dolar
        assert!(rate_text(&w, Some(25.0), 0).contains('~'));
        // sıfırlanma 1 sa sonra → dolmaz
        let w = AiWindow {
            resets_at: 3600,
            ..w
        };
        assert!(!rate_text(&w, Some(25.0), 0).contains('~'));
    }
}
