# ADR-0049: Başlat menüsü başlatıcısı (`LowMonitor.exe`)
- Tarih: 2026-12-08
- Durum: Kabul (kullanıcı, 2026-12-08: soru kartlarıyla)
- İlgili: ADR-0038 (Inno Setup kurucusu), ADR-0041 (LAN seçimi), ADR-011 (`lowmon-net` ayrı süreç)

## Bağlam
Kurucu Başlat menüsüne hiç kısayol koymuyordu (`DisableProgramGroupPage=yes`, `[Icons]` yok). Tray oturum açılışında başlıyor ama kapatılınca ya da arayüze ulaşmak için menüden açacak bir giriş yok. Kullanıcı "LowMonitor" adlı, kurulu bileşenleri açan bir exe istedi; Windows 11 Başlat menüsünün "Utilities & Tools" kategorisinde görünmesini istedi.

## Karar
1. **Yeni küçük exe:** `tools/lowmon-launch`, bin adı `LowMonitor` (kullanıcı isteği; dosya adı kebab-case kuralına istisna). Yalnız `windows-sys`; pencere açmaz, işini yapıp çıkar.
2. **Açtıkları, sırayla:** `lowmon-tray.exe` (tek örnek: çalışıyorsa yeni kopya çıkar) → `lowmon-net.exe` yalnız `HKLM\Software\LowMonitor` `Lan` ≠ 0 ise (kayıt yoksa açık, kurucunun `LanOn`'u gibi) ve süreç çalışmıyorsa (tek örnek kilidi yok), gizli konsolla → `lowmon-ui.exe` (tek örnek: açıksa öne gelir). Olmayan bileşen atlanır.
3. **Servis:** kullanıcı yetkisiyle başlatılamaz; kurulu ve durmuşsa uyarı kutusu (dil: kullanıcı arayüz dili Türkçe ise Türkçe).
4. **Başlat menüsü:** `{autoprograms}\LowMonitor` (Programs kökü, tüm kullanıcılar). Kategori görünümü Windows'un otomatik sınıflamasıdır; kurucu "Utilities & Tools" kategorisini seçemez (doğrulanmadı: belgelenmiş bir yol bulunmadı).

## Sonuç
- (+) Tray kapatıldıysa ya da arayüz gerekiyorsa tek tık.
- (−) Repoda simge yok: kısayol varsayılan exe simgesiyle görünür (ayrı iş).
- (−) Kategori yerleşimi Windows'a bağlı.
- Spek §2 bileşen tablosu ve §11 kurulum bu PR'da güncellenir.
