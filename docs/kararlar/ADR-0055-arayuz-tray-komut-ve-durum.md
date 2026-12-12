# ADR-0055: Arayüzden tray yönetimi — komut mesajı + istek üzerine durum dosyası
- Tarih: 2026-12-12
- Durum: Kabul (kullanıcı, 2026-12-12: "ayarları da komple tasarladığımız arayüzden yapabilelim. sağtık tray menüsündeki her şeyi oradan da yönetebilelim"; soru kartı "Komut mesajı + durum dosyası")
- İlgili: ADR-0054 (PC arayüzü), ADR-0030 (yükseltilmiş kopya), ADR-0046 (AI görünüm / sağlayıcı), ADR-0053 (gösterge özelleştirme)

## Bağlam
- Tray sağ tık menüsünün çoğu öğesi arayüzde yoktu: Windows ile başlat, alarm balonları, sessize al, sistem göstergesi hücreleri, AI görünüm / sağlayıcılar, sessionKey, Claude Code hook'ları, ses tekerleği, güncelleme, tanılama, firewall.
- Menü `TrackPopupMenu(TPM_RETURNCMD)` ile yerel `match`'te işleniyordu; dışarıdan tetiklenemiyordu.
- Arayüzden tray'e tek kanal `WM_RELOAD` idi (bit 0 AI + taskbar, bit 1 deck).
- `tray.toml` (balon, otomatik güncelleme) yalnız açılışta okunuyor. Başka süreç dosyayı yazarsa tray'in bellekteki değeri sonraki menü tıklamasında dosyayı ezerdi.
- Durum (AI kaynağı, güncelleme, telefon, ses) yalnız tray sürecinin belleğinde.

## Karar
1. **Komut:** `WM_TRAY_CMD = WM_APP+13`, wParam = menü komut ID'si. Tray menüdeki öğeyle aynı fonksiyonu çağırır (`command(hwnd, id)`; menü de bunu kullanır).
   - ID'lerin tek kaynağı `lowmon_core::tray::cmd`.
   - İzin listesi `remote_allowed`: çıkış, arayüzü aç ve AI raporu dışarıdan kabul edilmez.
2. **Durum:** `WM_TRAY_STATUS = WM_APP+14`, arayüz `SendMessageTimeout` ile gönderir. Tray dönmeden `%LOCALAPPDATA%\LowMonitor\tray-status.txt` dosyasını yazar (`anahtar\tdeğer`, atomik). Arayüz yalnız Ayarlar açıkken ve bir komuttan sonra ister; periyodik yazım yok.
   - Telefon token'ı dosyaya yazılmaz.
3. **Hangi kanal:**
   - Tray'in bellekte tuttuğu ya da kendisinin yazdığı ayarlar komutla gider: `tray.toml`, Run kaydı, ses, sessize alma, hücreler, AI görünüm / sağlayıcı, LAN. Böylece `tray.toml` için yeniden okuma biti gerekmez ve çakışma olmaz.
   - Form alanları (`ai.toml`, `taskbar.toml` sayıları, `deck.toml`) eskisi gibi dosya + `WM_RELOAD`.
4. Yeni bağımlılık yok. Protokol yalnız aynı kullanıcı oturumundaki iki süreç arasında; `lowdeck-proto` değişmez.

## Sonuçlar
- Arayüz Ayarlar'ı tray menüsünün tamamını kapsar; menü kısa yol olarak kalır.
- Aynı kullanıcıdaki herhangi bir süreç bu komutları gönderebilir. Etki menüyü tıklamakla aynıdır.
  - UAC (firewall) ve onay kutusu (güncelleme, issue) gerektirenler yine kullanıcıya sorar.
  - Aynı kullanıcı zaten ayar dosyalarını yazabildiği için yeni bir yetki açılmıyor.
- Tray kapalıyken komutlar boşa gider; arayüz "tray kapalı" gösterir.
- Durum dosyası istek anının görüntüsüdür; tray sonradan değişirse arayüz bir sonraki istekte görür.
