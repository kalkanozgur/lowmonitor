# ADR-0052: AI göstergesi aktif Claude hesabını izler
- Tarih: 2026-12-08
- Durum: Kabul (kullanıcı, 2026-12-08: soru kartları "Aktif hesap", "Profil uca sor", "İkinci CLI girişi")
- İlgili: ADR-0032 (AI kullanımı), ADR-0034 / ADR-0051 (hook'lar, etkinlik), ADR-0047 (başka uygulamanın şifreli kimliğine dokunulmaz)

## Bağlam
Kullanıcı iki Claude hesabıyla çalışıyor (kişisel + iş). Gösterge yalnız `~/.claude/.credentials.json`'daki OAuth token'ının hesabını okuyordu. Claude masaüstü kendi kimliğini kullanır, bu dosyayı kullanmaz. Masaüstünde iş hesabıyla çalışılırken gösterge başka hesabın yüzdesini gösterdi: iş haftası %8 iken %4, hafta sonu yakınken %100. `~/.claude.json` `oauthAccount` hesap bilgisi olarak kullanılamaz: masaüstünün başlattığı Claude Code dosyayı kendi hesabıyla yeniden yazar, token'ın hesabını göstermez.

Masaüstünün başlattığı Claude Code ortamında `CLAUDE_CODE_ORGANIZATION_UUID` vardır: hook'lar oturumun hangi org'da çalıştığını görebilir.

İlk tasarım hesap başına claude.ai sessionKey'iydi. Canlı denemede (2026-12-08) claude.ai API'si tarayıcı dışı istemcilere Cloudflare challenge döndürdü (`HTTP 403`, `cf-mitigated: challenge`, çerezden bağımsız). Bu yüzden sessionKey yolu bırakıldı.

## Karar
1. **Aktif hesap:** `lowmon-hook`, pencere olaylarında `org` alanını gönderir: `CLAUDE_CODE_ORGANIZATION_UUID`, biçim denetimli, yalnız 36 karakter hex ve `-`. Tray, son `UserPromptSubmit` olayının org'unu aktif hesap sayar (kullanıcı o oturuma yazdı). Org'suz olay (terminal CLI) → varsayılan giriş. Aktif hesap `%LOCALAPPDATA%\LowMonitor\ai\account.txt`'ye yazılır; tray yeniden açılınca oradan başlar.
2. **Kimlik dosyaları:** varsayılan `~/.claude/.credentials.json` + ek girişler `%USERPROFILE%\.claude-<ad>\.credentials.json`. Ek giriş bir kez kullanıcı tarafından oluşturulur: `CLAUDE_CONFIG_DIR=%USERPROFILE%\.claude-work` ile `claude` → `/login`.
3. **Hesap eşleme:** her token'ın org'u aynı token'la `api.anthropic.com/api/oauth/profile` sorgulanarak öğrenilir; dosya ve token bitiş zamanı başına önbellekte. Aktif org'a uyan token'la `/api/oauth/usage` sorgulanır. Uyan giriş yoksa veri yok: gri `S —` / `W —` ve "bu hesap için Claude Code girişi yok" hatası. Yanlış hesabın yüzdesi gösterilmez.
4. **Yenileme:** varsayılan giriş CLI açıkken yenilenmez (eski kural). Ek girişleri çalışan CLI kullanmadığından tray yeniler ve dosyaya yazar.
5. **Hesap değişimi:** işçi her hesabın son durumunu tutar; değişimde o hesabın son değeri hemen görünür, ardından hemen sorgu yapılır. Varsayılan girişin kendi org'una geçişte son değer korunur.
6. **CSV:** varsayılan girişin verisi `usage-YYYY-MM.csv`'ye (rapor değişmez), ek girişlerinki `usage-YYYY-MM-<org ilk 8>.csv`'ye. Rapor yalnız varsayılan hesabı gösterir.
7. **Geriye uyumluluk:** aktif org yoksa (hook kurulu değil, terminal CLI) akış eskisiyle aynı: OAuth, olmazsa `session.bin`.

## Sonuçlar
- Her ek hesap için bir kez `/login` gerekir; token'ı tray yeniler.
- `oauth/profile` belgelenmemiş uç: değişirse org'lu (masaüstü) oturumlarda veri yok, tek hesaplı yol etkilenmez.
- Masaüstünün şifreli kimliği okunmaz (ADR-0047 ilkesi).
- İki hesapta eşzamanlı çalışırken gösterge son yazılan oturumun hesabını gösterir.
- Ek girişi aynı anda bir CLI de kullanırsa tray'in yenilemesi o CLI'yi oturumdan düşürebilir.

## Reddedilen
- `.claude.json` `oauthAccount` ile hesap eşleme: masaüstü üzerine yazıyor, yanlış.
- Hesap başına claude.ai sessionKey: Cloudflare challenge.
- Menüden elle hesap seçimi: her geçişte elle iş.
