# ADR-0088: Sade sağ tık menüsü

- Durum: Kabul (kullanıcı isteği, 2026-12-26; ADR-0055 ve ADR-0080'deki menü düzeninin yerine geçer)
- Tarih: 2026-12-26

## Bağlam
Menü ilk sürümden beri büyüdü: 9 alt menü, onların altında alt menüler. Tüm ayarlar artık arayüzde.

## Karar
Alt menü yok. Sakin günde 8 satır: Arayüzü aç, Süreçler, AI panosu, iki taskbar göstergesi, alarm susturma,
Ayarlar, Çıkış. Alarm kapatma, AI hatası + yenile ve güncelleme satırı yalnız gerektiğinde görünür.
Arayüzden gelen komut kimlikleri (`lowmon_core::tray::cmd`) aynı kalır.

Konsey: Claude Opus, 2 Gemini (helium, hydrogen), NIM modelleri, Claude (başkan).

## Elenenler
- Üstte CPU / RAM bilgi satırı: simge ve ipucu zaten gösteriyor.
- Orta tıkla susturma: fark edilmeden alarm susturulabilir.
