# ADR-0077 — Antigravity kotasında son değer

- **Durum:** Kabul (kullanıcı, 2026-12-25)
- **Bağlam:** ADR-0064 / 0065 kotayı yalnız Antigravity ya da `agy` açıkken okur; kapalıyken gösterge `S — / W —` olur. `agy` çoğunlukla kısa ömürlü alt ajan olarak çalıştırıldığı için değer neredeyse hiç görünmüyor.
- **Karar:**
  1. Son başarılı sonuç `%LOCALAPPDATA%\LowMonitor\ai\antigravity-last.tsv`'ye yazılır (yalnız havuz adı, yüzde, sıfırlanma, okunma anı, kaynak; belirteç yok). Canlı sonuç yoksa (boş ya da hata) bu değer gösterilir.
  2. Saklı değer yaşıyla görünür: `2 × refresh_sec`'ten eskiyse soluk; menüde ve AI sekmesinde "N dk önce". Sıfırlanma anı geçen pencere düşer.
  3. Antigravity hook'unun `Stop` olayından sonra, `agy` kapanmış olsa da `agy usage` bir kez daha çalıştırılır; `refresh_sec` (varsayılan 180 sn) sınırı aynı kalır. ADR-0065 madde 3 yalnız bu durum için değişir.
- **Alternatifler:**
  - Kapalıyken 15–30 dk'da bir `agy usage`: sürekli yük; reddedildi.
  - `agy.exe` sürecinin kapanışını izlemek: `agy usage` de `agy.exe` olduğu için kendini tetikleyebilir, kısa ömürlü süreç iki tur arasında kaçar; reddedildi.
  - SQLite / yeni bağımlılık: tek küçük dosya yeterli.
- **Sonuç:** Hook kurulu değilse yalnız madde 1–2 işler; değer son canlı okumadan kalır. Başka cihazdaki harcama sonraki canlı okumaya dek görünmez. Saklı değer varken sorgu hatası log'a yazılmaz, yalnız yaş büyür. Bağımlılık eklenmedi.
