//! Tray simgesi, ipucu ve alarm balonu.
use super::*;
use windows_sys::Win32::{
    Foundation::ERROR_TIMEOUT,
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject, GetDC, ReleaseDC,
    },
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetSystemMetricsForDpi,
            SetThreadDpiAwarenessContext,
        },
        Shell::{NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_WARNING},
        WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, ICONINFO, SM_CXSMICON},
    },
};

pub(super) fn pct(part: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        (part as f32 * 100.0 / total as f32).min(100.0)
    }
}

pub(super) fn rate(bps: u64) -> String {
    if bps >= 1 << 20 {
        format!("{:.1} MB/s", bps as f32 / (1 << 20) as f32)
    } else {
        format!("{} KB/s", bps >> 10)
    }
}

/// `ai`: AI kısmı ana satırın hemen arkasına (issue #101: uzun alarm listesi 127 karakter sınırında onu kesmesin).
pub(super) fn tooltip(
    live: Option<Live>,
    total_kb: u64,
    alarms: &[String],
    phone: Option<&str>,
    ai: Option<&str>,
) -> String {
    let mut s: String = match live {
        None => tr(
            "LowMonitor: servise bağlı değil",
            "LowMonitor: not connected to the service",
        )
        .into(),
        Some(l) => format!(
            "CPU {:.0}% · RAM {:.0}% · ↓{}",
            l.cpu as f32 / 100.0,
            pct(l.ram_kb, total_kb),
            rate(l.rx_bps)
        ),
    };
    if let Some(a) = ai {
        s += &format!(" · AI {a}");
    }
    if let Some(p) = phone {
        s += &format!(" · 📱 {p}");
    }
    if !alarms.is_empty() && live.is_some() {
        s += &format!(" · ⚠ {}", alarms.join(", "));
    }
    s
}

/// `n`×`n` ARGB (üstten aşağı), "okunur kademe" (ADR-0086): solda CPU, sağda RAM (ortadan yarık),
/// dörder bölme. Yük rengi: ≥%60 sarı, ≥%75 turuncu, ≥%90 kırmızı ve bölmeler tek bloka birleşir.
/// Ortada mor çizgi: AI çalışıyor. Bağlı değilse boş çerçeveler ve kırmızı çarpı.
pub(super) fn pixels(n: usize, bars: Option<(f32, f32)>, light: bool, working: bool) -> Vec<u32> {
    // [normal, sarı, turuncu, kırmızı, mor]
    let [fg, yellow, orange, red, violet]: [u32; 5] = if light {
        [0x1A1A1A, 0xB58900, 0xE8590C, 0xD6182F, 0x8B2BE2]
    } else {
        [0xF4F4F4, 0xFFE14D, 0xFF8A1F, 0xFF3B4E, 0xC77DFF]
    };
    let solid = |c: u32| 0xFF00_0000 | c;
    let mut px = vec![0u32; n * n];
    // Koordinatlar 16'lık ızgarada; her boyutta tam piksele yuvarlanır.
    let at = |v: usize| (v * n + 8) / 16;
    let mut fill = |x0: usize, x1: usize, y0: usize, y1: usize, c: u32| {
        for y in y0..y1 {
            px[y * n + x0..y * n + x1].fill(c);
        }
    };
    const CELLS: [usize; 4] = [12, 8, 4, 0]; // alttan üste; yükseklik 3
    for (idx, x) in [0usize, 10].into_iter().enumerate() {
        let (left, right) = (at(x), at(x + 6));
        let Some(v) = bars.map(|b| if idx == 0 { b.0 } else { b.1 }) else {
            let c = 0x5900_0000 | fg;
            for y in CELLS {
                let (top, bottom) = (at(y), at(y + 3));
                fill(left, right, top, top + 1, c);
                fill(left, right, bottom - 1, bottom, c);
                fill(left, left + 1, top, bottom, c);
                fill(right - 1, right, top, bottom, c);
            }
            continue;
        };
        // RAM ortadan yarık: renk göremeden de CPU'dan ayrılır
        let parts = if idx == 0 {
            [(left, right), (left, left)]
        } else {
            [(left, at(x + 2)), (at(x + 4), right)]
        };
        let mut part = |y0, y1, c| {
            for (a, b) in parts {
                fill(a, b, y0, y1, c);
            }
        };
        let c = solid(match v {
            v if v >= 90.0 => red,
            v if v >= 75.0 => orange,
            v if v >= 60.0 => yellow,
            _ => fg,
        });
        if v >= 90.0 {
            part(0, at(15), c);
            continue;
        }
        // %0'da da alt satır dolu: "bağlı" olduğu görünsün
        let lit = (v / 25.0).max(0.01);
        for (k, y) in CELLS.into_iter().enumerate() {
            let (top, bottom) = (at(y), at(y + 3));
            part(top, bottom, 0x4000_0000 | fg);
            let f = (lit - k as f32).clamp(0.0, 1.0);
            if f > 0.0 {
                let h = ((f * (bottom - top) as f32).round() as usize).max(1);
                part(bottom - h, bottom, c);
            }
        }
    }
    if bars.is_none() {
        for d in 0..4 {
            for x in [6 + d, 9 - d] {
                fill(at(x), at(x + 1), at(6 + d), at(7 + d), solid(red));
            }
        }
    } else if working {
        fill(at(7), at(9), 0, at(15), solid(violet));
    }
    px
}

