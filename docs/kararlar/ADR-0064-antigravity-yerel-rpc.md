# ADR-0064 — Antigravity (Gemini) yerel RPC kotası

- **Durum:** Kabul (2026-12-14)
- **Bağlam:** `ADR-0047` sonrasında Antigravity'nin yeni sürümlerinde `--csrf_token` komut satırı argümanı kaldırıldı (`--read_host_bridge_token_from_stdin`); başka sürecin stdin veya belleğinden belirteç çıkarmak reddedildiği için `Provider::Gemini` yer tutucu (`—`) olarak kalmıştı. `token-monitor` incelemesiyle Antigravity'nin masaüstü daemon betimleyicisini (`%USERPROFILE%\.gemini\antigravity\daemon\hub_<port>.json`) yazdığı doğrulandı.
- **Karar:**
  1. **Yerel RPC kaynağı:** `lowmon-ai::antigravity` modülü, `%USERPROFILE%\.gemini\antigravity\daemon\hub_<port>.json` dosyalarından `pid`, `httpPort` ve `csrfToken` alanlarını okur; yalnızca `pid` canlı ve `language_server` sürecine aitse (`OpenProcess` + `QueryFullProcessImageNameW`) kullanır.
  2. **Sorgu ve gizlilik:** `http://127.0.0.1:<port>/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary` (`POST`, `{"forceRefresh":false}`, `Connect-Protocol-Version: 1`, `X-Codeium-Csrf-Token`) yerel loopback üzerinden çağrılır; `csrfToken` diske/log'a yazılmaz. `HubEntry` içindeki kopya ve istek başlığı tamponu bırakılırken sıfırlanır; dosya okuma tamponu ve ara `format!` dizgisi sıfırlanmaz (aynı kullanıcı zaten `hub_*.json`'ı okuyabilir).
  3. **Gemini CLI (`cloudcode-pa`):** `ADR-0047` doğrultusunda `~/.gemini/oauth_creds.json` ile doğrudan Google bulut API'sine (`cloudcode-pa.googleapis.com`) istek atılmaz (ToS/hesap kısıtlama riski).
  4. **Çoklu havuz gösterimi:** Antigravity'den dönen her model grubu (`Gemini`, `Claude / GPT` vb.) `lowmon-tray` taskbar'ında ayrı blok (birden çoksa baş harf rozetiyle) ve `lowmon-ui` AI sekmesinde ayrı satır (`QuotaRow`) olarak gösterilir.
- **Alternatifler:**
  - `agy.exe` alt süreci çalıştırmak: eski sürümlerde `usage` alt komutu yok; 10–20 sn sürebildiği için CPU/gecikme bütçesini bozar.
  - Antigravity SQLite `.db` dosyalarından token tüketimi okumak: ek SQLite bağımlılığı gerektirir; kapsam dışı bırakıldı.
- **Sonuç:** Ek crate bağımlılığı eklenmedi; dış ağ isteği yok; Antigravity kapalıyken sıfır ağ/RPC maliyetiyle `S — / W —` gösterilir.
