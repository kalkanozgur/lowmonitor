# Araştırma: Codex ve Gemini/Antigravity kullanım verisi nereden okunur?
Amaç: taskbar'daki `S` (oturum) / `W` (hafta) satırlarına Codex ve Gemini'yi eklemek için **kullanım yüzdesi + sıfırlanma zamanı** kaynağını bulmak. Sonuç `docs/kararlar/ADR-0047-…` içine yazılır.

## İstenen çıktı (sağlayıcı başına)
| Alan | Soru |
|---|---|
| Kaynak | Yerel dosya mı, CLI komutu mu, HTTPS uç noktası mı? Tam yol / URL |
| Kimlik | Belirteç nerede (dosya, Credential Manager, DPAPI)? Biçimi? Süresi / yenileme? |
| Alanlar | Oturum (kısa pencere) ve hafta (uzun pencere) var mı? Yüzde mi, kalan mı, mutlak sayı mı? Sıfırlanma zamanı var mı? |
| Kararlılık | Belgeli mi? Sürümler arası değişti mi? Hız sınırı? |
| Güvenlik | Belirteci okumak ToS'a / kullanıcı hesabına risk mi? |

## Claude'daki karşılığı (referans)
- OAuth belirteci Claude Code'un kimlik dosyasından okunur; kullanım uç noktası yüzde + `resets_at` döner (`crates/lowmon-ai/src/fetch.rs`, `api.rs`). Yedek: claude.ai `sessionKey` çerezi (DPAPI ile saklanır).

## Bu makinede ilk bulgular (2026-11-29)
- **Codex**: `%USERPROFILE%\.codex` yok; `codex` PATH'te yok. Kurulum + giriş yapıldıktan sonra `~\.codex\` (auth, sessions, config) incelenmeli.
- **Gemini / Antigravity**:
  - `%USERPROFILE%\.gemini\antigravity\` (arayüz) ve `…\antigravity-cli\` (CLI): `cli.log`, `settings.json`, `*.pbtxt`, `conversation_summaries.db`, `history.jsonl`
  - `cli.log` içinde `quota_manager.go: doRefreshQuota` satırları var → kota **ağdan** yenileniyor; log yüzdeyi yazmıyor
  - `%APPDATA%\Antigravity`, `%APPDATA%\gemini`, `%LOCALAPPDATA%\antigravity` (Electron/Chromium önbellekleri; IndexedDB / Local Storage'da kota olabilir)
  - Giriş: Google OAuth (`authMethod=consumer`); belirtecin saklandığı yer bilinmiyor

---

## Araştırma sonuçları (2026-11-29)

### 1. OpenAI Codex (Codex CLI & `codex app-server`)

#### Özet tablo
| Alan | Bulgu |
|---|---|
| **Kaynak** | **Birincil (önerilen — yerel dosya):** `%USERPROFILE%\.codex\sessions\YYYY\MM\DD\rollout-*.jsonl` (Linux/macOS: `~/.codex/sessions/...`)<br>**İkincil (yerel JSON-RPC):** `codex app-server` (`stdio` üzerinden JSON-RPC 2.0 `account/rateLimits/read`)<br>**Üçüncül (bulut API):** `GET https://chatgpt.com/backend-api/wham/usage` |
| **Kimlik** | **Yerel JSONL için kimlik gerekmez.**<br>Bulut API / `app-server` için: `%USERPROFILE%\.codex\auth.json` (`auth_mode`, `OPENAI_API_KEY`, `tokens.id_token`, `tokens.access_token`, `tokens.refresh_token`, `tokens.account_id`, `last_refresh`). OAuth PKCE ile üretilir; `Authorization: Bearer <access_token>` + `ChatGPT-Account-ID: <account_id>` başlıkları kullanılır. (`auth_mode = "api"` yani ham API anahtarı modunda abonelik kotası yoktur.) |
| **Alanlar** | **Evet — LowMonitor `S` / `W` ile birebir uyumlu:**<br>• **JSONL (`type: "event_msg"`, `payload.type: "token_count"`):** `payload.rate_limits.primary` (`used_percent`: `f64` 0–100, `window_minutes`: `300` [5 sa], `resets_at`: Unix epoch saniye) ve `payload.rate_limits.secondary` (`used_percent`: `f64` 0–100, `window_minutes`: `10080` [7 g], `resets_at`: Unix epoch saniye; bazı planlarda `null`), ayrıca `plan_type`.<br>• **`wham/usage` & `account/rateLimits/read`:** `rateLimits.primary` / `rateLimits.secondary` (`usedPercent`, `windowDurationMins`, `resetsAt` ISO-8601). *(Not: Bazı `wham/usage` sürümlerinde `limit_window_seconds` = `18000`/`604800` ve `reset_after_seconds`/`reset_at` biçimi de görülmüştür.)* |
| **Kararlılık** | • `sessions/**/*.jsonl` ve `wham/usage` **belgesiz dahili telemetri/API**; CLI sürümleri arasında alan adları (`snake_case` vs `camelCase`) ve `codex exec` / bazı modellerde `rate_limits: null` dönmesi gibi farklar görülmüştür.<br>• `codex app-server` JSON-RPC 2.0 (`account/rateLimits/read`) şeması `codex app-server generate-json-schema` ile yerel olarak üretilebilen daha yapısal bir arayüzdür, ancak sürekli alt süreç tutmak LowMonitor bellek/CPU bütçesini aşar. |
| **Güvenlik / ToS** | • **Yerel `.jsonl` okuma:** Sıfır ağ isteği, belirtece dokunmaz, ToS/hesap riski **yok**.<br>• **`wham/usage`:** Kullanıcının kendi oturum belirtecini (`auth.json`) okuyup belgesiz `chatgpt.com/backend-api` uç noktasına sorgu atar; Cloudflare/hız sınırı veya oturum iptali riski taşır, belirteç başka hesap/cihaza sızdırılmamalıdır. |

