# ADR-0080 — Hook'lar kendiliğinden kurulur; uzun satır ayarı

- **Durum:** Kabul (kullanıcı, 2026-12-25; konsey: Claude Opus, Claude Sonnet, `agy` Gemini Helium, Codex `gpt-6-luna`)
- **İlgili:** ADR-0051, ADR-0058, ADR-0074, ADR-0079
- **Bağlam:** Hook kurmak için menüde altı öğe vardı ve kurulumdan sonra elle tıklamak gerekiyordu. Kısa satırlar (ADR-0079) isteğe bağlı olmalı.
- **Karar:**
  1. Seçili = gösterilen sağlayıcılar (`[ai] providers`). Exe'nin yeni damgasıyla (yol + değişme zamanı) ilk açılışta ve sağlayıcı açılınca hook'ları yazılır; ajanın ayar klasörü yoksa yazılmaz.
  2. Menüden kaldırılan sağlayıcı `%LOCALAPPDATA%\LowMonitor\hooks.tsv`'ye yazılır ve otomatik kurulmaz.
  3. Menü: sağlayıcı başına tek onay kutusu.
  4. Codex güven onayı kullanıcıda; yazım değiştiğinde bildirim.
  5. `[ai] long_lines` (varsayılan kapalı): menü ve Ayarlar'da Kısa / Uzun.
- **Sonuç:** Kullanıcının ajan ayar dosyaları sormadan değişir (yalnız kendi girdilerimiz, ilk yazımda yedek). Bu karardan önce hook'u elle kaldırmış olan bir kez daha kurulmuş bulur. Dev ve kurulu tray arasında geçiş hook yolunu çalışan exe'ye çevirir.
