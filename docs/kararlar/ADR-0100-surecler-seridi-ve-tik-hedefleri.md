# ADR-0100: Süreçler şeridi sabit hücreli, tık hedefleri

- Tarih: 2026-12-26
- Durum: Kabul edildi (ADR-0087'nin varsayılanını ve ADR-0089'un üst şeridini günceller)

## Bağlam

Kullanıcı: taskbar'daki sistem göstergesine tıklayınca Canlı, tepsi simgesine tıklayınca Süreçler açılsın. Süreçler'in üst şeridi değerler değiştikçe sağa sola oynuyor; GPU CPU'nun sağında, pil en sağda olsun, pil %100 iken W görünsün; "Committed" ne demek, yerine daha iyisi olabilir mi?

## Karar

- Sistem göstergesine tık `--live` ile her zaman Canlı'yı açar (önceden açık pencerenin son sekmesi kalıyordu).
- Tepsi simgesine sol tıkın varsayılanı Süreçler. Dosyada yazılı seçim geçerli kalır; "arayüzü aç" eski varsayılan olduğu için dosyaya yazılmıyordu, bu seçimdekiler de Süreçler'e geçer (Ayarlar > Genel'den geri alınır).
- Şeritte hücre genişliği metinden değil sabit paydan gelir. Sıra: CPU, GPU, bellek, diske taşan bellek, disk, ağ, pil. Dar listede önce diske taşan bellek (< 900 px), sonra pil (< 740 px) gizlenir.
- "Kaydedilen" (commit) kalktı: programların ayırttığı toplam bellektir, gerçek kullanımı göstermez. Yerine takas dosyasında duran bellek (`EnumPageFilesW`): RAM yetmeyince diske taşınan miktar.
- Dolu pil prizdeyken akım 0'dır, pilin gücü hep `0 W` olurdu. Bu durumda etiket `Pil 100 %`, değer işlemci paketinin gücü: `CPU 18 W`. Kaynak Windows enerji sayacı (EMI v2, RAPL PKG kanalı): PDH ve yönetici izni yok. Sayaç yoksa `100 %`.

## Sonuçlar

- `CpuPower`: açılış ~1 ms, okuma 30–60 µs (5 okumanın biri 7,3 ms), yalnız Süreçler açıkken 2 s'de bir. Tüm bilgisayarın değil yalnız işlemcinin gücüdür.
- Çok uzun disk / ağ değerleri dar pencerede üç noktayla kesilir.
