# ADR-0047: Codex ve Gemini (Antigravity) kullanım verisi kaynakları
- Tarih: 2026-11-29
- Durum: Taslak — **araştırma bekliyor** (`docs/referans/ai-saglayicilari-arastirma.md`); karar araştırma sonrası doldurulur
- İlgili: ADR-0046 (sağlayıcı arayüzü), ADR-0032 (Claude kaynağı: OAuth + sessionKey)

## Bağlam
Claude için kullanım yüzdesi ve sıfırlanma süresi resmi uç noktadan (OAuth, yedek olarak claude.ai çerezi) okunuyor. Codex ve Gemini için eşdeğer bir kaynak henüz belli değil. Bu makinede yapılan ilk bakış:
- Codex: `~/.codex` yok, `codex` komutu yok → şu an okunacak yerel iz yok.
- Gemini: Antigravity (`~/.gemini/antigravity*`) dil sunucusunda `quota_manager` var; kota ağdan yenileniyor (OAuth ile giriş gerekir). Yerel dosyalarda kota yüzdesi görülmedi.

## Karar (taslak — araştırma sonucuna göre)
1. Her sağlayıcı için kaynak seçeneklerinden biri seçilir (öncelik sırası): (a) kullanıcının zaten kurulu aracının resmi/yerel çıktısı (CLI komutu, yerel dosya), (b) aracın kendi OAuth belirtecini **okuyup** resmi kota uç noktasına sorgu, (c) yalnız yerel etkinlik (aktif/boşta; yüzde yok).
2. Gizlilik (ADR-0032 ile aynı çizgi): belirteç diske yazılmaz / loglanmaz / deck'e gitmez; yalnız kullanıcının kendi oturumu; tanılama raporu (ADR-0043) bu dosyaları kapsamaz.
3. Belgesiz / değişebilen arayüz kullanılırsa: hata sessizce "veri yok" olur, `shortcut:` notu düşülür, sürüm notuna "kırılgan" yazılır.

## Sonuçlar
(araştırma sonrası)