/// Kabuğun küçük simge boyutu (DPI'a göre 16–32 px); süreç DPI-farkında olmadığından iş parçacığı geçici yükseltilir.
fn icon_size() -> usize {
    // SAFETY: yalnız bu iş parçacığının DPI bağlamı değişir ve hemen geri alınır.
    unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let n = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem());
        SetThreadDpiAwarenessContext(old);
        n.clamp(16, 32) as usize
    }
}

fn make_icon(px: &[u32]) -> HICON {
    let n = px.len().isqrt();
    // SAFETY: bits DIB'in N*N*4 B'lık tamponunu gösterir; GDI nesneleri ikon oluşunca silinir.
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: n as i32,
            biHeight: -(n as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let dc = GetDC(ptr::null_mut());
        let mut bits = ptr::null_mut();
        let color = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        ReleaseDC(ptr::null_mut(), dc);
        if color.is_null() {
            return ptr::null_mut();
        }
        ptr::copy_nonoverlapping(px.as_ptr(), bits.cast::<u32>(), px.len());
        // 1 bpp maske satırları WORD hizalı
        let mask_bits = vec![0u8; n.div_ceil(16) * 2 * n];
        let mask = CreateBitmap(n as i32, n as i32, 1, 1, mask_bits.as_ptr().cast());
        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&ii);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

pub(super) fn notify(hwnd: HWND, msg: u32) {
    let live = *LATEST.lock().unwrap_or_else(|e| e.into_inner());
    let total = TOTAL_KB.get();
    let px = pixels(
        icon_size(),
        live.map(|l| (l.cpu as f32 / 100.0, pct(l.ram_kb, total))),
        lowmon_taskbar::light_theme(),
        ai::working(),
    );
    // Pikseller aynıysa simge yeniden üretilmez, yalnız ipucu gider
    let same = msg == NIM_MODIFY
        && ICON_PX.with_borrow(|p| p.as_ref() == Some(&px))
        && lock(&BALLOON).is_none();
    let icon = if same { ICON.get() } else { make_icon(&px) };
    // SAFETY: nid tam doldurulmuş; eski ikon kabuk yeni ikonu aldıktan sonra yok edilir.
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = icon;
        let phone = DECK.with_borrow(|d| d.as_ref().and_then(|d| d.hub.phone_name()));
        let ai = ai::short();
        let tip = tooltip(live, total, &lock(&ALARMS), phone.as_deref(), ai.as_deref());
        let tip: Vec<u16> = tip.encode_utf16().collect();
        let n = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..n].copy_from_slice(&tip[..n]);
        if let Some((info, text)) = lock(&BALLOON).take() {
            nid.uFlags |= NIF_INFO;
            nid.dwInfoFlags = if info { NIIF_INFO } else { NIIF_WARNING };
            for (dst, src) in [
                (
                    &mut nid.szInfoTitle[..],
                    if info {
                        tr("LowMonitor güncelleme", "LowMonitor update")
                    } else {
                        tr("LowMonitor alarmı", "LowMonitor alarm")
                    },
                ),
                (&mut nid.szInfo[..], &text),
            ] {
                let w: Vec<u16> = src.encode_utf16().collect();
                let n = w.len().min(dst.len() - 1);
                dst[..n].copy_from_slice(&w[..n]);
            }
        }
        if same {
            nid.uFlags &= !NIF_ICON;
        }
        let mut ok = Shell_NotifyIconW(msg, &nid) != 0;
        // Simge kabukta yok (oturum açılışında NIM_ADD düşmüş): yeniden eklenir. Zaman aşımı "yok" demek değil.
        if !ok && !same && msg == NIM_MODIFY && GetLastError() != ERROR_TIMEOUT {
            ok = Shell_NotifyIconW(NIM_ADD, &nid) != 0;
        }
        ICON_PX.set((ok && !icon.is_null()).then_some(px));
        let old = ICON.replace(icon);
        if !old.is_null() && old != icon {
            DestroyIcon(old);
        }
    }
}
