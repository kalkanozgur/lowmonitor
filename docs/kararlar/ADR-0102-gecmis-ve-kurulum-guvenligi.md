# ADR-0102: Geçmiş ve kurulum güvenliği

- Tarih: 2026-12-27
- Durum: Kabul edildi (kullanıcı: "Düzelt ve PR aç"). ADR-0073 madde 2'nin yerine geçer; ADR-0063'ün release işini ikiye böler.
- İlgili: ADR-0028 (alarm), ADR-0031 (telefon sunucusu), ADR-0073, ADR-0074 madde 6, spek §5.5, §5.6, §8, §11

## Bağlam

Proje denetiminde (ChatGPT ve Gemini konseyi, bulgular kodda ve testle doğrulandı):

- ADR-0073'ün saat koruması yalnız ilk gün işliyordu: kaçan saatle açılan ilk dosya ertesi gün "en yeni kayıt" oluyor ve bütün gerçek geçmiş siliniyordu.
- Bozulan bir blok uzunluğu yarım yazmayla aynı görünüyor, arkasındaki sağlam bloklar kırpılıyordu.
- Servis ayarı yazılırken disk dolarsa `config.toml` boş kalabiliyor, sonraki "Kaydet" yalnız değişen alanı yazıyordu.
- Ölçüm gelmeyen süre alarm süresine sayılıyordu (ADR-0028: "sayaç ilerlemez").
- Kurulum, veri klasörünün sahibini denetlemiyordu.
- Release işi, derleme sırasında da depoya yazma yetkisi taşıyordu.

## Karar

1. **Saklama:** kayıtlar arasında `total_days`'ten (en az 30 gün) büyük bir boşluk varsa ve boşluktan sonra 7 günlük kayıt birikmediyse yaş, boşluktan önceki son güne göre ölçülür. Tur atlanmaz; özetleme ve silme o güne göre sürer.
2. **Bozuk segment:** `state.bin` segmentte bulunandan çok blok doğrulamışsa dosya kırpılmaz, karantinaya alınır (`.lwm.bad-N`) ve yeni segment açılır.
3. **Servis ayarı:** boş dosyaya kaydedilmez. Yazmadan önce yer ayrılır; disk doluysa eski içerik kalır.
4. **Alarm:** ölçümsüz geçen süre Pending ve Clearing sayaçlarına eklenmez.
5. **Kurulum:** `%ProgramData%\LowMonitor`, `logs`, `state` ve `config.toml` SYSTEM, Administrators ya da LocalService'e ait olmalı ve bağlantı (junction / symlink) olmamalı. Değilse `install`, servis kaydından önce hata verir.
6. **Telefon:** bir adres 60 saniyede 5 hatalı anahtar gönderirse süre dolana dek kabul edilmez; ayar yenilenince sayaç sıfırlanır. Geçmiş sorgusunun aralığı taşmaz.
7. **Release:** derleme salt okunur yetkiyle ayrı işte; yayın işi yalnız artifact'ı indirip sürümü açar (`dev` gibi).

## Sonuçlar

- 30 günden uzun kapalı kalan PC'de eski kayıtların silinmesi 7 günlük kullanım kadar gecikir (önceden bir gün).
- Saat 7 günden uzun süre yanlış kalırsa ya da sıçrama 30 günden kısaysa silme hâlâ olabilir.
- Karantinaya alınan günün kayıtları Geçmiş'te görünmez; dosya saklama süresi dolana dek durur.
- Kurucu `lowmon-svc install`'ı gizli çalıştırır: madde 5 reddederse kurulum servissiz biter ve neden görünmez. Elle `lowmon-svc.exe install` nedeni yazar.
- Release işi gerçek bir sürümle henüz çalışmadı; yayın adımları sahte `gh` ile denendi.
- Yapılmadı: telefon bağlantısını şifreleme (protokol değişikliği, ayrı karar).
