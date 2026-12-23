# HANDOFF — LowMonitor
**Güncelleme:** 2026-12-23 · **Güncelleyen:** Claude Code (claude-opus-5-6) · **Kaynak durumu:** `main` `0b258f2` (v1.7.0). Eski devirler git geçmişinde ve `docs/devlog/`'da.

## Devir (2026-12-23) — v1.7.0
**Durum:** v1.6.1'den beri altı konsey serisi (PR #135–#140), `lowvolume` 0.1.2 (#141), girişsiz tanılama raporu (#142, #143), kayan yazı düzeltmesi ve sürüm (#144). Belgeler v1.7.0'a göre tarandı.
- Kurulumdan sonra (kullanıcı): tray menüsünden Claude hook'larını yeniden kur. Hook'lar o zamana dek bu worktree'nin `target\r6`'sına bakar; **ondan önce `target\r6` silinmez**.
- GitHub anahtarının süresi dolunca rapor gönderimi `HTTP 502` verir: `infra/diag-worker/README.md` > Bakım. `preview_urls = false` canlıya sonraki `wrangler deploy` ile geçer.

**Açık sorun**
- Ayarlar ▸ "Alt ajan ayrıntısı" (`[ai] bubble_agents`) kaydedilir ama hiçbir şeyi değiştirmez: ADR-0068 Faz 2 paneli yok. Ya Faz 2 yapılır ya ayar gizlenir.
- v1.7.0'ın canlı tray yükü ve 24 saatlik belleği ölçülmedi (`docs/olcumler/`; `TotalProcessorTime` değil `QueryProcessCycleTime` kullan).
- Denenmedi: gerçek Wi-Fi kesintisi, `lowvolume` 0.1.2 fiziksel tekerlek / ikinci monitör / gizlenen taskbar, arayüzden port değiştirme, kurulum sihirbazını iptal, USB "Güvenle kaldır", canlı Esc.
- PawnIO aygıt iznini kurucu vermiyor (ADR-0061 madde 3); son hâli kurulu serviste denenmedi, IOCTL maliyeti ölçülmedi.
- `TaskCreate` / `TaskUpdate` plan araçları okunmuyor (yalnız `update_plan`, `TodoWrite`).
- `agy usage` zaman aşımında yetim `language_server` kalabilir (gözlenmedi); Antigravity kapanınca Gemini havuzu yer tutucuya dönüyor.

**Sıradaki 3 adım**
1. ADR-0068 Faz 2 → 3: oturum paneli, dönen nokta (`bubble_agents` o zaman işe yarar)
2. v1.7.0 ölçümü: tray ms/s ve 24 saat bellek
3. `docs/referans/2026-12-22-kod-incelemesi.md` "Ayrı oturuma kalanlar" B–E

## widget-sync (`scripts/widget-sync/`)
HANDOFF'ların açık maddelerini (proje başına ≤ 3) Todoist `HANDOFF` projesine yazar; hook ve görev betiği ana checkout yolundan çağırır.
- Kalan: telefonda widget yapılmadı; `lowmonitor-msix-fix` kopya klasörü listeden atlansın mı; exe'ye geçiş (kullanıcı onayı).

