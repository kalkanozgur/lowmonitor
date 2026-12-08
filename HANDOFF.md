# HANDOFF — LowMonitor
**Güncelleme:** 2026-12-08 · **Güncelleyen:** Claude Code · **Kaynak durumu:** main `f5ecc87` (v1.4.3 yayında; sonrasında #104 uygulama simgesi ADR-0050, #106 Claude durum renkleri ADR-0051; sürümlenmedi). Yerelde `feat/claude-states` son build'i kurulu

## Durum
v1.4.1 kurulu. **v1.4.2** (bu PR; yama sürümü, günlük otomatik denetim duyurmaz): Codex okuyucusu (yerel `rollout-*.jsonl`, ADR-0047), `col_gap_px` 4, code review düzeltmeleri (#99). Gemini (Antigravity) yok: yerel RPC CSRF belirteci istiyor, belirteç komut satırında değil (`--read_host_bridge_token_from_stdin`); belirteci başka sürecin stdin'inden / belleğinden çıkarmak reddedildi. Rust workspace: svc, tray, ui, net, deck, taskbar, ai, sensors, core, proto + lwm-dump, lowmon-hook; Inno Setup kurucusu (ADR-0038).

## Son yapılanlar (2026-12-08) — ADR-0050, ADR-0051, ADR-0052
- ADR-0052 (PR, test sürüyor): AI göstergesi aktif Claude hesabı; tek hesaplı kurulum `session.bin` / OAuth ile eskisi gibi. Bitti balonu yazısı beyaz
- #104 uygulama simgesi (rc.exe ile exe kaynağı); #106 Claude durum renkleri: logo işlemde sarı↔beyaz (2 s), bekliyor turuncu, hata kırmızı (`StopFailure`, `PostToolUseFailure`), bitti yeşil; bitti/hata balonu tıklanana dek kalır, bitti balonu yeşil kenarlı; balona tık oturum penceresi + Claude masaüstünde `claude://code/continue?session=local_…`. Elle test geçti; boşta CPU A/B: dal 2,60 / main 2,52 ms/s (`docs/olcumler/2026-12-08_claude-durum-renkleri-cpu.md`)

## Önceki (2026-12-08) — issue #101, ADR-0048
- Dal `fix/issue-101` (main'den, main origin'in 2 commit önünde: CLAUDE-RULES docs). AI giriş hatası tooltip `⚠` + turuncu simge + `claude` ipucu; hook kurulumunda deneme balonu; `[ai] bubble_pt`; bekleyen balona tık → oturum penceresi (`lowmon-hook` `hwnd` alanı); ACPI yoksa HWiNFO paylaşılan belleğinden CPU °C; `build.rs` manifest yolu çalışma anında
- fmt / clippy / `cargo test --workspace` temiz (244 geçti, 4 yok sayıldı). Balon tıklaması Claude masaüstünde elle doğrulandı (2026-12-08). **Elle test edilmedi:** deneme balonu, tooltip; HWiNFO yolu bu makinede denenemez (ACPI var, HWiNFO yok)

## Önceki (2026-12-01)
- ADR-0047 kabul + Codex okuyucusu (`lowmon-ai/src/codex.rs`, pencere süresine göre S/W; gerçek ücretsiz plan dosyasında `W %1`), Antigravity canlı denemesi (CSRF engeli), `col_gap_px`, code review düzeltmeleri (#99)

## Açık sorun / blokaj
- **İki Claude hesabı (ADR-0052, dal `fix/active-claude-account`, PR açık, merge edilmedi):** gösterge son yazılan oturumun org'unu izliyor (hook `org`), OAuth org'u `oauth/profile`'dan (canlıda çalıştı: OAuth `006147e8` kişisel, aktif `5f5115f2` iş). **Açık:** kaydedilen iş sessionKey'iyle `/api/organizations/5f5115f2…/usage` HTTP 403 (17:11). Son build'de teşhis var: `deck.log`'da `ai: 5f5115f2 HTTP 403; anahtarın org'ları: …` satırına bak → org listede yoksa anahtar başka hesabın / yanlış çerez; listede varsa Cloudflare ya da WinHTTP. Bu build ve logo düzeltmesi (simge metne yakın) **kurulmadı, canlı denenmedi**
- CLI açıkken süresi dolan OAuth token'ı yenilenmez (`token expired`) — ayrı konu
- Tray boşta CPU main'de de ~2,5 ms/s (spek kaydı ~1,7): ayrı inceleme
- **Gemini (ADR-0047 açık soru):** Antigravity yerel RPC'si çalışıyor ama CSRF belirteci gerekiyor; kaynak bulunamadı (araştırma `docs/referans/ai-saglayicilari-arastirma.md`). Aday: Antigravity'nin kota ekranının yaptığı isteği (DevTools) incelemek, Gemini CLI `/stats`. Codex / Gemini logo maskeleri (`crates/lowmon-taskbar/src/*.a8`) yok → baş harf çizilir
- Codex ücretli plan (5 sa / 7 g) çıktısı görülmedi; ücretsiz planda 30 günlük pencere `W`'de
- svc Private Bytes (#92 ETW tamponları) kurulu build'le ölçülmedi; bütçe 3 MB (önceki koşu aştı)
- Servis `state.bin` atomik yazımı kurulu servis ACL'iyle denenmedi (açılamazsa düz yazıma düşer)
- Açık tema canlı kontrolü (simge, balon, S/W) yok
- GitHub'dan güncelleme yolunun gerçek release ile denenmesi bekliyor
- Task Scheduler "LowMonitor soak" görevi hâlâ kayıtlı ve silinen worktree'deki `soak.ps1`'i arıyor → yönetici PowerShell'den sil (`Unregister-ScheduledTask -TaskName 'LowMonitor soak' -Confirm:$false`)
- v1.3.0 soak CSV'leri (`docs/olcumler/2026-11-24_v1.3.0-soak.csv`, `…-local-soak.csv`) ana checkout'ta takip edilmeyen dosya; kabul raporu yazılmadı (soak 6,7 sa'te bitti, svc Private Bytes bütçeyi aştı → #92 sonrası yeni ölçüm gerekir)
- Ana checkout'ta yerel `main` eski olabilir; `git pull`

## Sıradaki adımlar
0. **İki Claude hesabı** — dalın son build'ini kur (`scripts/install.ps1`), sessionKey'i yeniden kaydet, `deck.log` 403 teşhisine göre düzelt; logo konumunu gözle kontrol et; sonra merge (kullanıcı onayı) ve v1.4.4
1. Gemini veri kaynağı (Antigravity kota isteği / Gemini CLI) → okuyucu + logo maskeleri → v1.5.x ya da v1.6.0
2. Soak / bellek ölçümü (kurulu v1.4.3, `docs/olcumler/`)
3. Açık tema kontrolü
- Sürüm (v1.4.4: simge ADR-0050 + durum renkleri ADR-0051) kullanıcı isteyince; şimdilik bekliyor (kullanıcı: önce hesap bug'ı)

## Not (kullanıcı)
- UAC / güvenlik duvarı penceresi açabilecek her adımdan önce chatte haber ver (deck testleri LAN'a bağlanır → firewall istemi). Bu pencerelere asla kendin tıklama.

## Dokunma
- `docs/spesifikasyon.md` — tek doğruluk kaynağı; spekten sapma önce ADR
- `target/`, `graphify-out/`, `lowmonitor_full.txt` — üretilmiş/büyük dosyalar, okuma dışı
- Eski oturum worktree'leri temizlendi (2026-11-29). Korunan dallar: `test/soak-24h` (soak.ps1 devam modu), `claude/inspiring-galileo-8b6d07` (v1.2.2 widget düzeltmesi + minimal ajan düzeni; içerik büyük olasılıkla main'de, silmeden önce `git log origin/main` ile karşılaştır)
- main'e doğrudan push yok (pre-push hook); kurulu `Program Files` exe'leri elle değiştirme

## Kritik dosyalar
- `CLAUDE.md` — kurallar · `TODO.md` — milestone durumu · `docs/spesifikasyon.md` — spek
- `docs/devlog/2026-11.md` — gelişim günlüğü · `docs/kararlar/ADR-*.md` — kararlar (son: ADR-0051)
- `crates/lowmon-proto/src/proto.rs` — pipe protokolü (`PROTO` sürümü) · `lowdeck-proto` (LowDeck repo, git `rev`) — telefon protokolü
- `crates/lowmon-tray/src/main.rs` (menü, IP izleme), `crates/lowmon-tray/src/sys.rs` (sensörler, sıcaklık alarmı), `crates/lowmon-deck/src/lib.rs` (hub, dinleyiciler, keşif)

## Doğrulama
- `cargo fmt --check` · `cargo clippy --workspace -- -D warnings` · `cargo test --workspace`
- Kurulum: `cargo build --release --workspace` + `cargo build --profile release-ui -p lowmon-ui` → `& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" /DMyVersion=<sürüm> installer\lowmonitor.iss` → `target\setup\LowMonitor-Setup-<sürüm>.exe`'yi `explorer.exe` ile başlat (Claude araç sürecinden değil; UAC kullanıcıda)

## Kısıtlar / kararlar
- Yasak: tokio/async runtime, PDH, WMI, .NET, WebView (spek §1; istisna ADR-0033 ACPI PDH)
- Rust 1.100.0-msvc, `crt-static`; her `unsafe` üstünde `// SAFETY:`
- Bütçe: CPU < %0,05 toplam, Private WS/Bytes < 3 MB (24 saat)
- Bilinen borçlar (TODO.md "Kısayollar"): firewall portu sabit 47800, ≤ 64 çekirdek

---
## Geri dönüş (Claude Code'a döndüğünde)
> HANDOFF.md'yi oku. Aşağıdaki çıktı <Gemini/OpenCode>'den geldi. Uygulamadan önce mevcut kodla çelişkileri kontrol et, sonra uygula, devlog'a ekle, HANDOFF.md'yi güncelle.