#### Uygulama notları (Codex)
- Codex aktifken her turda güncel `rate_limits` anlık görüntüsünü `rollout-*.jsonl` dosyasına yazar (`x-codex-primary-used-percent` vb. sunucu yanıt başlıklarından gelir).
- `S` (`primary`, 300 dk) ve `W` (`secondary`, 10080 dk) doğrudan yüzde (`used_percent`) ve `resets_at` (Unix saniye) verdiği için LowMonitor'un `usage::pace` ve `State` yapısına doğrudan oturur.
- Kısıt: Uzun süre yeni Codex turu çalıştırılmadıysa son `.jsonl` kaydı bayat kalır (`fetched_at` ile `stale` işaretlenebilir).

---

### 2. Google Antigravity (`language_server_windows_x64.exe` — Yerel RPC)

#### Özet tablo
| Alan | Bulgu |
|---|---|
| **Kaynak** | **Birincil (önerilen — yerel loopback RPC):** `POST https://127.0.0.1:<port>/exa.language_server_pb.LanguageServerService/GetUserStatus` (bazı sürümlerde `RetrieveUserQuotaSummary`, Connect-RPC JSON, gövde `{}`).<br>**Bulut kaynağı (önerilmez):** `cloudcode-pa.googleapis.com` / `daily-cloudcode-pa.googleapis.com` (Antigravity `language_server` arkada bu uç noktaları çağırır). |
| **Kimlik** | Yerel süreçten dinamik okunur:<br>• Çalışan süreç: `language_server_windows_x64.exe` (veya `language_server.exe`).<br>• Komut satırı argümanları (`--csrf_token <token>`, `--extension_server_port <port>`, `--https_server_port`).<br>• İstek başlıkları: `Content-Type: application/json`, `Connect-Protocol-Version: 1`, `X-Codeium-Csrf-Token: <token>`.<br>• Dinlenen port: PID'ye ait `127.0.0.1` TCP dinleme portlarından bulunur (`GetExtendedTcpTable`).<br>• **TLS notu:** Yerel dinleyici **self-signed HTTPS** kullanır; yalnız `127.0.0.1` bağlantısı için sertifika doğrulaması atlanmalıdır (`SECURITY_FLAG_IGNORE_UNKNOWN_CA`). |
| **Alanlar** | **Model grubu bazlı kota (sabit `S`/`W` çifti değil):**<br>• Yanıt yolu: `userStatus.cascadeModelConfigData.clientModelConfigs[]`<br>• Her model/havuz öğesinde `quotaInfo`:<br>  - `remainingFraction` (`0.0..1.0` kalan oran → `kullanılan % = (1.0 - remainingFraction) * 100`)<br>  - `resetTime` (ISO-8601 sıfırlanma zamanı)<br>• Gemini modelleri ile ortak üçüncü parti modeller (Claude/GPT) ayrı havuzlarda 5 saatlik ve/veya haftalık pencerelerle dönebilir. |
| **Kararlılık** | **Belgesiz** (dahili Connect-RPC / protobuf şeması). Sürümler arasında servis/yöntem adları (`GetUserStatus` / `RetrieveUserQuotaSummary`) veya TLS/port bayrakları değişebilir. Antigravity kapalıyken `language_server` çalışmaz → yerel RPC erişilemez ("veri yok"). |
| **Güvenlik / ToS** | • **Yerel loopback RPC:** Harici Google uç noktalarına üçüncü parti belirteçle istek atmaz; Antigravity açıkken onun yerel bellek/durumunu okur, ToS riski **düşüktür** (CSRF belirteci yalnız bellekte tutulur, diske/log'a yazılmaz).<br>• **Doğrudan `cloudcode-pa.googleapis.com` çağrısı (YÜKSEK RİSK):** Google, Antigravity OAuth belirteçlerinin üçüncü parti araçlarca harici backend'e yönlendirilmesini/kullanılmasını ToS ihlali saymakta ve **geçici/kalıcı hesap kısıtlamaları (ban)** uygulamaktadır. |

---

### 3. Google Gemini CLI (`~/.gemini/oauth_creds.json`)

#### Özet tablo
| Alan | Bulgu |
|---|---|
| **Kaynak** | **Bulut API:** `POST https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota`<br>**CLI komutu:** Etkileşimli `/stats` yalnızca mevcut oturumdaki token/süre özetini yazar; başsız (non-interactive) kota yüzdesi komutu yoktur.<br>**Yerel dosya:** Kota yüzdesi yerel dosyada saklanmaz (`~/.gemini/` yalnız kimlik ve ayar/geçmiş tutar). |
| **Kimlik** | `%USERPROFILE%\.gemini\oauth_creds.json` (`access_token`, `refresh_token`, `expiry_date`, `token_type`). `Authorization: Bearer <access_token>` ile kullanılır; Workspace/ücretli hesaplarda `GOOGLE_CLOUD_PROJECT` gerekebilir. |
| **Alanlar** | • `buckets[]` dizisi: `modelId`, `tokenType` (`REQUESTS`, `INPUT_TOKENS`, `OUTPUT_TOKENS`), `remainingFraction` (`0.0..1.0`), `resetTime` (ISO-8601).<br>• Sabit `5 sa` (`S`) + `7 gün` (`W`) penceresi **yoktur**; daha çok model başına günlük (24 sa) kova yapısı vardır.<br>• Bilinen eksiklik: `retrieveUserQuota` bazı hesaplarda yalnız `REQUESTS` kovasını dönüp token kovalarını atlayabilir; buna rağmen istekler `429 Resource Exhausted` alabilir. |
| **Kararlılık** | **Belgesiz dahili API (`v1internal`).** Plan/hesap türüne göre (consumer vs Code Assist / Workspace) `403 PERMISSION_DENIED` veya eksik kova döndürebilir. |
| **Güvenlik / ToS** | **Yüksek risk.** `oauth_creds.json` içindeki OAuth belirtecini üçüncü parti bir izleyiciden `cloudcode-pa.googleapis.com`'a periyodik sorgular için kullanmak Google'ın anti-abuse politikalarına takılabilir (aynı Google hesabının Antigravity, Gemini CLI ve bağlı Google hizmetlerinde kısıtlama riski). |

---

## Yapılacaklar (sırayla — güncellendi)
1. ~~**Antigravity kotası:**~~ Yapıldı — `language_server_windows_x64.exe` yerel loopback HTTPS Connect-RPC (`GetUserStatus`, `X-Codeium-Csrf-Token`) üzerinden `quotaInfo.remainingFraction` + `resetTime` döner; `cli.log` içindeki `quota_manager.go` ağ yenilemesini kendisi yapar.
2. ~~**Yerel dil sunucusu:**~~ Yapıldı — dinamik `127.0.0.1` portu + `--csrf_token` süreç komut satırından okunur (`GetUserStatus` / `RetrieveUserQuotaSummary`).
3. ~~**Gemini CLI:**~~ Yapıldı — `~\.gemini\oauth_creds.json` + `cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota` bulundu; ancak belgesiz/eksik kova sorunları ve **yüksek Google ToS/ban riski** nedeniyle kullanılmaması önerilir.
4. ~~**Codex CLI:**~~ Yapıldı — `~\.codex\sessions\**\*.jsonl` içindeki `token_count` / `rate_limits` (`primary`: 300 dk, `secondary`: 10080 dk, `used_percent`, `resets_at`) doğrudan yüzde + sıfırlanma veriyor; ayrıca `codex app-server` (`account/rateLimits/read`) ve `chatgpt.com/backend-api/wham/usage` (`auth.json`) belgelendi.
5. ~~Tabloları doldur~~ — Yapıldı (hiçbir belirteç değeri yazılmadı).

## Karar ölçütü değerlendirmesi (ADR-0047 önerisi)
1. **Codex → Yerel JSONL okuyucusu (`%USERPROFILE%\.codex\sessions\**\*.jsonl`) seçilmeli:**
   - Karar ölçütünün 1. maddesini ("Yerel dosya/CLI çıktısı varsa → onu seç, belirteç okumaktan iyidir") **tam karşılar**.
   - `auth.json` okumadan ve `chatgpt.com`'a istek atmadan `S` (`primary`, 5 sa) ve `W` (`secondary`, 7 g) yüzdelerini + `resets_at` değerini verir; yalnız son değiştirilen birkaç `.jsonl` dosyasının kuyruğunu okumak yeterlidir (< 0,05 % CPU bütçesine uygundur).
2. **Gemini / Antigravity → Yalnız yerel Antigravity RPC (`GetUserStatus`, kullanıcı açıkça etkinleştirirse); bulut `cloudcode-pa` KULLANILMAMALI:**
   - Gemini CLI `oauth_creds.json` ile doğrudan `cloudcode-pa.googleapis.com` sorgulamak **hesap kısıtlama riski** nedeniyle elenmelidir (üçüncü ölçüt gereği kullanıcının hesabını riske atacak belirteç okuma yapılmaz).
   - Antigravity çalışırken yerel `language_server_windows_x64.exe` (`127.0.0.1` + `--csrf_token`) üzerinden `GetUserStatus` sorgulanabilir; Antigravity kapalıysa gri `S — / W —` (veya yalnızca yerel etkinlik) gösterilir.
   - Model bazlı dönen `clientModelConfigs[].quotaInfo` havuzlarının LowMonitor'un `S` / `W` iki satırına nasıl indirgeneceği (ör. en yüksek kullanım oranlı Gemini havuzu → `S`, ortak/diğer havuz veya boş `—` → `W`) `ADR-0047` içinde sabitlenmelidir.
