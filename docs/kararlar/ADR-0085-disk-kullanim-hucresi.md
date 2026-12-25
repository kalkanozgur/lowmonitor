# ADR-0085 — Sistem göstergesinde disk kullanımı hücresi

- **Durum:** Kabul (kullanıcı, 2026-12-26; konsey: DeepSeek, Hy4, MiMo, Muse, Flint (OpenCode), Gemini Hydrogen (agy), Opus, Claude denetmen)
- **İlgili:** ADR-0033, ADR-0083 (genişletir)
- **Bağlam:** Kullanıcıya disk sıcaklığı anlamsız geldi; anlık disk kullanımı istedi.
- **Karar:**
  1. Yeni hücre `disk` (`DISK: 12 %`): en meşgul fiziksel diskin aktif süresi, `IOCTL_DISK_PERFORMANCE` `IdleTime` / `QueryTime` farkı (Görev Yöneticisi "Disk %"). `lowmon-sensors`, 2 s. Renk eşikleri `warn_pct` / `crit_pct`. Alarm yok.
  2. Sıcaklık hücresi (`disk_c`) kalır; 9. yuva **yedek** (çizilmez), Ayarlar ▸ Hücre yerleşimi'nde sürükleyip ızgaraya alınır. Sıcaklık alarmı, geçmişi ve arayüz değeri değişmez.
  3. `order`'da `disk` yoksa `disk` `disk_c`'nin yerini alır.
  4. Servis, segment biçimi, pipe ve deck protokolü değişmez.
- **Alternatifler:** servisten `DiskIo` alanı (kayıt biçimi ve pipe değişir; şema okumada denetlenmiyor), 2×5 ızgara (taskbar genişler), doluluk hücresi (istenen o değil). Reddedildi.
- **Sonuç:**
  - (+) `disk %` geçmişe, telefona ve `lowmon-ui`'a gitmez; istenirse ayrı iş.
  - (−) NVMe'de aktif süre doygunluk değildir (741 MB/s ardışık yazmada %54).
  - (−) `show_disk` yazılmış bir `taskbar.toml`'u eski sürüm reddeder (`deny_unknown_fields`) ve taskbar ayarlarını varsayılana döndürür.
