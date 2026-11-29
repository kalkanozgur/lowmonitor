# HANDOFF — LowMonitor
**Güncelleme:** 2026-11-29 · **Güncelleyen:** Claude Code · **Kaynak durumu:** main = v1.4.1 (kurulu)

## Durum
v1.4.0 yayında. v1.4.1: AI sağlayıcı altyapısı (ADR-0046: `side` / `rotate`, Claude + Codex/Gemini yer tutucu), hep görünür S/W göstergesi + Claude simgesi (ADR-0045), UI metinleri taskbar biçiminde, tanılama maskelemesi + atomik `tokens.bin`/`state.bin`, günlük güncelleme denetimi yalnız MINOR/MAJOR. Rust workspace: svc, tray, ui, net, deck, taskbar, ai, sensors, core, proto + lwm-dump, lowmon-hook; Inno Setup kurucusu (ADR-0038).

**Sıradaki sürüm v1.5.0** = Codex + Gemini (Antigravity) okuyucuları.

## Son yapılanlar (2026-11-29)
- ADR-0045 (hep görünür, S/W, simge `claude.a8`), ADR-0046 (sağlayıcılar, menü), UI ortak `lowmon-core::fmt::rate`, `lowmon-core::fs::write_atomic`, `diag.rs` maskeleme, `update::is_feature_update`
- Code review: simge boyut sınırı, `rotate_sec` taşması, `[ai] # yorum` başlığı düzeltildi

## Açık sorun / blokaj
- **ADR-0047:** Codex / Gemini kullanım verisi kaynağı bilinmiyor; araştırma `docs/referans/ai-saglayicilari-arastirma.md`. Codex kurulu değil (`~\.codex` yok); Antigravity kotayı ağdan yeniliyor (`quota_manager`), yerel dosyada yüzde yok. Logo maskeleri (`crates/lowmon-taskbar/src/*.a8`) yok → baş harf çizilir
- svc Private Bytes (#92 ETW tamponları) kurulu build'le ölçülmedi; bütçe 3 MB (önceki koşu aştı)
- Servis `state.bin` atomik yazımı kurulu servis ACL'iyle denenmedi (açılamazsa düz yazıma düşer)
- Açık tema canlı kontrolü (simge, balon, S/W) yok
- GitHub'dan güncelleme yolunun gerçek release ile denenmesi bekliyor
- Task Scheduler "LowMonitor soak" görevi hâlâ kayıtlı ve silinen worktree'deki `soak.ps1`'i arıyor → yönetici PowerShell'den sil (`Unregister-ScheduledTask -TaskName 'LowMonitor soak' -Confirm:$false`)
- v1.3.0 soak CSV'leri (`docs/olcumler/2026-11-24_v1.3.0-soak.csv`, `…-local-soak.csv`) ana checkout'ta takip edilmeyen dosya; kabul raporu yazılmadı (soak 6,7 sa'te bitti, svc Private Bytes bütçeyi aştı → #92 sonrası yeni ölçüm gerekir)
- Ana checkout'ta yerel `main` eski olabilir; `git pull`

## Sıradaki adımlar
1. Codex/Gemini veri kaynağı araştırması → ADR-0047 kararı → okuyucular + logo maskeleri → v1.5.0
2. Soak / bellek ölçümü (kurulu v1.4.1, `docs/olcumler/`)
3. Açık tema kontrolü

## Not (kullanıcı)
- UAC / güvenlik duvarı penceresi açabilecek her adımdan önce chatte haber ver (deck testleri LAN'a bağlanır → firewall istemi). Bu pencerelere asla kendin tıklama.

## Dokunma
- `docs/spesifikasyon.md` — tek doğruluk kaynağı; spekten sapma önce ADR
- `target/`, `graphify-out/`, `lowmonitor_full.txt` — üretilmiş/büyük dosyalar, okuma dışı
- Eski oturum worktree'leri temizlendi (2026-11-29). Korunan dallar: `test/soak-24h` (soak.ps1 devam modu), `claude/inspiring-galileo-8b6d07` (v1.2.2 widget düzeltmesi + minimal ajan düzeni; içerik büyük olasılıkla main'de, silmeden önce `git log origin/main` ile karşılaştır)
- main'e doğrudan push yok (pre-push hook); kurulu `Program Files` exe'leri elle değiştirme

## Kritik dosyalar
- `CLAUDE.md` — kurallar · `TODO.md` — milestone durumu · `docs/spesifikasyon.md` — spek
- `docs/devlog/2026-11.md` — gelişim günlüğü · `docs/kararlar/ADR-*.md` — kararlar (son: ADR-0043)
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
