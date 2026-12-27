//! Kullanıcıya görünen metin: en/tr (ADR-0032, `ai.toml` `language`).
//! Aynı ayar tray menüsünün ve `lowmon-ui`'ın dilini de seçer: süreç açılışta `set_lang` çağırır,
//! metinler yerinde `tr("Türkçe", "English")` çiftiyle yazılır.
use crate::api::{Snapshot, Window};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Tr,
    En,
}

/// Sürecin arayüz dili (0 = tr, 1 = en); `set_lang` çağrılmadıysa Türkçe.
static LANG: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_lang(l: Lang) {
    LANG.store((l == Lang::En) as u8, std::sync::atomic::Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if LANG.load(std::sync::atomic::Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::Tr
    }
}

/// Sürecin diline göre iki metinden biri.
pub fn tr(tr: &'static str, en: &'static str) -> &'static str {
    pick(lang(), tr, en)
}

pub fn pick<'a>(lang: Lang, tr: &'a str, en: &'a str) -> &'a str {
    if lang == Lang::En { en } else { tr }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Msg {
    Session,
    Week,
    OAuthNoLogin,
    OAuthNoLoginAccount,
    OAuthCredRead,
    OAuthExpired,
    OAuthDenied,
    Unexpected,
    Unreachable,
    RefreshPrefix,
    WebNoKey,
    WebNoOrg,
    CookieOrCloudflare,
    NoCredentials,
}

pub fn t(lang: Lang, m: Msg) -> &'static str {
    use Msg::*;
    let (en, tr) = match m {
        Session => ("S", "S"),
        Week => ("W", "W"),
        OAuthNoLogin => (
            "OAuth: not signed in to Claude Code",
            "OAuth: Claude Code girişi yok",
        ),
        OAuthNoLoginAccount => (
            "OAuth: no Claude Code login for this account (CLAUDE_CONFIG_DIR=%USERPROFILE%\\.claude-<name>)",
            "OAuth: bu hesap için Claude Code girişi yok (CLAUDE_CONFIG_DIR=%USERPROFILE%\\.claude-<ad>)",
        ),
        OAuthCredRead => (
            "OAuth: cannot read credentials file",
            "OAuth: kimlik dosyası okunamadı",
        ),
        OAuthExpired => ("OAuth: token expired", "OAuth: token süresi dolmuş"),
        OAuthDenied => ("OAuth: access denied", "OAuth: yetki reddedildi"),
        Unexpected => ("unexpected response", "beklenmeyen yanıt"),
        Unreachable => ("unreachable", "erişilemedi"),
        RefreshPrefix => ("OAuth refresh: ", "OAuth yenileme: "),
        WebNoKey => ("Web: no sessionKey saved", "Web: sessionKey kayıtlı değil"),
        WebNoOrg => (
            "Web: organization not found",
            "Web: organizasyon bulunamadı",
        ),
        CookieOrCloudflare => (
            " (invalid cookie or Cloudflare)",
            " (çerez geçersiz veya Cloudflare)",
        ),
        NoCredentials => ("no credentials", "kimlik bilgisi yok"),
    };
    if lang == Lang::En { en } else { tr }
}

/// "23%" / "%23"
pub fn pct(lang: Lang, v: f64) -> String {
    let v = v.round() as i64;
    if lang == Lang::En {
        format!("{v}%")
    } else {
        format!("%{v}")
    }
}

/// Geri sayım: "2d05h" / "2g05s", "3h07m" / "3s07dk", "12m" / "12dk". Negatif → 0.
pub fn remaining(lang: Lang, secs: i64) -> String {
    let s = secs.max(0);
    let (d, h, m) = (s / 86_400, s % 86_400 / 3600, s % 3600 / 60);
    let (ud, uh, um) = if lang == Lang::En {
        ("d", "h", "m")
    } else {
        ("g", "s", "dk")
    };
    if d > 0 {
        format!("{d}{ud}{h:02}{uh}")
    } else if h > 0 {
        format!("{h}{uh}{m:02}{um}")
    } else {
        format!("{m}{um}")
    }
}

