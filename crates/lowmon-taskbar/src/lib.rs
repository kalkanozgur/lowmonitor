//! lowmon-taskbar (ADR-0032 Faz 2, ADR-0033 Faz 2): taskbar'a gömülü renkli metin blokları.
//! Blok = 2 satır × N sütun hücre ızgarası (AI 2×1, sistem 2×4); bloklar bildirim alanının solunda
//! yan yana dizilir (blok 0 en sağda), her biri ayrı alt pencere. Her blok kendi monitörünün taskbar'ına
//! kurulur (ADR-0033 Faz 3); o monitörde taskbar yoksa ortak `monitor` ayarındakine döner.
//! Yöntem (kullanıcı kararı, C++ widget'ın topmost + 1 s yoklamasının yerine):
//! - Pencere `Shell_TrayWnd`'nin **alt penceresi**: taskbar'la hareket eder, tam ekranda onunla
//!   gizlenir; z-sırası kavgası ve zamanlayıcı yok.
//! - Bildirim alanı genişleyince `EVENT_OBJECT_LOCATIONCHANGE` (out-of-context) → sahibe `EV_MOVED`.
//! - Metin GDI+ ile PARGB bitmap'e (gerçek alfa, gri tonlu AA) → `UpdateLayeredWindow`.
//!
//! Sahip pencere olayları `PostMessage(owner, msg, EV_*, blok)` ile alır; `Bar` sahibin thread'inde yaşar.
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[cfg(windows)]
mod bar;
#[cfg(windows)]
mod widget;
#[cfg(windows)]
pub use bar::{Bar, light_theme};

/// Sol tık
pub const EV_LEFT: usize = 1;
/// Sağ tık
pub const EV_RIGHT: usize = 2;
/// Taskbar / bildirim alanı yer değiştirdi → `Bar::layout`
pub const EV_MOVED: usize = 3;
/// Dikkat balonuna sol tık (`Bubble::Alert`)
pub const EV_BUBBLE: usize = 4;
/// Fare blokta durdu → sahip oturum panelini açar (ADR-0068)
pub const EV_HOVER: usize = 5;
/// Oturum panelinde satıra sol tık; `lp` = `PanelRow::key`
pub const EV_PANEL: usize = 6;

/// Bir hücre: metin + renk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// 0xRRGGBB
    pub rgb: u32,
}

/// Oturum panelinin satırı (ADR-0068): simge, başlık, durum, süre (sağa yaslı), hesap harfi.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelRow {
    /// Tıkta dönen oturum numarası; alt ajan satırında üst oturumunki; 0 = tıklanmaz
    pub key: usize,
    pub cells: [Line; 5],
    /// Fare üstündeyken süre yerine yazılan eylem
    pub hint: String,
    /// Dikkat isteyen satır: solda bu renkte şerit, kalın başlık
    pub accent: Option<u32>,
    /// Alt ajan: alçak satır, başlık durum sütununa taşabilir
    pub agent: bool,
    /// Üstünde ayırıcı çizgi
    pub rule: bool,
}

/// AI sağlayıcısı (ADR-0046). Simge maskesi yoksa yerine baş harf çizilir.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Claude,
    Codex,
    Gemini,
    /// Yalnız etkinlik simgesi (ADR-0081): `ALL` içinde yok, kotası / menü kutusu yok
    OpenCode,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Claude, Provider::Codex, Provider::Gemini];

    /// `taskbar.toml` değeri
    pub fn key(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Codex => "codex",
            Provider::OpenCode => "opencode",
            Provider::Gemini => "gemini",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude",
            Provider::Codex => "Codex",
            Provider::OpenCode => "OpenCode",
            Provider::Gemini => "Antigravity",
        }
    }

    /// 64×64 alfa maskesi (renksiz simge).
    pub fn mask(self) -> Option<&'static [u8; 64 * 64]> {
        match self {
            Provider::Claude => Some(include_bytes!("claude.a8")),
            Provider::Gemini => Some(include_bytes!("antigravity.a8")),
            Provider::Codex => Some(include_bytes!("chatgpt.a8")),
            Provider::OpenCode => Some(include_bytes!("opencode.a8")),
        }
    }
}

