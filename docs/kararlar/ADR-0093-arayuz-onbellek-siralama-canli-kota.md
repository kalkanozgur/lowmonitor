# ADR-0093 — AI sekmesi açılışı, Geçmiş kart sırası, Canlı'da AI limitleri

- **Durum:** Kabul (kullanıcı isteği, 2026-12-26; ekranda henüz onaylanmadı).
- **İlgili:** ADR-0032 (Canlı AI bandının yerine geçer), ADR-0054, ADR-0084
- **Sorun:** AI sekmesi geç doluyordu (Claude dışı token satırları her açılışta yüzlerce MB SQLite'tan yeniden okunuyordu); Geçmiş kart sırası sabitti; Canlı yalnız Claude limitini gösteriyordu.
- **Karar:**
  1. Ayrıştırılan token satırları `%LOCALAPPDATA%\LowMonitor\ai\ledger-cache-v1.json`'a yazılır (dosya damgası değişince yeniden okunur; boş `-wal` damgaya girmez). Ayrıştırma değişirse dosya adındaki sürüm artar.
  2. Kota kartları raporu beklemez (saklı değer, ardından canlı sorgu). Rapor gelene dek sayfada iskelet görünür.
  3. Geçmiş'te kart başlığından sürüklemek iki kartın yerini değiştirir; sıra `ui-state.txt` > `hist`. Kısa tık büyütür.
  4. Canlı'da Claude bandı yerine AI sekmesinin kota kartları (tüm sağlayıcılar); tıklayınca AI sekmesi. Altında tüketim hızı ve okuma notu.
- **Sonuç:** Canlı bandındaki "limite kalan süre" metni kartın notuna taşındı. Arayüz kapanırken Geçmiş odağı saklanmaz (değişmedi).
