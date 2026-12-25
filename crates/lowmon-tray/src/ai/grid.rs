//! Sağlayıcı bloklarının içeriği: satırlar, simge, rozet (ADR-0045, ADR-0047, ADR-0059).
use super::*;

/// Codex: yerel oturum dosyasından (ADR-0047); en çok 10 sn'de bir okunur.
pub(super) fn codex_state(now: i64) -> State {
    CODEX.with_borrow_mut(|c| {
        if c.0 == 0 || (now - c.0).abs() >= 10 {
            *c = (
                now,
                lowmon_ai::codex::state(&lowmon_ai::codex::home_dir().join("sessions"), now),
            );
        }
        c.1.clone()
    })
}

/// Sağlayıcı bloğu: canlı veri; veri hiç yoksa boş anlık görüntüyle gri `S —` / `W —` (ADR-0045).
/// `activity`: Claude Code etkinlik rengi (ADR-0051), varsa simge onunla boyanır.
pub(super) fn provider_grid(
    p: Provider,
    st: &State,
    cfg: &Config,
    now: i64,
    light: bool,
    activity: Option<u32>,
) -> Grid {
    let empty = Default::default();
    let s = st.snapshot.as_ref().unwrap_or(&empty);
    let stale = st.snapshot.is_none() || st.stale(now, cfg.refresh_sec);
    let [t1, t2] = line_texts()(s, now, cfg.language);
    let (v1, v2) = usage::levels(s, now, &cfg.colors, stale);
    // Simge renksiz: canlıyken metin rengi; eski/veri yokken gri; kullanıcının düzeltebileceği giriş
    // hatasında turuncu (issue #101). Diğer hatalar gri kalır (ADR-0047 §5, Codex).
    let icon = activity.unwrap_or_else(|| {
        color(
            if hint(&st.error).is_some() {
                Level::Warn
            } else if stale {
                Level::Dim
            } else {
                Level::Normal
            },
            light,
        )
    });
    Grid::lines([
        Line {
            text: t1,
            rgb: color(v1, light),
        },
        Line {
            text: t2,
            rgb: color(v2, light),
        },
    ])
    .with_icon(p, icon)
}

/// Gösterge yuvaları (ADR-0059, ADR-0064): sağlayıcı sırası; Claude giriş sayısı, Gemini havuz sayısı kadar.
/// OpenCode oturumu var mı (simge yalnız o sürece görünür, ADR-0081).
pub(super) fn opencode_on() -> bool {
    use lowmon_ai::activity::Source;
    ACTIVITY.with_borrow(|a| a.kinds_for(Source::OpenCode).next().is_some())
}

/// Yalnız simge (kota yok).
pub(super) fn opencode_grid(light: bool) -> Grid {
    let rgb = opencode_activity(light).unwrap_or_else(|| color(Level::Dim, light));
    let empty = || Line {
        text: String::new(),
        rgb,
    };
    Grid::lines([empty(), empty()]).with_icon(Provider::OpenCode, rgb)
}

pub(super) fn slots_of(provs: &[Provider]) -> Vec<(Provider, usize)> {
    let claude_n = LABELS.with_borrow(Vec::len).max(1);
    let gemini_n = gemini_len().max(1);
    // shortcut: dönüşümlü görünümde OpenCode simgesi yok
    let oc = (MODE.get() == AiMode::Side && opencode_on()).then_some((Provider::OpenCode, 0));
    provs
        .iter()
        .flat_map(|&p| {
            let count = match p {
                Provider::Claude => claude_n,
                Provider::Gemini => gemini_n,
                Provider::Codex | Provider::OpenCode => 1,
            };
            (0..count).map(move |i| (p, i))
        })
        // en dış uca eklenir: diğer bloklar kaymaz
        .chain(oc)
        .collect()
}

fn group_badge(groups: &[lowmon_ai::antigravity::QuotaGroup], idx: usize) -> Option<char> {
    if groups.len() < 2 {
        return None;
    }
    let name = groups.get(idx)?.name.as_str();
    let ch = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or('?', |c| c.to_lowercase().next().unwrap_or(c));
    Some(ch)
}

pub(super) fn gemini_grid(i: usize, cfg: &Config, now: i64, light: bool) -> Grid {
    let groups = gemini_groups();
    let (ag_rgb, ag_wave) = ag_activity(light);
    let grid = match groups.get(i) {
        Some(g) => {
            let st = State {
                snapshot: Some(g.snapshot),
                fetched_at: g.fetched_at,
                source: g.source,
                // Varsayılan `false` hep "eski" (soluk) çizdirirdi; saklı değer yaşından solar (ADR-0077)
                active: true,
                ..Default::default()
            };
            let grid = provider_grid(Provider::Gemini, &st, cfg, now, light, ag_rgb);
            match group_badge(&groups, i) {
                Some(b) => grid.with_badge(b),
                None => grid,
            }
        }
        None => {
            let mut g = placeholder_grid(Provider::Gemini, cfg, now, light);
            if let Some(rgb) = ag_rgb
                && let Some(ic) = &mut g.icon
            {
                ic.rgb = rgb;
            }
            g
        }
    };
    match ag_wave {
        Some(phase) => grid.with_wave(phase),
        None => grid,
    }
}

/// Org'un giriş sırası; org'suz oturum varsayılan (ilk) giriş. Bilinmiyorsa None.
pub(super) fn account_of(org: &str) -> Option<usize> {
    LABELS.with_borrow(|labels| {
        let label = if org.is_empty() {
            labels.first().cloned()
        } else {
            ORG_LABELS.with_borrow(|m| m.get(org).cloned())
        }?;
        labels.iter().position(|l| *l == label)
    })
}

/// Hesap bloğunun rozet harfi (ADR-0059).
pub(super) fn account_letter(cfg: &Config, label: &str) -> char {
    cfg.account_name(label)
        .chars()
        .next()
        .map_or('?', |c| c.to_lowercase().next().unwrap_or(c))
}

/// Bir Claude hesabının bloğu: simgede görünen adın baş harfi rozet (ADR-0059).
pub(super) fn account_grid(
    st: &State,
    i: usize,
    cfg: &Config,
    now: i64,
    light: bool,
    activity: Option<u32>,
) -> Grid {
    let label = LABELS.with_borrow(|l| l.get(i).cloned().unwrap_or_default());
    // Ada göre: işçinin listesi (kopya giriş düştü) tray açıldığındakinden kısa olabilir
    let one = match st.accounts.iter().find(|a| a.label == label) {
        Some(a) => State {
            snapshot: a.snapshot,
            fetched_at: a.fetched_at,
            error: a.error.clone(),
            active: st.active,
            ..Default::default()
        },
        // İlk sorgu gelmeden: gri `S —`
        None => State::default(),
    };
    let badge = account_letter(cfg, &label);
    provider_grid(Provider::Claude, &one, cfg, now, light, activity).with_badge(badge)
}

/// Veri okuyucusu olmayan sağlayıcı (Codex / Gemini, ADR-0047): gri `S —` / `W —`.
fn placeholder_grid(p: Provider, cfg: &Config, now: i64, light: bool) -> Grid {
    let dim = color(Level::Dim, light);
    let [t1, t2] = line_texts()(&Default::default(), now, cfg.language);
    Grid::lines([Line { text: t1, rgb: dim }, Line { text: t2, rgb: dim }]).with_icon(p, dim)
}

type LineTexts = fn(&lowmon_ai::api::Snapshot, i64, lowmon_ai::text::Lang) -> [String; 2];

fn line_texts() -> LineTexts {
    if LONG.get() {
        text::lines
    } else {
        text::bar_lines
    }
}