/// Gösterim modu (ADR-0046): sağlayıcılar yan yana bloklar ya da tek blokta dönüşümlü.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiMode {
    #[default]
    Side,
    Rotate,
}

/// Satırların solundaki simge: sağlayıcı + renk (0xRRGGBB).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icon {
    pub provider: Provider,
    pub rgb: u32,
    /// Sağ altta küçük harf (birden çok Claude hesabı, ADR-0059)
    pub badge: Option<char>,
    /// Antigravity 4-renk akış fazı (`0..8`, ADR-0066); `None` = tek renk `rgb`
    pub wave: Option<u8>,
    /// Simgenin üstündeki sayaçlar (sayı, 0xRRGGBB): süren, soru, biten; 0 çizilmez (ADR-0082)
    pub counts: [(u8, u32); 3],
}

/// Bir bloğun içeriği: iki satır, satır başına aynı sayıda hücre; sütunlar hizalanır.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub rows: [Vec<Line>; 2],
    /// Hücre metni sütunun sağına yaslanır (AI); değilse sola (sistem ızgarası)
    pub right: bool,
    /// Satırların solunda sağlayıcı simgesi (Claude kıvılcımı, `claude.a8` maskesi), 0xRRGGBB (ADR-0045)
    pub icon: Option<Icon>,
    /// Bloğun en solundaki çekirdek çubukları (ADR-0097): (yükseklik 0..=10, 0xRRGGBB)
    pub bars: Vec<(u8, u32)>,
}

impl Grid {
    /// Tek sütun, sağa yaslı (AI bloğu).
    pub fn lines([a, b]: [Line; 2]) -> Self {
        Self {
            rows: [vec![a], vec![b]],
            right: true,
            icon: None,
            bars: Vec::new(),
        }
    }

    pub fn with_icon(self, provider: Provider, rgb: u32) -> Self {
        Self {
            icon: Some(Icon {
                provider,
                rgb,
                badge: None,
                wave: None,
                counts: Default::default(),
            }),
            ..self
        }
    }

    /// Simge sayaçları; simge yoksa etkisiz.
    pub fn with_counts(mut self, counts: [(u8, u32); 3]) -> Self {
        if let Some(i) = &mut self.icon {
            i.counts = counts;
        }
        self
    }

    /// Antigravity 4-renk akış animasyonu fazı (`0..8`); `None` = tek renk `rgb`.
    pub fn with_wave(mut self, phase: u8) -> Self {
        if let Some(i) = &mut self.icon {
            i.wave = Some(phase);
        }
        self
    }

    /// Simgenin sağ altına küçük harf (hesap, ADR-0059); simge yoksa etkisiz.
    pub fn with_badge(mut self, badge: char) -> Self {
        if let Some(i) = &mut self.icon {
            i.badge = Some(badge);
        }
        self
    }
}

/// Sütun genişlikleri: iki satırın en genişi, önceki genişlikten (`keep`) dar olmaz. Sayılar değiştikçe
/// blok daralıp genişlemesin (yanındaki blok oynamasın) diye genişlik yalnız büyür.
pub fn columns(measured: [&[i32]; 2], keep: &[i32]) -> Vec<i32> {
    let n = measured[0].len().max(measured[1].len());
    (0..n)
        .map(|i| {
            let at = |v: &[i32]| v.get(i).copied().unwrap_or(0);
            at(measured[0]).max(at(measured[1])).max(at(keep))
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Monitor {
    Primary,
    Left,
    Right,
    /// Ortak `monitor` ayarının seçtiği monitörden farklı olan (birden çoksa ona en yakını);
    /// yalnız blok ayarında anlamlı. Başka monitör yoksa blok ortak monitöre döner.
    Other,
}

/// Alt ajan ayrıntı düzeyi (ADR-0068 Faz 1, `[ai] bubble_agents`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BubbleAgents {
    #[default]
    List,
    Steps,
    Count,
}

impl BubbleAgents {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Steps => "steps",
            Self::Count => "count",
        }
    }
}

/// İki konuşma balonu (ADR-0070).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bubble {
    /// Altta: fareyi geçirir, üzerine gelince saydamlaşır
    Working,
    /// Üstte: bekliyor / hata / bitti; tıklanır (`EV_BUBBLE`)
    Alert,
}