/// Taskbar satırları; üst kısa, alt uzun pencere. `long`: "S %23 · 2s14dk" (S = oturum, W = hafta; ADR-0045),
/// değilse etiketsiz, tek birimli geri sayım "%23 · 2s" (ADR-0079). `codex`: yerel kayıt yeni ölçüm olmadan
/// sıfırlanabilir, süresi dolan pencere "↻"; diğer kaynaklar son ölçümü korur (ADR-0101).
pub fn taskbar(s: &Snapshot, now: i64, lang: Lang, long: bool, codex: bool) -> [String; 2] {
    let one = |label, w: Option<Window>| {
        let value = match w {
            None => "—".into(),
            Some(w) if codex && w.resets_at.is_some_and(|r| r <= now) => "↻".into(),
            Some(w) if long => format!(
                "{} · {}",
                pct(lang, w.utilization),
                w.resets_at.map_or("—".into(), |r| remaining(lang, r - now))
            ),
            Some(w) => {
                let Some(r) = w.resets_at else {
                    return pct(lang, w.utilization);
                };
                let left = remaining(lang, r - now);
                // "3g05s" → "3g": ikinci sayı başlamadan kes
                let unit = left.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
                let end = left[unit..]
                    .find(|c: char| c.is_ascii_digit())
                    .map_or(left.len(), |i| unit + i);
                let first = &left[..end];
                format!("{} · {first}", pct(lang, w.utilization))
            }
        };
        if long {
            format!("{} {value}", t(lang, label))
        } else {
            value
        }
    };
    [one(Msg::Session, s.five_hour), one(Msg::Week, s.seven_day)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &Snapshot, now: i64, lang: Lang) -> [String; 2] {
        taskbar(s, now, lang, true, true)
    }

    fn bar_lines(s: &Snapshot, now: i64, lang: Lang) -> [String; 2] {
        taskbar(s, now, lang, false, true)
    }

    #[test]
    fn reset_is_not_a_measured_zero() {
        let s = Snapshot {
            five_hour: Some(Window {
                utilization: 0.0,
                resets_at: Some(10),
            }),
            seven_day: Some(Window {
                utilization: 0.0,
                resets_at: Some(70),
            }),
            ..Default::default()
        };
        assert_eq!(bar_lines(&s, 10, Lang::En), ["↻", "0% · 1m"]);
        assert_eq!(lines(&s, 10, Lang::Tr), ["S ↻", "W %0 · 1dk"]);
        assert_eq!(lines(&s, 71, Lang::En), ["S ↻", "W ↻"]);
        assert_eq!(
            taskbar(&s, 10, Lang::En, false, false),
            ["0% · 0m", "0% · 1m"]
        );
    }

    #[test]
    fn bar_lines_are_short() {
        let w = |u, r| {
            Some(Window {
                utilization: u,
                resets_at: Some(r),
            })
        };
        let s = Snapshot {
            five_hour: w(8.0, 2 * 3600 + 14 * 60),
            seven_day: w(51.0, 3 * 86_400 + 5 * 3600),
            ..Default::default()
        };
        assert_eq!(bar_lines(&s, 0, Lang::Tr), ["%8 · 2s", "%51 · 3g"]);
        assert_eq!(bar_lines(&Default::default(), 0, Lang::Tr), ["—", "—"]);
    }

    #[test]
    fn formats() {
        let now = 1_000_000;
        let s = Snapshot {
            five_hour: Some(Window {
                utilization: 23.4,
                resets_at: Some(now + 2 * 3600 + 14 * 60),
            }),
            seven_day: Some(Window {
                utilization: 81.0,
                resets_at: Some(now + 3 * 86_400 + 5 * 3600),
            }),
            ..Default::default()
        };
        assert_eq!(lines(&s, now, Lang::En), ["S 23% · 2h14m", "W 81% · 3d05h"]);
        assert_eq!(
            lines(&s, now, Lang::Tr),
            ["S %23 · 2s14dk", "W %81 · 3g05s"]
        );
        let s = Snapshot {
            seven_day: Some(Window {
                utilization: 10.0,
                resets_at: None,
            }),
            ..Default::default()
        };
        assert_eq!(lines(&s, now, Lang::En), ["S —", "W 10% · —"]);
        assert_eq!(remaining(Lang::Tr, -5), "0dk");
        assert_eq!(remaining(Lang::En, 12 * 60 + 59), "12m");
    }
}
