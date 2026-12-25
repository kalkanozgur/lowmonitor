# ADR-0079 — Codex etkinliği ve kısa taskbar satırları

- **Durum:** Kabul (kullanıcı, 2026-12-25; konsey: Claude Opus, `agy` Gemini Helium, opencode ×2)
- **İlgili:** ADR-0047 (Codex), ADR-0045 (satır biçimini değiştirir), ADR-0066, ADR-0078
- **Bağlam:** ChatGPT uygulaması (Codex) kuruldu; kotası görünüyor, etkinliği görünmüyor. Üç sağlayıcıyla bar fazla uzadı.
- **Karar:**
  1. `~/.codex/hooks.json`'a `lowmon-hook.exe codex` girdileri (menüden, isteğe bağlı); başkalarının girdileri korunur. `PermissionRequest` → bekliyor; `CLAUDECODE` altında `Stop` → `SessionEnd`. Güven onayını kullanıcı Codex'te verir.
  2. Güncelleme (kullanıcı, 2026-12-25): yeşil nabız soluk kaldı; simge artık Claude ile aynı sarı yanıp sönme. `SessionEnd` "bitti"yi silmez.
  - Simge: ChatGPT uygulamasının tepsi simgesinden 64×64 `chatgpt.a8`; çalışırken `#10A37F` ↔ `#5CF2C8` nabzı (mevcut 4 Hz zamanlayıcı; kullanıcı ekranda denedikten sonra, 2026-12-25). Maske küçük boyutta seçilsin diye 1 px kalınlaştırıldı.
  3. Taskbar satırı etiketsiz, tek birimli geri sayım: `%8 · 2s` / `%51 · 3g` (üst kısa, alt uzun pencere). Tam biçim arayüzde kalır.
- **Alternatifler:** yalnız yüzde (konsey çoğunluğu; geri sayım kayboluyordu ve balonda hover ayrıntısı yok), dönüşümlü görünümü varsayılan yapmak, simgeyi döndürmek. Reddedildi.
- **Sonuç:** Satırların anlamı konumdan okunur. Codex hook biçimi belgeden alındı, gerçek Codex ile doğrulanmadı.
