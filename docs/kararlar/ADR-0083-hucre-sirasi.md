# ADR-0083 — Sistem göstergesi hücre sırası

- **Durum:** Kabul (kullanıcı, 2026-12-25; konsey: 2 OpenCode, Gemini Helium, GPT-6 Luna, Opus 5.5, Claude denetmen)
- **İlgili:** ADR-0053 (genişletir), ADR-0055
- **Karar:**
  1. `taskbar.toml` `[sys] order`: virgüllü ad listesi (`cpu,cpu_c,gpu,gpu_c,mem,disk_c,up,down`); ardışık çiftler bir sütun. Bilinmeyen / yinelenen ad atlanır, eksikler sona eklenir.
  2. Düzenleme Ayarlar'daki 2×4 önizlemede: sürükle-bırak ya da iki tık ile yer değiştirme, "Varsayılan". Hemen uygulanır (hücre anahtarları gibi), "Kaydet" beklemez.
  3. Aç/kapa anahtarları (`show_*`) ve tray menüsü değişmez.
- **Alternatifler:** görev çubuğunda doğrudan sürükleme (explorer alt penceresi, takılma riski), Slint `DragArea` (sürüm yükseltme ister). Reddedildi.
- **Sonuç:** `order` yazılmış bir dosyayı eski sürüm reddeder (`deny_unknown_fields`) ve taskbar ayarlarını varsayılana döndürür.
