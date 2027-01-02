# ADR-0106: Ayarlar sayfası: 5 kategori, tek kart, hemen uygulama

- Tarih: 2027-01-02
- Durum: Kabul (kullanıcı, 2027-01-02: düzen, anında uygulama, kaldırılanlar ve iki davranış değişikliği taslak görselleriyle onaylandı)
- Değiştirdiği: ADR-0092 madde 2 ve 3; ADR-0055'in "Kaydet" çubuğu. Kalanları geçerli

## Sorun
- 7 kategori; "Taskbar göstergeleri" ~1725 px, "AI kullanımı" ~1575 px. Her satır ayrı kart, ilgisiz ayarlar yan yana.
- Aynı ayar iki yerde (ızgara + 9 "Hücre:" satırı; iki Antigravity durumu), aynı klasör dört düğmede.
- İki kaydetme davranışı: tray anahtarları hemen, dosya alanları Kaydet ile.
- Ses anahtarı kaydedilmiyor, tray yeniden başlayınca dosyadaki değere dönüyordu.

## Karar
1. **Kategoriler:** Genel, Taskbar, AI, Telefon, Sistem. Pencere darsa (sayfa < 640 px) kategoriler üstte çip olur.
2. **Kart:** grup başına tek kart, satırlar arasında ince çizgi. Kapalı özelliğin alt ayarları gizlenir. Arama ve "Gelişmiş" bölümü yok.
3. **Hemen uygulama:** Kaydet çubuğu kalktı. Sayılar Enter'da, odak çıkınca, kategori ya da sekme değişince ve pencere kapanınca yazılır. Geçersiz değer eski hâline döner; şeritte ayarın adı ve aralığı yazar. Yükseltilmiş servis penceresinde Kaydet kalır.
4. **Sayfadan kalkanlar** (kayıtlı değer silinmez):
   - 9 "Hücre:" satırı: ızgara klavyeyle de çalışır (ok, Boşluk / Enter, Shift+ok).
   - "Alarmları 1 saat sustur": tray menüsünde durur.
   - "Rapor oturumu" (`ai.toml` `report_sessions`, yalnız telefon raporunu etkiler) ve ortak "Monitör" (`taskbar.toml` `monitor`): yalnız dosyadan, geçerli kalır.
   - İkinci Antigravity durumu, `ai.toml` / `deck.toml` / `lowvolume.toml` / günlük satırları, ikinci rapor düğmesi: tek satırda birleşti.
5. **Ses anahtarı kalıcı:** `lowvolume.toml` `[general] enabled`'a yazılır.
6. **Izgara:** kapalı hücre ızgara içinde taşınınca kapalı kalır; yalnız yedek yuvadan gelen kapalı hücre açılır.
7. **Tray komutları:** dosya başına aç / yeniden yükle komutları (5, 6, 7, 21, 22, 41, 42) kalktı; `RELOAD` (11) hepsini yeniler, `DIR` (36) klasörü açar. Arayüzsüz menü de bu ikisini kullanır.

## Gerekçe
7 üyeli konsey (3 Gemini, 1 ChatGPT, 1 Sonnet, 2 OpenCode modeli) üç tur: yapı, görünüm ve metin, son eleştiri. İddialar koda karşı denetlendi.
- CPU sıcaklığı anahtarı "CPU °C" hücresiyle birleşmedi: Canlı, Geçmiş ve telefon da okuyor.
- Sınırlar Taskbar'da kaldı ama °C uyarısının alarm da verdiği yazıyor.

## Sonuç
Taskbar ~1230 px, AI ~705 px.
