//! Pencere boyutu, konumu, son sekme ve Geçmiş kart sırası: `%LOCALAPPDATA%\LowMonitor\ui-state.txt` (`anahtar\tdeğer`).
//! Kapanışta yazılır; bozuk / eksik alan yok sayılır.
use crate::{Hist, MainWindow};
use lowmon_core::tray::{format_status, parse_status, status_path};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    /// Mantıksal piksel (DPI'dan bağımsız)
    w: f32,
    h: f32,
    /// Fiziksel ekran koordinatı
    x: i32,
    y: i32,
    max: bool,
    tab: i32,
    /// Geçmiş: kart i'nin konumu (0..5'in bir sıralaması)
    hist: [u8; 5],
}

const HIST_DEFAULT: [u8; 5] = [0, 1, 2, 3, 4];

/// "20134" → konumlar; 0..5'in her biri tam bir kez değilse `None`.
fn parse_hist(s: &str) -> Option<[u8; 5]> {
    let v: [u8; 5] = s
        .bytes()
        .map(|b| b.wrapping_sub(b'0'))
        .collect::<Vec<_>>()
        .try_into()
        .ok()?;
    let mut sorted = v;
    sorted.sort_unstable();
    (sorted == HIST_DEFAULT).then_some(v)
}

fn path() -> std::path::PathBuf {
    status_path().with_file_name("ui-state.txt")
}

fn parse(text: &str) -> Option<State> {
    let m = parse_status(text);
    let n = |k: &str| m.get(k)?.parse::<i32>().ok();
    Some(State {
        w: n("w")?.clamp(560, 10_000) as f32,
        h: n("h")?.clamp(360, 10_000) as f32,
        x: n("x")?,
        y: n("y")?,
        max: n("max")? == 1,
        tab: n("tab")?.clamp(0, 5),
        hist: m
            .get("hist")
            .and_then(|s| parse_hist(s))
            .unwrap_or(HIST_DEFAULT),
    })
}

fn format(s: &State) -> String {
    format_status(&[
        ("w", (s.w.round() as i32).to_string()),
        ("h", (s.h.round() as i32).to_string()),
        ("x", s.x.to_string()),
        ("y", s.y.to_string()),
        ("max", u8::from(s.max).to_string()),
        ("tab", s.tab.to_string()),
        ("hist", s.hist.iter().map(u8::to_string).collect()),
    ])
}

fn load() -> Option<State> {
    parse(&std::fs::read_to_string(path()).ok()?)
}

pub fn restore(ui: &MainWindow) {
    let Some(s) = load() else { return };
    let win = ui.window();
    win.set_size(slint::LogicalSize::new(s.w, s.h));
    // Monitör çıkarılmış olabilir: başlık çubuğu bir ekranda değilse konumu Windows seçer
    #[cfg(windows)]
    if crate::win::on_screen(s.x + 100, s.y + 10) {
        win.set_position(slint::PhysicalPosition::new(s.x, s.y));
    }
    win.set_maximized(s.max);
    ui.set_tab(s.tab);
    ui.global::<Hist>()
        .set_pos(ModelRc::new(VecModel::from(s.hist.map(i32::from).to_vec())));
}

pub fn save(ui: &MainWindow) {
    let win = ui.window();
    let max = win.is_maximized();
    let (size, pos) = (win.size(), win.position());
    let prev = load();
    let s = if max || win.is_minimized() {
        // Büyütülmüşken normal boyut bilinmez: önceki kayıt korunur
        let Some(p) = prev.or((!win.is_minimized()).then_some(State {
            w: 1000.0,
            h: 640.0,
            x: pos.x + 50,
            y: pos.y + 50,
            max,
            tab: 0,
            hist: HIST_DEFAULT,
        })) else {
            return;
        };
        p
    } else {
        let l = size.to_logical(win.scale_factor());
        State {
            w: l.width,
            h: l.height,
            x: pos.x,
            y: pos.y,
            max,
            tab: 0,
            hist: HIST_DEFAULT,
        }
    };
    let pos = ui.global::<Hist>().get_pos();
    let order: String = pos.iter().map(|p| p.to_string()).collect();
    let s = State {
        max,
        tab: ui.get_tab(),
        hist: parse_hist(&order).unwrap_or(HIST_DEFAULT),
        ..s
    };
    let path = path();
    let _ = path.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(path, format(&s)); // yalnız kolaylık: yazılamazsa varsayılan boyut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_limits() {
        let s = State {
            w: 1200.0,
            h: 700.0,
            x: -1900,
            y: 20,
            max: true,
            tab: 3,
            hist: [2, 0, 1, 4, 3],
        };
        assert_eq!(parse(&format(&s)), Some(s));
        // bozuk / yinelenen sıra varsayılana döner
        assert_eq!(parse_hist("00123"), None);
        assert_eq!(parse_hist("012345"), None);
        let small = parse("w\t1\nh\t1\nx\t0\ny\t0\nmax\t0\ntab\t99\n").unwrap();
        assert_eq!((small.w, small.h, small.tab), (560.0, 360.0, 5));
        assert_eq!(parse("w\t10\n"), None);
    }
}
