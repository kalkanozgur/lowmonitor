# ADR-0082 — AI simgelerinde oturum sayaçları

- **Durum:** Kabul (kullanıcı isteği, 2026-12-25; konsey: 2 OpenCode, Gemini Helium, GPT-6 Luna, Opus 5.5, Claude denetmen)
- **İlgili:** ADR-0051, ADR-0059, ADR-0079, ADR-0081
- **Karar:**
  1. Simgenin üstünde üç sabit yuva: süren (sarı) · soru bekleyen (turuncu) · biten ama tıklanmamış (yeşil). 0 çizilmez; 9'dan büyüğü 9. Rakamlar yanıp sönmez, blok genişlemez.
  2. Sayım yalnız bellekteki oturumlardan; "bugün toplam biten" yok (kalıcı sayaç ister). Araç hatası "süren" sayılır, API hatası sayılmaz.
  3. Claude hesap blokları kendi oturumlarını sayar; Antigravity yalnız ilk havuz bloğunda.
- **Alternatifler:** üçüncü metin satırı (48 px çubuğa sığmaz), simgenin altı (hesap rozetiyle çakışır). Reddedildi.
- **Sonuç:** Simgenin üstünde yer yoksa (büyük yazı boyu) rakamlar simgeye biner. 125 / 150 % DPI'da denenmedi.
