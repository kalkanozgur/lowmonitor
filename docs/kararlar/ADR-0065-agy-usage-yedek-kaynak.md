# ADR-0065 — Gemini kotası için `agy usage` yedek kaynağı

- **Durum:** Kabul (2026-12-14); madde 3, biten tur sorgusu için ADR-0077 ile değişti
- **Bağlam:** ADR-0064 kotayı yalnız masaüstü Antigravity'nin `hub_<port>.json` betimleyicisi + yerel RPC ile okur. Gemini CLI eskidi; kullanıcı yerine Antigravity CLI'yi (`agy`, `%LOCALAPPDATA%\agy\bin\agy.exe`) kullanıyor. `agy` kendi `language_server`'ını açar ama hub dosyası yazmaz → masaüstü kapalıyken veri yok. ADR-0064 `agy` alt sürecini "`usage` alt komutu yok, 10–20 sn" diye elemişti; güncel `agy` (2026-12-14) `usage` alt komutunu sunuyor.
- **Ölçüm (2026-12-14, bu PC):** `agy usage` 3 tur: 4,0–4,6 sn, `agy.exe` CPU ≈ 0,9 sn/tur (açtığı `language_server` alt süreci dahil değil); bitince geride süreç kalmıyor. Çıktı TSV: `grup \t pencere \t NN% (kalan) \t sıfırlanma` (sıfırlanma boş olabilir).
- **Karar:**
  1. `lowmon-ai::antigravity::fetch_groups(refresh_sec)`: önce ADR-0064 yerel RPC; hub yoksa ya da RPC başarısız/boşsa ve `agy.exe` kurulu **ve çalışıyorsa** `agy usage` (pencere yok, stdin kapalı, 20 sn zaman aşımı → kill).
  2. Sıklık: `agy` en çok `refresh_sec`'te bir (varsayılan 180 sn) çalışır; ara turlarda son sonuç döner. Hata da aralığı bekler. Tray ve UI aynı süreçte aynı anda ikinci `agy` başlatmaz (kilit).
  3. `agy` çalışmıyorsa çalıştırılmaz (ADR-0032: sorgu yalnız istemci açıkken).
  4. Ağ isteğini `agy` kendi resmî alt komutuyla, kendi oturumuyla yapar; LowMonitor belirteç okumaz (ADR-0047 uyumu). Gemini CLI (`cloudcode-pa`) kapsam dışı kalır.
  5. `QuotaGroup.source` = `"antigravity"` | `"agy"`.
- **Alternatifler:**
  - `agy`'nin `language_server`'ına doğrudan RPC: port logda var ama CSRF belirteci hub dosyasında değil; belirteci süreçten çıkarmak reddedildi (ADR-0047).
  - Her tray turunda (15–60 sn) `agy usage`: ~1 sn CPU/dk, "düşük yük" ilkesine aykırı.
- **Sonuç:** Yalnız `agy` kullanılırken de Gemini blokları dolar. Maliyet: `agy` açıkken `refresh_sec` başına ~4,5 sn'lik bir alt süreç. Bağımlılık eklenmedi.
