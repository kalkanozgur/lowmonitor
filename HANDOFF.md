# HANDOFF — LowMonitor
**Güncelleme:** 2026-12-08 · **Güncelleyen:** Claude Code · **Kaynak durumu:** main `d4d39b7` (v1.4.3 yayında; sonrasında PR #104 uygulama simgesi, ADR-0050, sürümlenmedi). Yerelde main build'i kurulu

## Durum
v1.4.1 kurulu. **v1.4.2** (bu PR; yama sürümü, günlük otomatik denetim duyurmaz): Codex okuyucusu (yerel `rollout-*.jsonl`, ADR-0047), `col_gap_px` 4, code review düzeltmeleri (#99). Gemini (Antigravity) yok: yerel RPC CSRF belirteci istiyor, belirteç komut satırında değil (`--read_host_bridge_token_from_stdin`); belirteci başka sürecin stdin'inden / belleğinden çıkarmak reddedildi. Rust workspace: svc, tray, ui, net, deck, taskbar, ai, sensors, core, proto + lwm-dump, lowmon-hook; Inno Setup kurucusu (ADR-0038).

## Son yapılanlar (2026-12-08) — issue #101, ADR-0048
- Dal `fix/issue-101` (main'den, main origin'in 2 commit önünde: CLAUDE-RULES docs). AI giriş hatası tooltip `⚠` + turuncu simge + `claude` ipucu; hook kurulumunda deneme balonu; `[ai] bubble_pt`; bekleyen balona tık → oturum penceresi (`lowmon-hook` `hwnd` alanı); ACPI yoksa HWiNFO paylaşılan belleğinden CPU °C; `build.rs` manifest yolu çalışma anında
- fmt / clippy / `cargo test --workspace` temiz (244 geçti, 4 yok sayıldı). Balon tıklaması Claude masaüstünde elle doğrulandı (2026-12-08). **Elle test edilmedi:** deneme balonu, tooltip; HWiNFO yolu bu makinede denenemez (ACPI var, HWiNFO yok)

## Önceki (2026-12-01)
- ADR-0047 kabul + Codex okuyucusu (`lowmon-ai/src/codex.rs`, pencere süresine göre S/W; gerçek ücretsiz plan dosyasında `W %1`), Antigravity canlı denemesi (CSRF engeli), `col_gap_px`, code review düzeltmeleri (#99)

## Açık sorun / blokaj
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
0. **Claude durum renkleri + kalıcı balon** — ADR-0051, dal `feat/claude-states` (kod + test tamam; elle test ve CPU ölçümü bekliyor)
1. Gemini veri kaynağı (Antigravity kota isteği / Gemini CLI) → okuyucu + logo maskeleri → v1.5.x ya da v1.6.0
2. Soak / bellek ölçümü (kurulu v1.4.3, `docs/olcumler/`)
3. Açık tema kontrolü
- Sürüm (v1.4.4: uygulama simgesi, ADR-0050) kullanıcı isteyince; şimdilik bekliyor

### 0. Claude durum renkleri + kalıcı balon (tasarım notu)
Amaç: Claude oturumunun durumu tek bakışta simgenin renginden okunsun; balon iş bitince de kullanıcı görene kadar kalsın ve her durumda tıklanınca o oturuma götürsün.

| Durum | Tetik (hook, `activity.rs`) | Claude simgesi | Balon |
|---|---|---|---|
| İşlemde | `UserPromptSubmit`, `PreToolUse`, `PostToolUse` → `Kind::Working` | Sarı ↔ beyaz yanıp söner | Açık |
| Girdi bekliyor | `Notification`, `PreToolUse(AskUserQuestion)` → `Kind::Waiting` | Turuncu, sabit | Açık, solmaz (bugünkü gibi) |
| Hata | **Yeni `Kind::Error`** | Kırmızı, sabit | Açık, hata metniyle |
| Bitti | `Stop` → `Kind::Done` | Yeşil, sabit | **Kendiliğinden kapanmaz** (bugün 10 s'de soluyor) |
| Tüm durumlar | — | — | Tıklayınca ilgili oturumun penceresi öne gelir |

Bugünkü koddan farklar:
- `Kind` = Waiting / Working / Done; hata durumu yok. Hangi hook hatayı bildiriyor? Aday: `StopFailure`, `PostToolUseFailure` (doğrulanmadı: Claude Code hook belgesine bakılmalı).
- `ai.rs`: `fade = kind != Waiting` (`FADE_AFTER_MS` 10 s) → yalnız Working'te soluyor olmalı; ya da hiç solmamalı (açık soru).
- `activity.rs`: `DONE_SEC = 5` Done oturumunu 5 s'de düşürüyor → Done kalıcı olmalı.
- Tık: `waiting_window()` yalnız Waiting oturumunda pencere veriyor; `lowmon-hook` `hwnd`'yi yalnız `may_wait` olaylarında gönderiyor. Her olayda göndermek her olayda süreç ağacını gezmek demek → oturum başına önbellek (ilk olayda bul, `session_id` ile sakla).
- Renkler: turuncu `#F0A030` ve kırmızı `#E5484D` tema token'ı olarak var; sarı için `#FFB74D` (sıcaklık rengi) kullanılabilir. **Yeşil token yok** → yeni token (ör. `#4CAF50`), açık temada kontrast kontrolü (WCAG).
- Yanıp sönme: zamanlayıcıyla yeniden çizim; CPU/GPU bütçesi (spek §1) ölçülmeli. Öneri: ~1 Hz, yalnız Working varken zamanlayıcı açık.

Oturum başında kullanıcıya sorulacaklar (soru kartı):
1. "Claude simgesi" hangisi: taskbar AI şeridindeki Claude logosu mu, tray bildirim alanı simgesi mi, ikisi de mi?
2. Done balonu ne zaman kapanır: tıklayınca mı, sonraki olayda mı, ikisinde de mi?
3. Birden çok oturum: simge rengi hangi oturumu yansıtır (öncelik: Hata > Bekliyor > İşlemde > Bitti?).
4. Yanıp sönme hızı ve açık temadaki sarı/beyaz ayrımı.

Yapılış: ADR-0051 (durum makinesi + renkler) → spek güncellemesi → `lowmon-ai` (Kind + testler) → `lowmon-hook` (hwnd her olayda) → `lowmon-taskbar` / `lowmon-tray` (renk, yanıp sönme, solma kuralı) → elle test (Claude masaüstünde).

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
