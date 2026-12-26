# ADR-0094 — Süreçler'de uygulama başına ağ kullanımı (Windows kaydı)

- **Durum:** Kabul (kullanıcı, 2026-12-26: "önce ekle, sonrasında anlık hıza da bakarız").
- **İlgili:** ADR-0089 ("süreç başına ağ yok" maddesinin yerine geçer), ADR-0031
- **Seçenekler:** (a) serviste ETW Kernel-Network sürekli dinlenir: yük trafikle artar, protokol değişir, UAC ister; (b) Windows'un kendi kaydı `ConnectionProfile.GetAttributedNetworkUsageAsync`: yönetici gerekmez, servis değişmez, anlık hız vermez.
- **Karar:**
  1. (b). `lowmon-ui` yalnız Süreçler sekmesi açıkken okur (`netuse.rs`); yeni bağımlılık yok (`windows` crate'ine `Networking_Connectivity`).
  2. Sütun "Ağ 24 sa" (indirme + gönderme, uygulama = exe adı), ayrıntıda ↓ / ↑ ayrı. Grup altı satırlarda boş.
  3. Kayıtlı tüm ağlar toplanır: bağlı olanlar 30 s'de bir, olmayanlar sekme açılınca bir kez (sonra saatte bir); sorgular paralel.
- **Sınırlar:** Windows kaydı 30–60 s gecikmeli; paketli (Mağaza) uygulamalar boş; aynı adlı exe'ler toplanır.
- **Sonraki:** anlık hız gerekirse ETW yalnız sekme açıkken; ayrı ADR.
