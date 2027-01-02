# ADR-0056: Takılan güvenlik istemi alarmı, elle alarm kapatma, beklerken tıklanabilir balon
- Tarih: 2026-12-13
- Durum: Kabul (kullanıcı, 2026-12-13: "active alarm firewall hep kalıyor … nasıl resetlicez", "ai bubble waiting for answer ve done gibi actionlarda tıklanabilir olsun"); ADR-0053 karar 8'in "balon her zaman tıklama geçirgen" kısmının yerini alır
- İlgili: balon tıklamasının yerini ADR-0104 aldı; ADR-0028 (alarm), ADR-0037 (ETW güvenlik istemi), ADR-0051 / ADR-0053 (balon), ADR-0055 (arayüz → tray komutu)

## Bağlam
- `firewall` alarmı pencere kapandıktan sonra da aktif kaldı: 2026-12-13 00:48'de `PickerHost.exe` çalışmıyordu, alarm sürüyordu. Servis kapanışı yalnız ETW bitiş olayından öğreniyor; olay kaybolursa alarm, aynı türden yeni bir istem açılıp kapanana dek kalıyordu. Olayın neden kaybolduğu kanıtlanmadı; olası neden ETW tamponunun küçük olması (4 KB × 2–4) ve derleme gibi yoğun süreç açılışı.
- Kullanıcının aktif alarmı elle kapatma yolu yoktu (yalnız servisi yeniden başlatma ya da ayarı kapatıp açma).
- ADR-0053 balonu her durumda tıklama geçirgen yaptı; kullanıcı yanıt beklerken ve bitince balona tıklayıp oturuma gitmek istiyor.

## Karar
1. **Servis:** açık istem süreçleri (PID) servis döngüsünde tutulur ve her tick'te yaşadıkları denetlenir; ölü süreç = kapanış. Açık istem yokken ek iş yok. ETW tamponu büyütülmez (Private Bytes bütçesi).
2. **Elle kapatma:** tray komutu `ALARM_DISMISS` (80): arayüzde alarm bandındaki ✕, Olaylar ▸ Kapat, tray Bildirimler ▸ "Aktif alarmları kapat". Aktif alarmların hepsini arayüz + telefon listesinden kaldırır. Alarm kapanıp yeniden oluşursa yine görünür. Olay kaydı ve alarm kuralı değişmez; liste tray belleğinde (tray yeniden başlayınca hâlâ süren alarm görünür).
3. **Balon:** bekliyor / bitti / hata durumunda tıklanabilir (sol tık = AI bloğu tıklamasıyla aynı: oturumu öne getirir, bitti / hata kaydını kapatır). Çalışırken tıklama alttaki pencereye geçer. Solma süreleri ADR-0053'teki gibi.

## Sonuçlar
- Bekliyor balonu görünürken arkasındaki alan tıklanamaz (balon kadar yer).
- LocalService başka kullanıcının sürecini açamaz: `OpenProcess` erişim reddi "yaşıyor", "böyle PID yok" "öldü" sayılır. PID hemen yeniden kullanılırsa alarm o süreç bitene dek sürer; elle kapatılabilir.
- `lowdeck-proto` değişmez: telefon boşalan `Alarms` listesini alır.
