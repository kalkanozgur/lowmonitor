//! Tray simgesi, ipucu ve alarm balonu.
use super::*;
use windows_sys::Win32::{
    Foundation::ERROR_TIMEOUT,
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject, GetDC, ReleaseDC,
    },
    UI::{
        Shell::{NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_WARNING},
        WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, ICONINFO},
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

/// 16×16 ARGB (üstten aşağı): solda CPU, sağda RAM çubuğu; bağlı değilse yalnızca iz.
/// Renkler uygulama paleti (`ai::color`): tema rengi, ≥%75 amber, ≥%90 kırmızı.
pub(super) fn pixels(bars: Option<(f32, f32)>, light: bool) -> [u32; N * N] {
    use lowmon_ai::usage::Level;
    let track = 0x6000_0000 | ai::color(Level::Dim, light);
    let mut px = [0u32; N * N];
    let level = |v: f32| match v {
        v if v >= 90.0 => Level::Critical,
        v if v >= 75.0 => Level::Warn,
        _ => Level::Normal,
    };
    for (x0, idx) in [(1usize, 0), (9, 1)] {
        let (v, c) = match bars {
            None => (0.0, 0),
            Some((cpu, _)) if idx == 0 => (cpu, 0xFF00_0000 | ai::color(level(cpu), light)),
            Some((_, ram)) => (ram, 0xFF00_0000 | ai::color(level(ram), light)),
        };
        // En az 1 px: %0 bile "bağlı" olarak görünsün
        let h = if bars.is_some() {
            ((v / 100.0 * N as f32).round() as usize).clamp(1, N)
        } else {
            0
        };
        for y in 0..N {
            for x in x0..x0 + 6 {
                px[y * N + x] = if y >= N - h { c } else { track };
            }
        }
    }
    px
}

fn make_icon(px: &[u32; N * N]) -> HICON {
    // SAFETY: bits DIB'in N*N*4 B'lık tamponunu gösterir; GDI nesneleri ikon oluşunca silinir.
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: N as i32,
            biHeight: -(N as i32),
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
        ptr::copy_nonoverlapping(px.as_ptr(), bits.cast::<u32>(), N * N);
        let mask_bits = [0u8; N * N / 8];
        let mask = CreateBitmap(N as i32, N as i32, 1, 1, mask_bits.as_ptr().cast());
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
        live.map(|l| (l.cpu as f32 / 100.0, pct(l.ram_kb, total))),
        lowmon_taskbar::light_theme(),
    );
    // Çubuklar aynıysa simge yeniden üretilmez, yalnız ipucu gider
    let same = msg == NIM_MODIFY && ICON_PX.get() == Some(px) && lock(&BALLOON).is_none();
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
