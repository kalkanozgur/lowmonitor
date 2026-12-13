# ADR-0060: Aynı hesabın girişleri tek blok, hesap başına etkinlik rengi, kalıcı "bitti" balonu
- Tarih: 2026-12-13
- Durum: Kabul (kullanıcı, 2026-12-13: soru kartı "Tek blokta birleştir"; "Done bubble'ı silinmesin")
- İlgili: ADR-0059 §3'ün ilgili kısımlarının, ADR-0053'ün "bitti / hata 30 s sonra solar" kısmının yerini alır; ADR-0051 (balon), ADR-0052 (hesaplar)

## Bağlam
Kullanıcı iki Claude profili kurdu (`.claude-personal`, `.claude-work`; masaüstünde ikinci profil `%APPDATA%\Claude-personal`). Varsayılan `.claude` da kişisel hesapta kaldı. Gözlenenler:
- Aynı hesaba giden iki giriş iki ayrı blok, aynı yüzde.
- Etkinlik rengi yalnız balondaki oturumun bloğunda: iki hesap çalışırken bloklar sırayla yanıp sönüyor.
- İkinci masaüstü profilindeki oturumun balonuna tık `claude://` ile varsayılan profilde yeni oturum açıyor.
- Hook org'u yalnız pencere olaylarında yollar; tray yeniden açılınca çalışan iş oturumu ilk blokta yanıyor.
- "Bitti" balonu 30 s sonra solunca kullanıcı sonradan tıklayıp oturuma gidemiyor.

## Karar
1. Gösterilen hesaplar (`account_files`): aynı org'a giden girişlerden adlandırılmış olan (`.claude-<ad>`) kalır. Org'lar `accounts.txt` önbelleğinden; dosya birleştirerek yazılır. Sorgu kaynağı değişmez (`fetch_account` ham liste).
2. Her Claude bloğu kendi hesabının oturumlarının en öncelikli durumuyla renklenir; çalışan bloklar aynı anda yanıp söner (zaman tabanlı). Balon yine balondaki oturumun hesabının bloğunda.
3. Oturum `%APPDATA%\Claude-*\claude-code-sessions\*\*\<id>.json` altındaysa derin bağlantı o profilin çalışan örneğine verilir: `claude-desktop.exe --user-data-dir="<profil>" claude://code/continue?session=<id>` (kullanıcı elle doğruladı: oturuma geçti). Takma ad yoksa yalnız pencere öne gelir.
4. Org'suz hook olayı oturumun bilinen org'uyla doldurulur; `session-org.txt`'de org'suz satır bilinen org'u silmez.
5. "Bitti" / "hata" balonu solmaz; tıklanınca kapanır (ADR-0051 davranışı). "Çalışıyor" 10 s sonra solar, "bekliyor" kalır.

## Sonuçlar
- Kopya giriş ilk sorgudan sonra ve tray yeniden açılınca düşer; varsayılan giriş başka hesaba geçerse `accounts.txt` silinene dek gizli (`shortcut:`).
- Ek profil yolu yalnız MSIX kurulumunun `claude-desktop.exe` takma adıyla; masaüstü uygulaması bağlantı biçimini değiştirirse yalnız pencere öne gelir.
- Tray açıkken hiç pencere olayı görmemiş yeni oturum ilk istemine dek ilk blokta.
- Bitmiş oturumlar tıklanana dek balonda kalır; birden çoksa sırayla görünür.
