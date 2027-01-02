# ADR-0069: AI balonu şeffaflık ayarı ve üzerine gelince saydamlaşma
- Tarih: 2026-12-22
- Durum: Kabul (kullanıcı, 2026-12-22: "şeffaflık ayarı ekleyelim"; "üzerine gelince daha şeffaf olabilir"; "bitti ve cevap bekliyor gibi durumlardayken balon şeffaflaşmasın")
- İlgili: yerini ADR-0104 aldı; ADR-0053 §8'in sabit "zemin ~%55 opak" kısmının yerini alır; ADR-0056 (tıklama), ADR-0067 (ayrıntılı balon)

## Bağlam
Sabit ~%55 opak zemin altındaki yazıyı okutmuyor; ayrıntılı balon çalışırken solmadığından alanı sürekli kapatıyor.

## Karar
1. `taskbar.toml` `[ai] bubble_transparency`: zemin şeffaflığı %, 0–90, varsayılan 45 (eski görünüm). Yazı ve kenar etkilenmez. Ayarlar ▸ "AI balonu" ▸ "Balon şeffaflığı (%)".
2. "Çalışıyor" balonunun üzerine gelince balonun tamamı (yazı dahil) ~%20 opaklığa ~200 ms'lik yumuşak geçişle iner, imleç çıkınca aynı geçişle döner.
3. Bekliyor / hata / bitti ve deneme balonu üzerine gelince saydamlaşmaz; zemini varsayılandan (45) daha şeffaf olmaz, daha opak ayar geçerlidir.
4. Çalışırken balon fareyi geçirdiğinden (`WS_EX_TRANSPARENT`) fare olayı gelmez: imleç konumuna zaten dönen `TIMER_BLINK` tikinde (66 ms, yalnız çalışırken) bakılır. Fare kancası yok. Geçişi `TIMER_HOVER` (15 ms) çizer; yalnız geçiş sürerken kurulu.

## Sonuçlar
- Çalışırken tik başına bir `GetCursorPos` + `GetWindowRect`; CPU etkisi ölçülmedi. Boşta etki yok.
- Eski sürüm `bubble_transparency` anahtarını tanımaz (`deny_unknown_fields`): geri dönüşte satır silinmeli.
