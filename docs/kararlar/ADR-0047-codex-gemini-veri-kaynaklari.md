# ADR-0047: Codex ve Gemini (Antigravity) kullanım verisi kaynakları
- Tarih: 2026-12-01
- Durum: Kabul (kullanıcı, 2026-12-01: araştırma sonuçlarına göre); **doğrulama bekliyor** — alan adları ve yanıt şekli üçüncü taraf araştırmadan alındı, bu makinede Codex kurulu değil, Antigravity RPC'si canlı denenmedi
- İlgili: ADR-0046 (sağlayıcı arayüzü), ADR-0032 (Claude kaynağı: OAuth + sessionKey), `docs/referans/ai-saglayicilari-arastirma.md`

## Bağlam
Claude için kullanım yüzdesi ve sıfırlanma süresi resmi uç noktadan okunuyor. Codex ve Gemini için eşdeğer kaynak araştırıldı (ayrıntı ve belirteçsiz tablolar: referans dosyası). Karar ölçütü: yerel dosya/CLI > belirteci okuyup bulut sorgusu > yalnız yerel etkinlik; kullanıcının hesabını riske atan belirteç kullanımı yapılmaz.

## Karar
1. **Codex → yerel JSONL okuyucusu.** `%USERPROFILE%\.codex\sessions\YYYY\MM\DD\rollout-*.jsonl` içinde en son değişen dosyaların **kuyruğu** okunur; son `type = "event_msg"` / `payload.type = "token_count"` satırındaki `payload.rate_limits.primary` → `S` (`used_percent`, `window_minutes` 300, `resets_at` Unix s) ve `secondary` → `W` (10080 dk; bazı planlarda `null` → `—`). Belirteç / `auth.json` okunmaz, ağ isteği yok. `rate_limits` yok / `null` ya da dosya bulunamazsa "veri yok" (gri). Kayıt `fetched_at`'tan eskiyse `stale` (Claude ile aynı gri).
2. **Gemini → yalnız yerel Antigravity dil sunucusu RPC'si, kullanıcı `[ai] providers`'a `gemini` ekleyerek açıkça etkinleştirirse.** Çalışan `language_server*.exe` sürecinin `127.0.0.1` dinleme portuna Connect-RPC (`GetUserStatus`) sorgusu; `userStatus.cascadeModelConfigData.clientModelConfigs[].quotaInfo` (`remainingFraction`, `resetTime`). CSRF belirteci ve port süreç komut satırından **yalnız bellekte** okunur, diske / loga / deck'e yazılmaz. Antigravity kapalıysa "veri yok" (gri). Yalnız `127.0.0.1` için sertifika doğrulaması atlanır.
3. **Reddedilen:** `cloudcode-pa.googleapis.com` (Gemini CLI `oauth_creds.json` ya da Antigravity belirteciyle bulut sorgusu): Google anti-abuse / hesap kısıtlama riski; bulut `chatgpt.com/backend-api/wham/usage` ve `codex app-server` alt süreci (belirteç okur / sürekli süreç, bütçeyi zorlar). Gemini için sabit 5 sa / 7 g penceresi yok; CLI `/stats` kota yüzdesi vermiyor.
4. **S/W eşlemesi (Gemini):** havuzlar (model grupları) tek `S`/`W` çiftine indirgenir: pencere süresi (`resetTime` − şimdi) ≤ 12 sa olan en yüksek kullanım oranlı havuz → `S`; daha uzun pencereli en yüksek oranlı havuz → `W`; yoksa `—`. Eşleme canlı yanıt görülünce kesinleşir (açık soru).
5. **Hata davranışı** (belgesiz arayüzler): ayrıştırma / bağlantı hatası sessizce "veri yok" olur, `State.error` kısa metin tutar (sır içermez); `shortcut:` notu düşülür; CHANGELOG'a "kırılgan, belgesiz kaynak" yazılır.
6. **Bütçe:** Codex okuyucusu 30 sn'de bir yalnız değişen dosyaların son birkaç KB'ını okur (aranan satır sonda); Antigravity sorgusu yalnız süreç çalışırken ve en çok `refresh_sec`'te bir. Spek §1 bütçesini aşarsa ölçümle (`docs/olcumler/`) gelir.

## Doğrulama (kodlamadan önce)
- Codex: gerçek bir `rollout-*.jsonl` örneğiyle (belirteçsiz) `token_count` satırı alan adları; kullanıcıda kurulu değil.
- Antigravity: uygulama açıkken `GetUserStatus` yanıtı (yalnız okuma), port/komut satırı bayrak adları, TLS davranışı.
- Süreç komut satırı okumanın (PEB) yetkisi: aynı kullanıcı süreci → UAC gerekmez beklenir.

## Sonuçlar
- (+) Codex'te belirteçsiz, ağsız, sıfır hesap riski; Gemini'de kullanıcı hesabına dışarıdan istek yok.
- (−) Her iki kaynak belgesiz: sürüm güncellemesinde kırılabilir; Antigravity kapalıyken Gemini verisi yok.
- (−) Gemini `S`/`W` eşlemesi yaklaşıktır (model havuzları gerçek 5 sa / 7 g penceresi değil).
- ADR-0046 arayüzüne uyar: yeni iş = iki okuyucu + iki logo maskesi; yerleşim kodu değişmez.