/// Dikkat balonunun yukarı kayması: alttaki balonla yatayda çakışıyorsa onun yüksekliği, yoksa 0; alttakini
/// iki yönde izler. `hold` (imleç dikkat balonunda): aşağı inmez, tıklanırken kaçmasın (ADR-0078).
pub fn lift(prev: i32, working_h: i32, overlap: bool, hold: bool) -> i32 {
    let h = if overlap { working_h } else { 0 };
    if hold { prev.max(h) } else { h }
}

/// `bubble_transparency` varsayılanı
const BUBBLE_TRANSPARENCY: u8 = 45;

/// Balon zemininin alfası. `working` değilse (bekliyor / hata / bitti) varsayılandan daha şeffaf olmaz (ADR-0069).
pub fn bubble_bg_alpha(transparency: u8, working: bool) -> u8 {
    let t = transparency.min(if working { 90 } else { BUBBLE_TRANSPARENCY });
    (255 * (100 - u32::from(t)) / 100) as u8
}

/// Yumuşak geçişin bir karesi: kalan farkın dörtte biri (hızlı başlar, yavaşlar), en az 4.
pub fn ease(cur: u8, target: u8) -> u8 {
    let diff = cur.abs_diff(target);
    let step = diff.div_ceil(4).max(4).min(diff);
    if cur < target { cur + step } else { cur - step }
}

/// `[ai]`: AI kullanım bloğu.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ai {
    pub enabled: bool,
    /// Bloğun monitörü; yoksa ortak `monitor`
    pub monitor: Option<Monitor>,
    /// Claude Code etkinlik balonu (ADR-0034)
    pub bubble: bool,
    /// Balon yazı boyu (pt); yoksa ortak `font_pt` (issue #101: 32 px taskbar'da küçük kalıyordu)
    pub bubble_pt: Option<f32>,
    /// Uzun satırlar: `S %8 · 2s14dk` (ADR-0080); varsayılan kısa `%8 · 2s`
    pub long_lines: bool,
    /// Ayrıntılı balon: plan adımı + son araç, daktilo / kayan yazı (ADR-0067)
    pub bubble_verbose: bool,
    /// Alt ajan ayrıntı düzeyi (ADR-0068 Faz 1): `list` / `steps` / `count`
    pub bubble_agents: BubbleAgents,
    /// Balon zemininin şeffaflığı, % (0–90; ADR-0069)
    pub bubble_transparency: u8,
    /// Gösterilen sağlayıcılar, soldan sağa değil sağdan sola dizilir (ilki sistem ızgarasına yakın)
    pub providers: Vec<Provider>,
    /// `side`: yan yana bloklar; `rotate`: tek blok, `rotate_sec` aralıkla dönüşümlü
    pub mode: AiMode,
    pub rotate_sec: u32,
    /// Antigravity "Gemini Models" havuzunu taskbar'da göster
    pub antigravity_gemini: bool,
    /// Antigravity "Claude and GPT models" havuzunu taskbar'da göster
    pub antigravity_claude_gpt: bool,
}

impl Default for Ai {
    fn default() -> Self {
        Self {
            enabled: true,
            monitor: None,
            bubble: true,
            bubble_pt: None,
            long_lines: false,
            bubble_verbose: false,
            bubble_agents: BubbleAgents::List,
            bubble_transparency: BUBBLE_TRANSPARENCY,
            providers: vec![Provider::Claude],
            mode: AiMode::Side,
            rotate_sec: 8,
            antigravity_gemini: true,
            antigravity_claude_gpt: true,
        }
    }
}

