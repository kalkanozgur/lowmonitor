# ADR-0103: Yükleme iskeleti, başlık uyarısı ve arayüz bağlantısı

- Tarih: 2026-12-28
- Durum: Kabul edildi (kullanıcı isteği). ADR-0003'ün "loopback'te yeni istemci eskisini kapatır" kuralının ve ADR-0056'daki alarm bandının yerinin yerine geçer.
- İlgili: ADR-0031, ADR-0036, ADR-0054, ADR-0093, spek §9

## Bağlam

- Canlı ve Geçmiş, kayıt sorgusu dönene kadar boş grafik gösteriyordu.
- Bağlantı uyarısı ve alarm bandı sayfanın üstüne satır ekliyor, içerik kayıyordu. Her açılışta "Bağlanıyor…" satırı da aynı kaymayı yapıyordu.
- Bağlantı sebepsiz kopuyor gibi görünüyordu. `deck.log` (26, 27, 28 Aralık) nedeni gösterdi: PC'nin ağ adresi değişince telefon dinleyicisi yeniden açılıyor, o sırada arayüzün loopback bağlantısı da düşürülüyordu. Arayüz 1 s sonra geri geliyordu, ama 5 dakikalık grafik siliniyordu.
- Yükseltilmiş servis ayarı penceresi ile normal pencere aynı yuvayı kullandığı için birbirini düşürüyordu.
- Arka plan uygulaması kapanıp açılınca arayüz 30 s'ye kadar bekleyebiliyordu.

## Karar

1. **İskelet:** grafik verisi beklenirken ve gösterilecek eski veri yokken değer, lejant ve grafik yerinde iskelet durur. Yanıt, boş yanıt, kopma ve servisin durması onu bitirir; hiçbiri gelmezse 10 s'de biter. Boyutlar değişmez. İskelet durağandır.
2. **Eski veri silinmez, soluklaşır:** Geçmiş'te yeni aralık gelene kadar önceki grafik kendi ekseniyle kalır. Canlı'da veri kesilince sağ uçta "şimdi" yerine "son veri SS:DD" yazar.
3. **Uyarılar başlık satırında**, zilin solunda; sayfa kaymaz, uzun metin kısalır. Bağlantı uyarısı ve aktif alarm ayrı ayrı görünür. İlk bağlantı sürerken uyarı yoktur.
4. **Arka plan uygulaması kapalıysa** uyarıda "Başlat" vardır (yükseltilmiş pencerede yok).
5. **Loopback'te aynı anda 4 pencere**; doluysa yeni gelen reddedilir (en eskisi düşseydi hepsi sırayla kopup bağlanırdı).
6. **Ayar yeniden yüklenince** telefonlar düşer; arayüz yalnız anahtar değiştiyse düşer.
7. **Kopukken 2 s'de bir denetim:** arka plan uygulaması açılınca ya da port / anahtar değişince istemci hemen yeniden kurulur.
8. **Servis yokken** arka plan uygulaması 10 s yerine 2 s'de bir dener; aynı hata günlüğe bir kez yazılır.

## Sonuçlar

- Nabız animasyonu denendi ve bırakıldı: beş kartta 234 ms/s (tek çekirdeğin %23'ü). AI sayfasının iskeleti eskisi gibi animasyonlu.
- Canlı'da kota kartlarının altındaki tüketim satırının yeri hep ayrılır; tüketim verisi olmayan kullanıcıda orası boş kalır.
- Yapılmadı: arayüzün Canlı, Geçmiş ve Olaylar'ı doğrudan servisten okuması. Alarm listesi, sensörler ve AI yine arka plan uygulamasından gelmek zorunda; tahmin 250–500 satır. Bu karardaki düzeltmeler kopmaların bilinen nedenlerini giderdiği için ayrı karara bırakıldı.
