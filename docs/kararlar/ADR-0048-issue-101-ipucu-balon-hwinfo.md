# ADR-0048: Giriş hatası ipucu, tıklanabilir bekleme balonu, HWiNFO CPU °C (issue #101)
- Tarih: 2026-12-08
- Durum: Kabul (kullanıcı, 2026-12-08: soru kartlarıyla)
- İlgili: ADR-0033 (CPU °C: ACPI termal bölge), ADR-0034 (etkinlik balonu, hook güvenli özeti), issue #101

## Bağlam
Issue #101 (v1.4.2, Ryzen 5 3600X, ASUS TUF B450M-PLUS) üç sorun bildirdi:
1. OAuth token süresi dolunca taskbar'da yalnız `S— W—`; sebep yalnız `deck.log`'da.
2. Hook kurulumundan sonra balon gelmiyor sanılıyor: açık oturumlar yeni hook'u görmüyor, balon 32 px taskbar'da küçük.
3. Termal bölgesi olmayan kartlarda (`\Thermal Zone Information` yok, PDH `c0000bb8`) CPU °C hep `—`.
Kullanıcı ayrıca istedi: "bekliyor" balonuna tıklayınca o Claude oturumunun penceresi öne gelsin.

## Karar
1. **Giriş hatası görünür olur:** sorgu hatasında tray tooltip'inin AI kısmı yüzdeler yerine `⚠ <hata>` gösterir ve ana satırın hemen arkasına gelir (127 karakter sınırında alarm listesi onu kesmesin); OAuth giriş hatasında (giriş yok / süresi dolmuş / reddedildi / yenileme) AI bloğunun simgesi turuncu ve menüde "terminalde `claude` çalıştırın" ipucu. Diğer hatalar (ağ, HTTP, Codex okuyucusu) simgede gri kalır (ADR-0047 §5). Tray, CLI açıkken token'ı yine yenilemez (`may_refresh` aynı).
2. **Kurulum geri bildirimi:** hook kurulunca AI bloğunun üstünde 10 s'lik deneme balonu (balonda gerçek etkinlik varsa üstüne yazılmaz); balon kapalı / blok gizliyse mesaj bunu söyler. `taskbar.toml` `[ai] bubble_pt` balon yazı boyunu ayrı ayarlar (yoksa `font_pt`). Solma süresi 10 s kalır (kullanıcı).
3. **Tıklanabilir bekleme balonu:** `lowmon-hook` yalnız `Notification` ve `PreToolUse`/`AskUserQuestion` olaylarında ata süreç zincirini yürür (en çok 12 adım, `explorer.exe`'de durur) ve görünür, sahipsiz ilk üst düzey pencerenin tutamacını `"hwnd"` alanıyla ekler. Tray oturum başına son tutamacı tutar; balon "bekliyor" iken `WS_EX_TRANSPARENT` kalkar, sol tık pencereyi (`IsWindow` + görünürlük doğrulamasından sonra) geri yükleyip öne getirir. Diğer durumlarda balon fareyi eskisi gibi geçirir.
   - ADR-0034 güvenli özet ilkesi korunur: tutamaç bir sayı; komut, yol, ileti metni yine gönderilmez.
4. **CPU °C yedeği: HWiNFO paylaşılan belleği**, yalnız ACPI termal bölge değer vermezse, ayarsız (kullanıcı seçimi "yalnız ACPI yoksa, otomatik"). `Global\HWiNFO_SENS_SM2` salt okunur açılır, her okumada kapanır (HWiNFO kapanınca eski değer kalmaz). Satır: `CPU (Tctl/Tdie)`, yoksa `CPU Package` (özgün etiket, dilden bağımsız); °F → °C; -20..150 dışı atılır. Okuma eşlenen bölge boyuyla (`VirtualQuery`) sınırlanır, başlıktaki boyutlara güvenilmez. Kaynak: issue'daki katkı yaması (yeniden yazıldı, saf ayrıştırıcı + birim testi).

## Sonuç
- (+) Termal bölgesiz AMD kartlarda HWiNFO açıksa CPU °C görünür; HWiNFO yoksa davranış aynı.
- (+) Bekleyen oturuma tek tıkla dönülür (Windows Terminal, VS Code, Claude masaüstü).
- (−) HWiNFO ücretsiz sürümde paylaşılan bellek 12 saatle sınırlı; sonra `—`. Kullanıcı HWiNFO'da "Shared Memory Support"u açmalı.
- (−) HWiNFO mutex'i alınmıyor (`shortcut:`); yarım yazılmış değer aralık süzgecinde elenir.
- (−) Ata PID'i yeniden kullanılmışsa yanlış pencere öne gelebilir (`shortcut:`, oluşturma zamanı denetlenmiyor). Tutamaç yerel süreçlerden gelir; en kötü durumda kullanıcının tıklamasıyla başka bir görünür pencere öne gelir.
- (−) Bekleme olaylarında hook ~1–5 ms daha çalışır (süreç anlık görüntüsü + pencere taraması); diğer olaylarda ek iş yok.
- Spek: §1 Prensipler (CPU °C yedeği), §2 bileşen tablosu (`lowmon-hook` alanları, `lowmon-sensors`), §8 tray (balon tıklaması, `bubble_pt`) bu PR'da güncellenir.

## Doğrulanmadı
- HWiNFO yolu canlı denenmedi (geliştirme makinesinde ACPI bölgesi var, HWiNFO kurulu değil); bellek düzeni HWiNFO SDK ve katkı sahibinin testinden (Ryzen 5 3600X, HWiNFO v8.60).
- Balon tıklaması ve ata zinciri: Windows Terminal / VS Code / Claude masaüstü / klasik conhost'ta elle test bekliyor.