/// `[ai]` bölümündeki `key = value` satırını değiştirir (yoksa ekler); yorumlara dokunmaz.
/// Tray menüsü (görünüm / sağlayıcı) `taskbar.toml`'u bununla günceller.
pub fn set_ai_key(text: &str, key: &str, value: &str) -> String {
    let line = format!("{key} = {value}");
    let mut out: Vec<String> = text.lines().map(str::to_owned).collect();
    let is_header = |l: &str| l.trim_start().starts_with('[');
    let Some(start) = out.iter().position(|l| {
        let t = l.trim();
        t == "[ai]" || t.starts_with("[ai] ") || t.starts_with("[ai]\t") || t.starts_with("[ai]#")
    }) else {
        if !out.last().is_none_or(|l| l.is_empty()) {
            out.push(String::new());
        }
        out.push("[ai]".into());
        out.push(line);
        return out.join(
            "
",
        ) + "
";
    };
    let end = (start + 1..out.len())
        .find(|&i| is_header(&out[i]))
        .unwrap_or(out.len());
    let hit = (start + 1..end).find(|&i| {
        out[i]
            .split('=')
            .next()
            .is_some_and(|k| k.trim() == key && !out[i].trim_start().starts_with('#'))
    });
    match hit {
        Some(i) => out[i] = line,
        None => out.insert(start + 1, line),
    }
    out.join(
        "
",
    ) + "
"
}

/// `[sys]`: sistem ızgarası (ADR-0033). Eşik: değer ≥ uyarı → turuncu, ≥ kritik → kırmızı.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sys {
    pub enabled: bool,
    /// Bloğun monitörü; varsayılan `other` (ikinci monitör takılıysa orada, değilse AI'ın yanında)
    pub monitor: Option<Monitor>,
    /// CPU °C (ACPI termal bölge, PDH: +~4 MiB); kapalıysa hücre `—`
    pub cpu_temp: bool,
    /// CPU / GPU / MEM kullanımı (%)
    pub warn_pct: i32,
    pub crit_pct: i32,
    /// CPU / GPU sıcaklığı (°C)
    pub temp_warn_c: i32,
    pub temp_crit_c: i32,
    /// Disk sıcaklığı (°C)
    pub disk_warn_c: i32,
    pub disk_crit_c: i32,
    /// Görünen hücreler (ADR-0053, tray "Göstergeler ▸"); sütun = `SYS_CELLS` çifti (üst, alt), iki hücresi
    /// de kapalı sütun çıkar, tek kapalı hücre boş kalır (satırlar kaymaz)
    pub show_cpu: bool,
    pub show_cpu_c: bool,
    pub show_gpu: bool,
    pub show_gpu_c: bool,
    pub show_mem: bool,
    pub show_disk: bool,
    pub show_disk_c: bool,
    pub show_up: bool,
    pub show_down: bool,
    /// CPU hücresinin solunda çekirdek çubukları (ADR-0097)
    pub cores: bool,
    /// Kaldırılan akıllı yuvanın anahtarı (ADR-0099): eski dosya hata vermesin diye okunur, kullanılmaz
    pub smart: serde::de::IgnoredAny,
    /// Hücre sırası (ADR-0083): virgüllü ad listesi (`"cpu,cpu_c,…"`), ardışık çiftler bir sütun (üst, alt).
    /// İlk `SYS_SLOTS` hücre ızgarada; kalan yedek yuvada, çizilmez (ADR-0085)
    #[serde(deserialize_with = "de_order")]
    pub order: [SysCell; 9],
}

fn de_order<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[SysCell; 9], D::Error> {
    Ok(parse_order(&String::deserialize(d)?))
}

/// Bilinmeyen ve yinelenen ad atlanır, eksik hücreler varsayılan sırayla sona eklenir.
pub fn parse_order(s: &str) -> [SysCell; 9] {
    let mut out = Vec::with_capacity(SYS_CELLS.len());
    let mut named: Vec<SysCell> = s
        .split(',')
        .filter_map(|n| SYS_CELLS.into_iter().find(|c| c.name() == n.trim()))
        .collect();
    // ADR-0085 öncesi sıra: disk % sıcaklığın yuvasını alır, sıcaklık yedeğe geçer
    if !named.contains(&SysCell::Disk) {
        for c in named.iter_mut().filter(|c| **c == SysCell::DiskC) {
            *c = SysCell::Disk;
        }
    }
    for c in named.into_iter().chain(SYS_CELLS) {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    std::array::from_fn(|i| out[i])
}

/// `taskbar.toml` `[sys] order` değeri.
pub fn order_text(order: &[SysCell; 9]) -> String {
    order.map(SysCell::name).join(",")
}

/// Sistem ızgarası hücreleri, varsayılan sırayla: ardışık çiftler bir sütun (üst, alt); ilk `SYS_SLOTS`
/// tanesi 2×4 ızgara, sonrası yedek.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SysCell {
    Cpu,
    CpuC,
    Gpu,
    GpuC,
    Mem,
    Disk,
    Up,
    Down,
    DiskC,
}