## Açık sorun / blokaj
- **İki Claude hesabı (ADR-0052, v1.4.4):** ikinci hesap ek Claude Code girişiyle (`%USERPROFILE%\.claude-work`, `CLAUDE_CONFIG_DIR` ile `/login`); claude.ai sessionKey yolu Cloudflare challenge yüzünden kullanılamaz. Elle test 2026-12-08 19:26: `.claude` → 006147e8 (kişisel), `.claude-work` → 5f5115f2 (iş), gösterge S 1% / W 12%, aktif hesap `account.txt` ile yeniden açılışta korunuyor
- CLI açıkken süresi dolan OAuth token'ı yenilenmez (`token expired`) — ayrı konu
- Codex ücretli plan (5 sa / 7 g) çıktısı görülmedi; ücretsiz planda 30 günlük pencere `W`'de
- svc Private Bytes (#92 ETW tamponları) kurulu build'le ölçülmedi; bütçe 3 MB (önceki koşu aştı)
- Servis `state.bin` atomik yazımı kurulu servis ACL'iyle denenmedi (açılamazsa düz yazıma düşer)
- Açık tema canlı kontrolü (simge, balon, S/W) yok
- GitHub'dan güncelleme yolunun gerçek release ile denenmesi bekliyor
- Task Scheduler "LowMonitor soak" görevi hâlâ kayıtlı ve silinen worktree'deki `soak.ps1`'i arıyor → yönetici PowerShell'den sil (`Unregister-ScheduledTask -TaskName 'LowMonitor soak' -Confirm:$false`)
- v1.3.0 soak CSV'leri (`docs/olcumler/2026-11-24_v1.3.0-soak.csv`, `…-local-soak.csv`) ana checkout'ta takip edilmeyen dosya; kabul raporu yazılmadı (soak 6,7 sa'te bitti, svc Private Bytes bütçeyi aştı → #92 sonrası yeni ölçüm gerekir)
- Ana checkout'ta yerel `main` eski olabilir; `git pull`

## Yapılacaklar
> Bilgisayardan o an yapılabilecek proje işleri. Kullanıcının sonra yapacağı işler → Todoist (`todoist-add`). Proje kökünde `TODO.md` yok.

- [ ] **Ayrı oturum (kullanıcı, 2026-11-20): LowDeck telefonda Claude etkinlik listesi** (proje · araç / ayrıntı). LowDeck proto: `TOPIC_ACTIVITY = 32`, `S2C::Activity(Vec<ActivityItem>)` enum sonuna (`ActivityItem { project, kind, tool, detail, at }`, ≤ `AI_TEXT_MAX`), `PROTO_VERSION` 4 kalır; telefon AI sayfasında liste; LM: rev güncelle, `Hub::set_activity` (`set_ai` kalıbı), tray `activity_changed` sonrası yayın. Kullanıcı telefon uygulamasında başka değişiklikler de yapacak
- [ ] **Sonra (kullanıcı, 2026-11-20): Home Assistant olay bildirimi.** Opsiyonel modül, feature flag ile kapalı başlar; kapalıyken idle tüketim değişmez, çekirdek logger tüketimi artmaz. Kod yazmadan önce plan + dosya listesi + onay; yeni bağımlılık gerekçeli.
  - Kapsam: (1) UAC istemi algılama: ETW `Microsoft-Windows-Kernel-Process`, `consent.exe` başla/bitir (polling yok); (2) eşik alarmları CPU/RAM/disk/sıcaklık, config'ten, debounce/cooldown; (3) çıkış: HA webhook HTTP POST `http://<HA_IP>:8123/api/webhook/<id>` (URL config'te), JSON `{event, ts, detail}`, bağlantı yalnız olay anında. MQTT sonra.
  - Kapsam dışı: telefon istemcisi, GPU. (Firewall dialog algılama yapıldı: ADR-0037 eki.)
  - Ön analiz (2026-11-20): eşik + debounce/cooldown **zaten var** (servis `lowmon-core` `AlarmRule`, ADR-0028; sıcaklık tray `lowmon-tray/src/sys.rs` `temp_edges`) → yeni motor değil, mevcut olay akışına (`Hub::push_event`) webhook çıkışı. HTTP istemcisi **zaten var** (`lowmon-ai` WinHTTP, `crates/lowmon-ai/src/win.rs`) → yeni bağımlılık yok; en doğal yer tray (servisin LocalService ağ yetkisine dokunulmaz).
  - Açık kararlar (ADR): ETW gerçek zamanlı oturumu yönetici / "Performance Log Users" ister — servis LocalService (ADR-0004), tray yükseltilmemiş → servis SID'ine grup, ayrı yükseltilmiş süreç ya da SYSTEM görev? Feature flag = Cargo feature mı config anahtarı mı (ikisi)? Spek §"Sonra" `MQTT → Home Assistant` satırıyla birleşir
- [ ] Sıcaklık alarmları servis olay deposuna yazılmıyor (Geçmiş'te yok); gerekirse servis tarafı sensör kuralı (yeni ADR)
- [~] CPU: toplayıcılar ~0,5 ms/s (Top-N %83, [bench](docs/olcumler/2026-11-15_toplayici-bench.md)); servis 1,45–2,26 ms/s → ~1 ms/s fark açık. Soak sonrası EcoQoS açık/kapalı karşılaştır
- [ ] Soak sonrası: aynı koşullarda `opt-level` 3 / "s" / "z" karşılaştırması (CPU + exe boyutu)
- [ ] Servis modunda ilk gece 03:00 retention çalışmasının sonucu (export ile kontrol)
- [ ] Dakikalık özet segmentinin gerçek boyutu (7 gün sonra veya elle tetikleyerek)
- [ ] Ctrl+C ile `run` modunda temiz kapanış testi
- [ ] `lowmon-ui` Süreçler: UAC ile sonlandırma (`--kill`, başka kullanıcı/SYSTEM süreci) canlı doğrulanmadı (2026-11-16 atlandı; öneri: SYSTEM zamanlanmış görevde `ping -t`)
- [ ] `lowdeck-proto` rev'i: LowDeck'te proto değişirse `lowmon-deck`/`lowmon-ui` git rev'i güncellenir; `lowmon-proto` `PROTO` artarsa deck `servis: BadHello` loglar
- [ ] Rafta (2026-11-17, kullanıcı): `lowmon-ui` veriyi doğrudan servisten (`lowmon-svc` pipe) alsın; şu an yalnız tray'deki deck üzerinden (ADR-0031), tray kapalıyken boş. Seçenekler: hibrit (metrik/olay/geçmiş pipe, AI bandı deck) ya da tamamen doğrudan; yeni ADR gerekir
- [ ] `install.ps1` Claude masaüstü oturumundan çalıştırılınca HKCU ve AppData yazmaları sanallaşıyor (2026-11-17: `ClaudeUsageBar` Run kaydı gerçekte silinmemiş, eski widget açılışta geri gelmiş; elle düzeltildi). Kurulumu normal yönetici PowerShell'inden çalıştır ya da betiğe uyarı ekle
- [ ] ADR-0033 taskbar sistem ızgarası: ~~Faz 1 `lowmon-sensors` (D3DKMT GPU, disk °C, ACPI termal bölge + ölçüm)~~ ✅ → ~~2 çok bloklu `lowmon-taskbar` + tray~~ ✅ → ~~3 diğer monitör~~ ✅ (monitör tak / çıkar canlı denenmedi) → 4 geçmiş/telefon (ayrı karar)
- [~] M1: CPU/RAM/Disk/Ağ/Top-N toplayıcı — 24 saatte CPU < %0.05, Private WS / Private Bytes < 3 MB — kod tamam, 24 saat soak bekliyor
- [~] M2: şifreli + zincirli log, seal, retention, `lwm-dump` — kod tamam; servis kurulum testi soak sonrası
- [~] M4: `QueryRange` ✅, Export öncesi flush ✅, `Control` Pause/Resume/ReloadConfig ✅ (2026-11-15). ReloadConfig'te çalışırken `interval_ms` + `lwm-dump` etiketi ✅. Kalan: servis ayarları `lowmon-ui --service-settings` (ADR-0030 eki; `lowmon-elev` iptal), uçtan uca Admin testi (soak sonrası). UI `lowmon-ui` (ADR-0031)
- [~] M5: alarmlar + bildirim — tasarım ✅ [ADR-0028](docs/kararlar/ADR-0028-alarm-ve-event.md) (2026-11-15); kod: config ayrıştırma + durum makinesi + tablo testleri ✅ (adım 1); REC_EVENT (SCHEMA 2) ✅ (adım 2); döngü + sistem olayları ✅ (adım 3); pipe CH_EVENT/Alarms ✅ (adım 4a); tray balonu ✅ (adım 4b); lowmon-net `alarms` ✅ (adım 4c); Event yolu balonu canlı görüldü ✅; kalan: bağlanış balonu canlı gözlemi, nihai kabul soak'u, lowmon-net `alarms`
- [~] M6: M6a–c kod tamam; M6d kurulum (`install.ps1`, firewall) + **telefon kabul testi ✅ 2026-11-15** (Samsung M21, LAN). Kalan: `lowmon-net` HKCU Run/otomatik başlatma (şimdilik elle, konsol), uzun süreli ölçüm; `bind` sabit IP → DHCP rezervasyonu

### Kısayollar (`shortcut:` borcu)
- Kopya Claude girişi `accounts.txt` org önbelleğiyle düşer: yeni kopya ilk sorgudan ve tray yeniden açılışından sonra kaybolur; varsayılan giriş başka hesaba geçerse `accounts.txt` silinene dek gizli
- Firewall kuralı portu sabit 47800
- Anahtar bellekten silinmiyor (zeroize yok)
- Tray ikonu sabit 16 px (DPI); menüden autostart kayıt hatası sessiz
- `install.ps1`: farklı admin hesabıyla yükseltilirse HKCU/`%APPDATA%` (autostart, UiExe temizliği, deck.toml portu) o hesabınki
- VPN/vEthernet sayılmıyor; ≤ 64 çekirdek; testler %TEMP%'te `lowmon-test-*` bırakıyor

### Fikirler
- [ ] Rafta (2026-11-15, LowDeck'ten): `lowmon-ui` Süreçler'de öncelik / EcoQoS / affinity
- [ ] `lowmon-gpu` (NVML) tasarımı
- [ ] MQTT köprüsü: `lowmon-net` modülü mü, ayrı exe mi?
- [ ] `wss://` gerekli mi?
- [~] `opt-level = "s"` vs `3`: `lowmon-ui` → `release-ui` ("s", [ölçüm](docs/olcumler/2026-11-16_lowmon-ui-opt.md)); svc/tray soak sonrası
- [ ] > 64 çekirdek (processor group)
- [ ] Kod imzalama

## Not (kullanıcı)
- UAC / güvenlik duvarı penceresi açabilecek her adımdan önce chatte haber ver (deck testleri LAN'a bağlanır → firewall istemi). Bu pencerelere asla kendin tıklama.

## Dokunma
- `docs/spesifikasyon.md` — tek doğruluk kaynağı; spekten sapma önce ADR
- `target/`, `graphify-out/`, `lowmonitor_full.txt` — üretilmiş/büyük dosyalar, okuma dışı
- Eski oturum worktree'leri temizlendi (2026-11-29). Korunan dallar: `test/soak-24h` (soak.ps1 devam modu), `claude/inspiring-galileo-8b6d07` (v1.2.2 widget düzeltmesi + minimal ajan düzeni; içerik büyük olasılıkla main'de, silmeden önce `git log origin/main` ile karşılaştır)
- main'e doğrudan push yok (pre-push hook); kurulu `Program Files` exe'leri elle değiştirme

## Kritik dosyalar
- `CLAUDE.md` — kurallar · "Yapılacaklar" (bu dosya) — milestone durumu · `docs/spesifikasyon.md` — spek
- `docs/devlog/2026-12.md` — gelişim günlüğü · `docs/kararlar/ADR-*.md` — kararlar
- `crates/lowmon-ai/src/antigravity.rs` — Gemini kotası (yerel RPC + `agy usage` yedeği) · `crates/lowmon-tray/src/ai.rs` — taskbar AI işçisi/blokları · `crates/lowmon-ui/src/aitab.rs` — AI sekmesi
- `crates/lowmon-proto/src/proto.rs` — pipe protokolü (`PROTO` sürümü) · `lowdeck-proto` (LowDeck repo, git `rev`) — telefon protokolü
- `crates/lowmon-tray/src/main.rs` (menü, IP izleme), `crates/lowmon-tray/src/sys.rs` (sensörler, sıcaklık alarmı), `crates/lowmon-deck/src/lib.rs` (hub, dinleyiciler, keşif)

## Doğrulama
- `cargo fmt --check` · `cargo clippy --workspace -- -D warnings` · `cargo test --workspace`
- Kurulum: `cargo build --release --workspace` + `cargo build --profile release-ui -p lowmon-ui` → `& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" /DMyVersion=<sürüm> installer\lowmonitor.iss` → `target\setup\LowMonitor-Setup-<sürüm>.exe`'yi `explorer.exe` ile başlat (Claude araç sürecinden değil; UAC kullanıcıda)

## Kısıtlar / kararlar
- Yasaklar: `CLAUDE.md` > Rust
- Rust 1.100.0-msvc, `crt-static`; her `unsafe` üstünde `// SAFETY:`
- Bütçe: CPU < %0,05 toplam, Private WS/Bytes < 3 MB (24 saat)
- Bilinen borçlar (Yapılacaklar > "Kısayollar"): firewall portu sabit 47800, ≤ 64 çekirdek

---
## Geri dönüş (Claude Code'a döndüğünde)
> HANDOFF.md'yi oku. Aşağıdaki çıktı <Gemini/OpenCode>'den geldi. Uygulamadan önce mevcut kodla çelişkileri kontrol et, sonra uygula, devlog'a ekle, HANDOFF.md'yi güncelle.
