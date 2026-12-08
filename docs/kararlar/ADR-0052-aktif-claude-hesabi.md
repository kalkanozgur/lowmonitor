# ADR-0052: AI göstergesi aktif Claude hesabını izler
- Tarih: 2026-12-08
- Durum: Kabul (kullanıcı, 2026-12-08: soru kartları "Aktif hesap", "Hesap başına sessionKey", "Profil uca sor")
- İlgili: ADR-0032 (AI kullanımı), ADR-0034 / ADR-0051 (hook'lar, etkinlik), ADR-0047 (başka uygulamanın şifreli kimliğine dokunulmaz)

## Bağlam
Kullanıcı iki Claude hesabıyla çalışıyor (kişisel + iş). Gösterge yalnız `~/.claude/.credentials.json`'daki OAuth token'ının hesabını okuyordu. Claude masaüstü kendi kimliğini kullanır, bu dosyayı kullanmaz. Masaüstünde iş hesabıyla çalışılırken gösterge başka hesabın yüzdesini gösterdi: iş haftası %8 iken %4, hafta sonu yakınken %100. `~/.claude.json` `oauthAccount` hesap bilgisi olarak kullanılamaz: masaüstünün başlattığı Claude Code dosyayı kendi hesabıyla yeniden yazar, token'ın hesabını göstermez.

Masaüstünün başlattığı Claude Code ortamında `CLAUDE_CODE_ORGANIZATION_UUID` vardır: hook'lar oturumun hangi org'da çalıştığını görebilir.

## Karar
1. **Aktif hesap:** `lowmon-hook`, pencere olaylarında `org` alanını gönderir: `CLAUDE_CODE_ORGANIZATION_UUID`, biçim denetimli, yalnız 36 karakter hex ve `-`. Tray, son `UserPromptSubmit` olayının org'unu aktif hesap sayar (kullanıcı o oturuma yazdı). Org'suz olay (terminal CLI) → OAuth hesabı. Tray açılışında ilk olaya dek OAuth hesabı (kalıcı değil).
2. **OAuth hesabı:** token'ın org'u aynı token'la `api.anthropic.com/api/oauth/profile` sorgulanarak öğrenilir; token değişene dek önbellekte.
3. **Kaynak seçimi:** aktif org yoksa ya da OAuth org'una eşitse eski yol (OAuth, olmazsa `session.bin`). Değilse yalnız `session-<org>.bin` (DPAPI) ile doğrudan `/api/organizations/<org>/usage`. Anahtar yoksa veri yok: gri `S —` / `W —` ve "bu hesap için sessionKey kaydedin" hatası. Yanlış hesabın yüzdesi asla gösterilmez.
4. **Hesap değişimi:** işçi her hesabın son durumunu tutar; değişimde o hesabın son değeri hemen görünür, ardından hemen sorgu yapılır. Gri gösterim yalnız anahtar yokken.
5. **sessionKey kaydı (menü):** aktif hesabın dosyasına yazılır; aktif org varsa `session-<org>.bin`, yoksa `session.bin` (eski davranış). Ayrı ağ denetimi yok: org'lu sorgu doğrudan `/api/organizations/<org>/usage`'a gider, anahtar başka hesabınsa claude.ai 403/404 döner, yanlış hesabın verisi görünmez. Menü durum satırı aktif org'un ilk 8 karakterini gösterir.
6. **CSV:** OAuth ya da `session.bin` ile alınan değer `usage-YYYY-MM.csv`'ye (rapor değişmez), diğer hesaplar `usage-YYYY-MM-<org ilk 8>.csv`'ye. Rapor yalnız OAuth hesabını gösterir.

## Sonuçlar
- Masaüstünde iş hesabı için bir kez sessionKey kaydetmek gerekir (claude.ai'da o hesapla oturum açıkken çerez).
- `oauth/profile` belgelenmemiş uç: değişirse OAuth org'u bilinmez → org taşıyan her oturum sessionKey yoluna düşer (yanlış veri yerine "—").
- Masaüstünün şifreli kimliği okunmaz (ADR-0047 ilkesi).
- İki hesapta eşzamanlı çalışırken gösterge son yazılan oturumun hesabını gösterir.

## Reddedilen
- `.claude.json` `oauthAccount` ile hesap eşleme: masaüstü üzerine yazıyor, yanlış.
- Menüden elle hesap seçimi: her geçişte elle iş.
- Masaüstü oturumlarında hep sessionKey: OAuth hesabı için de anahtar gerekirdi.
