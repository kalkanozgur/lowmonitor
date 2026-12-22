# ADR-0073: Saklama ve kayıt güvenliği
- Tarih: 2026-12-22
- Durum: Kabul (konsey 4/4; kullanıcı, 2026-12-22: "üçü onaylıyosa uygula")
- İlgili: ADR-0027 (ReloadConfig), ADR-0028 (sistem olayları), spek §5.5–5.6

## Bağlam
Konseyin 4. serisinde geçmişi geri dönüşsüz silebilen iki yol bulundu (kodda doğrulandı, canlıda görülmedi):
- `config.toml` açılışta okunamaz ya da ayrıştırılamazsa varsayılan 7/30 gün geçerli oluyordu. `total_days = 365` kullanan biri dosyada yazım hatası yapıp PC'yi yeniden başlatınca 30 günden eski her şey silinirdi.
- Saat 30 günden fazla ileri kaçarsa (BIOS pili, elle) bütün günler "süresi dolmuş" sayılıyordu.

Ayrıca saat geri alınınca örnekler gelecekteki günün dosyasına yazılmaya devam ediyor, elektrik kesintisinde `state.bin` segmentten ileride kalabiliyordu.

## Karar
1. Ayar dosyası **yoksa** varsayılan geçerlidir. Okunamaz ya da hatalıysa diğer varsayılanlar kullanılır ama saklama süresi sınırsızdır: ayar düzelene dek silme ve özetleme durur (`config_invalid` olayı).
2. Bugünden önceki en yeni segment `total_days`'ten eskiyse o saklama turu atlanır.
3. Örnek, açık segmentin gününden 1 saatten fazla gerideyse doğru günün dosyasına dönülür; alarm süreleri sıfırlanır.
4. Blok, `state.bin` yazılmadan önce diske zorlanır (`sync_data`, dakikada bir).
5. Açılış boşluğunun nedeni süre eşiğiyle değil, PC'nin son kayıttan sonra açılıp açılmadığıyla belirlenir (`Boot` / `Paused`).

## Sonuçlar
- Ayar bozuk kaldıkça kayıt ~2,5 MB/gün büyür.
- 30 günden uzun kapalı kalan PC'de silme bir gün gecikir. 30 günden kısa saat sıçramasında kısmi silme hâlâ olabilir.
- Boş `config.toml` geçerli sayılır; madde 1 onu kapsamaz.
- Ölçüm (`sync_data`, 1,8 KB, sistem diski, 40 deneme): ortanca 1,2 ms, en çok 8,5 ms. Dönen diskte ölçülmedi.