/// Izgaradaki yuva sayısı (2×4)
pub const SYS_SLOTS: usize = 8;

pub const SYS_CELLS: [SysCell; 9] = [
    SysCell::Cpu,
    SysCell::CpuC,
    SysCell::Gpu,
    SysCell::GpuC,
    SysCell::Mem,
    SysCell::Disk,
    SysCell::Up,
    SysCell::Down,
    SysCell::DiskC,
];

impl SysCell {
    /// `order` listesindeki ad
    pub fn name(self) -> &'static str {
        &self.key()["show_".len()..]
    }

    /// `taskbar.toml` `[sys]` anahtarı
    pub fn key(self) -> &'static str {
        match self {
            SysCell::Cpu => "show_cpu",
            SysCell::CpuC => "show_cpu_c",
            SysCell::Gpu => "show_gpu",
            SysCell::GpuC => "show_gpu_c",
            SysCell::Mem => "show_mem",
            SysCell::Disk => "show_disk",
            SysCell::DiskC => "show_disk_c",
            SysCell::Up => "show_up",
            SysCell::Down => "show_down",
        }
    }
}

impl Sys {
    pub fn shows(&self, c: SysCell) -> bool {
        match c {
            SysCell::Cpu => self.show_cpu,
            SysCell::CpuC => self.show_cpu_c,
            SysCell::Gpu => self.show_gpu,
            SysCell::GpuC => self.show_gpu_c,
            SysCell::Mem => self.show_mem,
            SysCell::Disk => self.show_disk,
            SysCell::DiskC => self.show_disk_c,
            SysCell::Up => self.show_up,
            SysCell::Down => self.show_down,
        }
    }
}

/// Tray "Göstergeler ▸ Boyut" hazır yazı boyları (pt; `font_pt`)
pub const SIZES: [f32; 4] = [8.0, 9.0, 10.5, 12.0];

impl Default for Sys {
    fn default() -> Self {
        Self {
            enabled: true,
            monitor: Some(Monitor::Other),
            cpu_temp: true,
            warn_pct: 75,
            crit_pct: 90,
            temp_warn_c: 80,
            temp_crit_c: 90,
            disk_warn_c: 55,
            disk_crit_c: 65,
            show_cpu: true,
            show_cpu_c: true,
            show_gpu: true,
            show_gpu_c: true,
            show_mem: true,
            show_disk: true,
            show_disk_c: true,
            show_up: true,
            show_down: true,
            cores: true,
            smart: serde::de::IgnoredAny,
            order: SYS_CELLS,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Hangi monitörün taskbar'ı (C++ varsayılanı: en sağdaki)
    pub monitor: Monitor,
    /// Bildirim alanıyla aradaki boşluk (96 DPI px)
    pub gap_px: i32,
    /// Bildirim alanı olmayan (ikincil) taskbar'da sağdan ayrılan yer (96 DPI px)
    pub reserved_px: i32,
    /// Bir bloktaki sütunlar arası boşluk (96 DPI px)
    pub col_gap_px: i32,
    pub font: String,
    pub font_pt: f32,
    pub ai: Ai,
    pub sys: Sys,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            monitor: Monitor::Right,
            gap_px: 8,
            reserved_px: 110,
            col_gap_px: 4,
            font: "Segoe UI".into(),
            font_pt: 9.0,
            ai: Ai::default(),
            sys: Sys::default(),
        }
    }
}

impl Config {
    pub fn parse(s: &str) -> Result<Self, String> {
        toml::from_str(s).map_err(|e| e.to_string())
    }

