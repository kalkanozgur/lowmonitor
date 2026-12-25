# ADR-0086: Tepsi simgesi "okunur kademe"

- Durum: Taslak (gerçek görev çubuğunda gözle doğrulama bekliyor)
- Tarih: 2026-12-26

## Bağlam
İki düz çubuk küçük boyutta zor okunuyordu: hangisi CPU, sorun var mı, ajan çalışıyor mu belli değildi.
Yeni logo önerileri reddedildi; iki çubuk kalacak.

## Karar
- Çubuk başına 4 bölme (her biri %25), en üst dolu bölme yarım olabilir.
- RAM bölmeleri ortadan yarık: CPU'dan renk görmeden ayrılır.
- Renk çubuğun yüküne göre: <%60 tema rengi, ≥%60 sarı, ≥%75 turuncu, ≥%90 kırmızı; ≥%90'da bölmeler birleşir.
- AI çalışırken ortada mor çizgi; yanıp sönme / zamanlayıcı yok, simge veri ritminde (2 s) güncellenir.
- Bağlantı yokken boş çerçeveler ve kırmızı çarpı.
- Boyut `GetSystemMetricsForDpi(SM_CXSMICON)` (16–32 px).

## Elenenler
Yeni logolar (L, göz, nabız), yüksekliğe bağlı ısı merdiveni (yük %90 iken bölmelerin çoğu beyaz kalıyor),
C / R harfli çubuklar (16 px'te kalabalık).
