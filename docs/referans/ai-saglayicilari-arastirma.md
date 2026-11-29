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

## Yapılacaklar (sırayla)
1. **Antigravity kotası:** arayüzde kota/limit ekranı var mı? Varsa gösterdiği değer hangi ağ isteğiyle geliyor (DevTools → Network, ya da `cli.log`'da `quota` çevresindeki satırlar)? İstek yerel dil sunucusuna mı (localhost RPC, port + `daemon\` / `presence\` klasörleri) yoksa doğrudan Google'a mı gidiyor?
2. **Yerel dil sunucusu:** çalışırken dinlediği port ve protokol (gRPC/Connect?) — `netstat -ano` ile işlem eşle; kota RPC'si adı (`GetUserStatus`, `GetCascadeModelConfigs` gibi) arama.
3. **Gemini CLI** (ayrı araç): kurulu mu? `~\.gemini\oauth_creds.json`, `/stats` çıktısı, günlük istek sınırı.
4. **Codex CLI**: kur + giriş; `~\.codex\auth.json`, oturum dosyalarında `rate_limits` / `token_count` olayları (JSONL), `/status` çıktısı. Bu dosyalardan yüzde ve sıfırlanma çıkıyor mu?
5. Her biri için yukarıdaki tabloyu doldur; belirteç **değerlerini** bu dosyaya yazma (yalnız yol ve alan adları).

## Karar ölçütü
- Yerel dosya/CLI çıktısı varsa → onu seç (belirteç okumaktan iyidir).
- Yalnız bulut uç noktası varsa → belirteci yalnız bellekte tut, kullanıcı onayıyla (ayar `providers` listesinde açıkça etkinleştirilen sağlayıcı).
- Hiçbiri yoksa → yalnız yerel etkinlik (aktif/boşta) ya da "veri yok" gri satır.
