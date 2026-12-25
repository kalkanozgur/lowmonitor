# ADR-0081 — OpenCode: geçici etkinlik simgesi

- **Durum:** Kabul (kullanıcı, 2026-12-25; konsey ADR-0080 oturumu)
- **İlgili:** ADR-0070, ADR-0078, ADR-0080
- **Bağlam:** OpenCode çoğunlukla başka ajanlardan alt ajan olarak çağrılıyor; kota verisi yok.
- **Ölçüm (2026-12-25, OpenCode 1.19.6, `opencode run`):** eklenti `session.status` `busy` → `idle` ve `session.idle` alıyor; süreç Claude'dan açılınca `CLAUDECODE` görünüyor.
- **Karar:**
  1. Tray `~/.config/opencode/plugins/lowmon.js` yazar (klasör varsa; ADR-0080 kuralları, menüde kutu). Eklenti olayları `lowmon-hook.exe opencode`'a yollar; alt oturumlar sayılmaz.
  2. Yalnız yan yana görünümde, yalnız OpenCode oturumu varken, barın en dış ucunda simge bloğu (`opencode.a8`, metinsiz); çalışırken şeftali nabzı.
  3. Bitince (alt ajan ya da elle) yeşil "bitti" simgesi ve balonu 20 sn kalır, sonra ikisi de kalkar; tıklama beklenmez (kullanıcı, 2026-12-25).
- **Alternatifler:** sabit rozet (konseyde Gemini; boşken yer kaplar), üst ajana küçük rozet (çağıranı eşlemek gerekir), DB yoklama (gecikmeli). Reddedildi.
- **Sonuç:** Simge belirip kalkarken gösterge pencereleri yeniden kurulur (kısa kırpışma olabilir). Gösterme gecikmesi ve bekletme yok. `idle` gelmeden ölen süreçte simge 10 dk sonra düşer. `opencode.a8` elle çizildi, resmi logo değil.
