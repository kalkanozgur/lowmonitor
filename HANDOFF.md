# HANDOFF — LowMonitor
**Güncelleme:** 2026-12-23 · **Güncelleyen:** Claude Code (claude-opus-5-6) · **Kaynak:** `main`, v1.7.0
> En çok 60 satır, üzerine yazılır. Geçmiş ve uzun ayrıntılar `docs/devlog/`'da (son taşıma: 2026-12-23 "HANDOFF ayrıntıları").

## Durum
- v1.7.0 yayında ve kullanıcının PC'sinde kurulu (2026-12-23 10:31); dosyalar yayındaki SHA-256 ile aynı.
- Claude hook'ları üç girişte de `C:\Program Files\LowMonitor`'a bakıyor.
- Tray yükü: tek oturumda ~3 ms/s, iki hesap aynı anda çalışırken ~7 ms/s; ~12 MB.
- Tanılama raporu gizli `lowmonitor-reports` deposuna düşer; sunucu ve anahtar bakımı `infra/diag-worker/README.md`.
- LowDeck (telefon) ve Gemini CLI kullanılmıyor; Antigravity CLI (`agy`) kullanılıyor.

## Açık sorun
- Ayarlar ▸ "Alt ajan ayrıntısı" (`[ai] bubble_agents`) hiçbir şeyi değiştirmiyor: ADR-0068 Faz 2 yok
- v1.7.0 için 24 saatlik yük ve bellek ölçümü yok; servis private belleği (#92 sonrası) da ölçülmedi, bütçe 3 MB
- PawnIO aygıt iznini kurucu vermiyor (ADR-0061 madde 3); son hâli kurulu serviste denenmedi
- `agy usage` zaman aşımında yetim `language_server` kalabilir; Antigravity kapanınca Gemini havuzu yer tutucuya dönüyor
- CLI açıkken süresi dolan Claude girişi yenilenmiyor (`token expired`)
- Task Scheduler'da eski "LowMonitor soak" görevi kalmış olabilir (yönetici PowerShell ile bakılmalı)

## Açık sorular
- `lowmon-ui` veriyi doğrudan servisten mi alsın (rafta, kullanıcı 2026-11-17)?
- Home Assistant olay bildirimi: ETW yetkisi ve özellik anahtarı nasıl olacak? (plan devlog'da)
- MQTT köprüsü, `wss://`, 64'ten çok çekirdek, kod imzalama: spek §15

## Yapılacaklar
- [ ] ADR-0085'i ekranda dene: `DISK %` hücresi, Ayarlar'da yedek yuvadan HDD °C sürükleme; sonra bölüm doluluğu / az yer uyarısı
- [ ] ADR-0079'u dene: Codex hook'larını kur, Codex'te güven ver, balon + simge nabzı + kısa satırlar
- [ ] ADR-0080'i dene: ilk açılışta hook'lar, menü kutuları, Kısa / Uzun
- [ ] ADR-0081'i dene: OpenCode çağrısında simge belirip kalkıyor mu, kırpışma rahatsız ediyor mu
- [ ] ADR-0077'yi ekranda dene: Antigravity ve `agy` kapalıyken soluk son değer; `agy -p` bitince yenilenme
- [ ] OpenCode token / model verisi AI sekmesine (`opencode db --format json`)
- [ ] Elle dene: gerçek Wi-Fi kesintisi, ses tekerleği (ikinci monitör, gizlenen taskbar), arayüzden port değiştirme, kurulumu iptal, USB "Güvenle kaldır", Esc, açık tema, GitHub'dan güncelleme
- [ ] `TaskCreate` / `TaskUpdate` plan araçlarını oku (şimdi yalnız `update_plan`, `TodoWrite`)
- [ ] `docs/referans/2026-12-22-kod-incelemesi.md` "Ayrı oturuma kalanlar" B–E
- [ ] Servis: gece 03:00 bakımının sonucu, dakikalık özet boyutu, `run` modunda Ctrl+C, ölçüm sonrası EcoQoS ve `opt-level` karşılaştırması
- [ ] Süreçler: UAC ile sonlandırmayı SYSTEM sürecinde dene
- [ ] Sıcaklık alarmları servis geçmişine yazılmıyor (yeni ADR gerekir)
- [ ] `lowmon-net` otomatik başlatma; LowDeck Claude etkinlik listesi (rafta)
- [ ] widget-sync: telefonda widget, `lowmonitor-msix-fix` klasörü atlansın mı, exe'ye geçiş

## Sıradaki 3 adım
1. ADR-0068 Faz 2 → 3 (oturum paneli, dönen nokta) ya da o zamana dek ayarı gizle
2. v1.7.0'ı 24 saat ölç (`scripts/soak.ps1`; CPU için `QueryProcessCycleTime`)
3. Elle deneme listesi

## Dokunma
- `docs/spesifikasyon.md` tek doğruluk kaynağı: sapma önce ADR. Kabul edilmiş ADR'nin karar metni değişmez
- `target/`, `graphify-out/`, `lowmonitor_full.txt` okunmaz; takip edilmeyen yerel dosyalar commit'e girmez (`git add -A` yok)
- Kurulu `Program Files` exe'leri elle değiştirilmez; `test/soak-24h` ve `claude/inspiring-galileo-8b6d07` dalları silinmez
- UAC / güvenlik duvarı açabilecek adımdan önce haber ver, o pencerelere tıklama (deck testleri LAN'a bağlanır)

## Doğrulama
`cargo fmt --check` · `cargo clippy --workspace --all-targets -- -D warnings` · `cargo test --workspace`; sürüm `CHANGELOG.md` + main'den elle release (ADR-0062).

> Geri dönüş: HANDOFF.md'yi oku; başka ajandan gelen çıktıyı önce kodla karşılaştır, sonra uygula, devlog'a ekle, bu dosyayı güncelle.