    /// Dosya yoksa varsayılan.
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(s) => Self::parse(&s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// `%APPDATA%\LowMonitor\taskbar.toml`
pub fn config_path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join("LowMonitor")
        .join("taskbar.toml")
}

/// Monitör seçimi; `mons` = (sol kenar, birincil mi). `base`: ortak `monitor` ayarı (`Other` buna göre;
/// `base` de `Other` ise birincil sayılır). `Other` için başka monitör yoksa `None`.
pub fn pick(mons: &[(i32, bool)], sel: Monitor, base: Monitor) -> Option<usize> {
    let by_left =
        |rev: bool| (0..mons.len()).max_by_key(|&i| if rev { -mons[i].0 } else { mons[i].0 });
    match sel {
        Monitor::Right => by_left(false),
        Monitor::Left => by_left(true),
        Monitor::Primary => mons.iter().position(|m| m.1).or_else(|| by_left(false)),
        Monitor::Other => {
            let base = if base == Monitor::Other {
                Monitor::Primary
            } else {
                base
            };
            let b = pick(mons, base, base)?;
            (0..mons.len())
                .filter(|&i| i != b)
                .min_by_key(|&i| (mons[i].0 - mons[b].0).abs())
        }
    }
}

/// 96 DPI px → `dpi` px
pub fn scale(px: i32, dpi: u32) -> i32 {
    (px as i64 * dpi as i64 / 96) as i32
}

/// Göstergenin sağ kenarı (taskbar istemci x'i). `notify_left`: bildirim alanının sol kenarı
/// (istemci x'i); taskbar dışındaysa / yoksa sağdan `reserved` ayrılır. `widget_left`: Win11
/// "Widget'lar" düğmesinin sol kenarı; yalnız taskbar'ın sağ yarısında ve bildirim alanının
/// solundaysa sınır olur (ortalı taskbar'da düğme solda durur, çakışma yok).
pub fn anchor(
    width: i32,
    notify_left: Option<i32>,
    widget_left: Option<i32>,
    gap: i32,
    reserved: i32,
) -> i32 {
    let edge = match notify_left {
        Some(l) if l > 0 && l < width => l,
        _ => width - reserved,
    };
    let edge = match widget_left {
        Some(w) if w > width / 2 && w < edge => w,
        _ => edge,
    };
    edge - gap
}

#[cfg(test)]
mod tests {
    #[test]
    fn bubble_transparency() {
        let t = |s: &str| Config::parse(s).unwrap().ai.bubble_transparency;
        assert_eq!(t(""), 45);
        assert_eq!(t("[ai]\nbubble_transparency = 70"), 70);
        assert_eq!(bubble_bg_alpha(45, true), 0x8C); // eski sabit zemin
        assert_eq!(bubble_bg_alpha(0, true), 255);
        assert_eq!(bubble_bg_alpha(255, true), bubble_bg_alpha(90, true));
        // bekliyor / bitti: daha şeffaf olmaz, daha opak olabilir
        assert_eq!(bubble_bg_alpha(80, false), 0x8C);
        assert_eq!(bubble_bg_alpha(0, false), 255);
    }

    #[test]
    fn alert_bubble_lift() {
        assert_eq!(lift(0, 80, false, false), 0); // yan yana bloklar: kendi bloğunun hemen üstünde
        assert_eq!(lift(0, 80, true, false), 80);
        assert_eq!(lift(80, 60, true, false), 60); // alttaki alçalınca iner
        assert_eq!(lift(80, 0, true, false), 0); // alttaki kapandı → bloğa iner
        assert_eq!(lift(80, 60, false, false), 0);
        assert_eq!(lift(80, 0, false, true), 80); // imleç üstünde: kıpırdamaz
        assert_eq!(lift(80, 100, true, true), 100);
    }

    #[test]
    fn ease_reaches_target() {
        for (from, to) in [(255u8, 51u8), (51, 255)] {
            let (mut a, mut n) = (from, 0);
            while a != to {
                let next = ease(a, to);
                assert!(next.abs_diff(to) < a.abs_diff(to));
                (a, n) = (next, n + 1);
            }
            assert!((8..=16).contains(&n), "{n} kare"); // ~16 ms kareyle 130–260 ms
        }
        assert_eq!(ease(51, 51), 51);
    }

