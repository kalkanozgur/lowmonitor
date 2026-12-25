# ADR-0084 — AI panosu ve sağlayıcılar arası token defteri

- **Durum:** Taslak (kullanıcı isteği, 2026-12-25; ekran onayı bekliyor). Konsey: 2 Gemini (Helium, Hydrogen), 2 ChatGPT (Luna, Terra), Opus, 2 OpenCode, Claude denetmen.
- **İlgili:** ADR-0032, ADR-0054 (AI sayfasını değiştirir), ADR-0064, ADR-0066, ADR-0081
- **Bağlam:** AI sekmesinde Antigravity ve Codex için token verisi yoktu; grafikler 3–4 kalın sütundu; proje toplamları aralık yerine oturum bütününü sayıyordu.
- **Karar:**
  1. `lowmon-ai::ledger`: her kaynak `Use {zaman, sağlayıcı, proje, model, oturum, girdi, önbellek okuma/yazma, çıktı}` satırına iner. Claude: döküm kovaları (önbellek biçimi v5). Codex: `~/.codex/sessions` `token_count` farkları. Antigravity: konuşma `.db`'lerinde `gen_metadata` protobuf'u (`1.4.{2,3,5}`, `1.19`; belgesiz, tersine mühendislik). OpenCode: `opencode.db` `session` tablosu.
  2. SQLite: Windows'un `winsqlite3.dll`'i, salt okunur; yeni bağımlılık yok. Yalnız sayaç, model, zaman ve klasör okunur.
  3. Tek sayfa: sağlayıcı ve aralık (24 sa / 7 g / 30 g) süzgeç; kota kartları, yığılmış sütun, proje, model, ısı haritası, oturumlar.
  4. Menü: Canlı, Geçmiş, Süreçler, AI; Olaylar sağ üstteki zilde (aktif alarm sayısı).
- **Alternatifler:** sağlayıcı alt sekmeleri (boş görünüyor), SQLite crate'i (boyut), zil çekmecesi (sayfa yeterli). Reddedildi.
- **Sonuç / sınırlar:** Antigravity biçimi değişirse o sağlayıcı boş kalır. Antigravity üretim zamanı adım zamanlarından orantılı tahmin. OpenCode'da tur zamanı yok: oturum, son güncellendiği ana yazılır. "Efektif" Claude ağırlıklarıdır; sağlayıcılar arası karşılaştırma yaklaşıktır.