    #[test]
    fn ai_providers_config() {
        assert!(Provider::Gemini.mask().is_some());
        assert_eq!(Provider::Gemini.name(), "Antigravity");
        let c = Config::parse(
            "[ai]
providers = [\"claude\", \"gemini\"]
mode = \"rotate\"
rotate_sec = 5
bubble_pt = 11.5
bubble_verbose = true
antigravity_claude_gpt = false",
        )
        .unwrap();
        assert_eq!(c.ai.bubble_pt, Some(11.5));
        assert_eq!(Config::default().ai.bubble_pt, None);
        // ADR-0067: ayrıntılı balon isteğe bağlı, eski dosyalar bugünkü davranışta kalır
        assert!(c.ai.bubble_verbose && c.ai.bubble && !Config::default().ai.bubble_verbose);
        assert_eq!(c.ai.providers, [Provider::Claude, Provider::Gemini]);
        assert_eq!(c.ai.mode, AiMode::Rotate);
        assert!(c.ai.antigravity_gemini && !c.ai.antigravity_claude_gpt);
        let d = Config::default();
        assert_eq!(
            (d.ai.providers.as_slice(), d.ai.mode, d.ai.rotate_sec),
            (&[Provider::Claude][..], AiMode::Side, 8)
        );
        assert!(d.ai.antigravity_gemini && d.ai.antigravity_claude_gpt);
        assert!(
            Config::parse(
                "[ai]
providers = [\"bard\"]"
            )
            .is_err()
        );
    }

    #[test]
    fn set_ai_key_edits_in_place() {
        let t = "# not
[sys]
mode = 1
[ai]
# mode = \"side\"
mode = \"side\"
bubble = true
";
        let o = set_ai_key(t, "mode", "\"rotate\"");
        assert_eq!(
            o,
            "# not
[sys]
mode = 1
[ai]
# mode = \"side\"
mode = \"rotate\"
bubble = true
"
        );
        assert!(set_ai_key("", "mode", "1").contains(
            "[ai]
mode = 1"
        ));
        assert_eq!(
            set_ai_key(
                "[ai]
bubble = true
",
                "mode",
                "1"
            ),
            "[ai]
mode = 1
bubble = true
"
        );
        assert_eq!(
            set_ai_key("[ai] # not\nx = 1\n", "mode", "1")
                .matches("[ai]")
                .count(),
            1
        );
    }

    use super::*;

    #[test]
    fn monitor_pick() {
        let m = [(1920, false), (0, true), (-1280, false)];
        let r = Monitor::Right;
        assert_eq!(pick(&m, Monitor::Right, r), Some(0));
        assert_eq!(pick(&m, Monitor::Left, r), Some(2));
        assert_eq!(pick(&m, Monitor::Primary, r), Some(1));
        assert_eq!(
            pick(&[(0, false), (800, false)], Monitor::Primary, r),
            Some(1)
        );
        assert_eq!(pick(&[], Monitor::Right, r), None);
        // Other: ortak monitörden farklı, ona en yakın olan
        assert_eq!(pick(&m, Monitor::Other, Monitor::Right), Some(1));
        assert_eq!(pick(&m, Monitor::Other, Monitor::Left), Some(1));
        assert_eq!(pick(&m, Monitor::Other, Monitor::Primary), Some(2));
        assert_eq!(pick(&m, Monitor::Other, Monitor::Other), Some(2)); // taban birincil sayılır
        // bu PC: birincil 2560 (x=0) + solda dizüstü (x=-1920)
        let pc = [(-1920, false), (0, true)];
        assert_eq!(pick(&pc, Monitor::Other, Monitor::Right), Some(0));
        // tek monitör: başka yok
        assert_eq!(pick(&[(0, true)], Monitor::Other, Monitor::Right), None);
    }

    #[test]
    fn anchor_and_scale() {
        assert_eq!(anchor(1920, Some(1700), None, 8, 110), 1692);
        assert_eq!(anchor(1920, None, None, 8, 110), 1802);
        assert_eq!(anchor(1920, Some(2000), None, 8, 110), 1802); // taskbar dışı
        // widget: bildirim alanının solunda → sınır; solda (ortalı taskbar) / sağında → yok sayılır
        assert_eq!(anchor(1920, Some(1772), Some(1608), 8, 110), 1600); // arkadaşın PC'si
        assert_eq!(anchor(1920, Some(1772), Some(40), 8, 110), 1764);
        assert_eq!(anchor(1920, Some(1772), Some(1800), 8, 110), 1764);
        assert_eq!(scale(8, 144), 12);
        assert_eq!(scale(110, 96), 110);
    }

    #[test]
    fn sys_order_is_lenient() {
        let c = Config::parse("[sys]\norder = \"mem, nope,cpu,mem\"").unwrap();
        assert_eq!(
            c.sys.order[..3],
            [SysCell::Mem, SysCell::Cpu, SysCell::CpuC]
        );
        assert_eq!(parse_order(&order_text(&c.sys.order)), c.sys.order);
        assert_eq!(Config::parse("").unwrap().sys.order, SYS_CELLS);
    }

    #[test]
    fn sys_order_before_disk_usage() {
        let o = parse_order("mem,disk_c,cpu,cpu_c,gpu,gpu_c,up,down");
        assert_eq!(o[..2], [SysCell::Mem, SysCell::Disk]);
        assert_eq!(o[8], SysCell::DiskC);
        // yeni sırada sıcaklık ızgaraya alınmışsa yerinde kalır
        assert_eq!(
            parse_order("disk_c,disk")[..2],
            [SysCell::DiskC, SysCell::Disk]
        );
    }

    #[test]
    fn column_widths() {
        // sütun = iki satırın en genişi; önceki genişlikten daralmaz
        assert_eq!(columns([&[40, 10], &[30, 25]], &[]), [40, 25]);
        assert_eq!(columns([&[40, 10], &[30, 25]], &[50, 5]), [50, 25]);
        assert_eq!(columns([&[40], &[30, 25]], &[0, 0, 9]), [40, 25]);
        assert_eq!(columns([&[], &[]], &[]), Vec::<i32>::new());
        let g = Grid::lines([
            Line {
                text: "a".into(),
                rgb: 1,
            },
            Line {
                text: "b".into(),
                rgb: 2,
            },
        ]);
        assert!(g.right && g.rows[0].len() == 1 && g.rows[1][0].text == "b");
    }

    #[test]
    fn removed_smart_key_is_ignored() {
        let c = Config::parse("[sys]\nsmart = \"compact\"\nshow_gpu = false").unwrap();
        assert!(!c.sys.show_gpu);
    }

    #[test]
    fn sys_cells() {
        let c = Config::parse("[sys]\nshow_gpu = false\nshow_gpu_c = false").unwrap();
        assert!(!c.sys.shows(SysCell::Gpu) && c.sys.shows(SysCell::Cpu));
        assert!(SYS_CELLS.iter().all(|&x| Sys::default().shows(x)));
        let keys: Vec<_> = SYS_CELLS.iter().map(|c| c.key()).collect();
        assert!(
            keys.iter()
                .all(|k| Config::parse(&format!("[sys]\n{k} = false")).is_ok())
        );
    }

    #[test]
    fn config() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
        let c = Config::parse("monitor = \"primary\"\nfont_pt = 10.5").unwrap();
        assert_eq!((c.monitor, c.font_pt), (Monitor::Primary, 10.5));
        assert!(Config::parse("x = 1").is_err());
        let c = Config::parse("[sys]\nenabled = false\ntemp_crit_c = 95\n[ai]\nenabled = false")
            .unwrap();
        assert!(!c.sys.enabled && !c.ai.enabled);
        assert_eq!((c.sys.monitor, c.ai.monitor), (Some(Monitor::Other), None));
        let d = Config::parse("[sys]\nmonitor = \"primary\"\n[ai]\nmonitor = \"other\"").unwrap();
        assert_eq!(
            (d.sys.monitor, d.ai.monitor),
            (Some(Monitor::Primary), Some(Monitor::Other))
        );
        assert_eq!((c.sys.temp_crit_c, c.sys.temp_warn_c), (95, 80));
        assert!(Config::parse("[sys]\nx = 1").is_err());
        let missing = std::env::temp_dir().join("lowmon-test-yok-taskbar.toml");
        assert_eq!(Config::load(&missing).unwrap(), Config::default());
    }
}
