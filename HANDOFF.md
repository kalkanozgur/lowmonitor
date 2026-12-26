# HANDOFF — LowMonitor
**Güncelleme:** 2026-12-26 · **Güncelleyen:** Claude Code (claude-opus-5-6) · **Kaynak:** `main`, son sürüm v1.7.0 (kurulu)
> En çok 60 satır, üzerine yazılır. Geçmiş ve uzun ayrıntılar `docs/devlog/`'da.

## Durum
- `main`'de v1.7.0'dan sonraki her şey `CHANGELOG.md` > Unreleased'de; sürüm çıkarılmadı (tag kullanıcıda).
- 2026-12-26 gece: sade tray menüsü, sol tık ayarı, yeni simgeler, Süreçler'de G/Ç + GPU + toplamlar, Geçmiş'te iki GPU, performans ve bellek iyileştirmeleri (#160–#169). Elle denenmedi.
- 11:00: GPU uykusu (#171), pencere boyutu ve hücre ızgarası (#172) düzeltildi ve birleşti. Çalışan tray `target\ready-gpu` (main ile aynı tray).
- 24 saatlik soak (`dev-2026-12-25-sayac`) sürüyor; 06:57 kapatmasıyla kesilir, açılışta devam eder. Bu PC'deki derleme ve testler `lowmon-ui` satırlarını şişirdi.
- 12:30: AI sekmesi hızlandırıldı, Geçmiş kart sırası, Canlı'da kota kartları (ADR-0093). `target\ready-gpu` arayüzü bu sürüm; ekranda onay bekliyor.
- 13:00: Süreçler'de "Ağ 24 sa" sütunu (ADR-0094, Windows kaydından). Anlık hız istenirse ETW yalnız sekme açıkken (servis + UAC).
- 14:23: Süreçler'de toplam yazılan G/Ç ve anlık ağ hızı (ADR-0095). Kurulu olan artık lokal `1.7.0-local` paketi (main 27768f7); hız ve UAC algılaması kurulu serviste doğrulandı.
- 15:00: taskbar CPU ortalaması (ADR-0096) ve akıllı sistem göstergesi (ADR-0097: beş ton, çekirdek çubukları, akıllı yuva). Denendi → ADR-0098 (grafik en solda, çalışan GPU) → ADR-0099 (yuva kalktı, `GPU` adları, Canlı'da iki GPU; 18:00'de kuruldu, beğenildi) → ADR-0100 (tık hedefleri, Süreçler şeridi).
- LowDeck (telefon) ve Gemini CLI kullanılmıyor; `agy` kullanılıyor.

## Açık sorun
- Servis belleği hedefin üstünde (soak 8,9 sa: private ort. 3,8 / en çok 5,0 MB, hedef <3 MB); #169 ~0,66 MB düşürmeli, gerçek serviste ölçülmedi
- Ayrık GPU: tray uyandırıyordu (kapalı %0, açık %38). Düzeltildi (ADR-0091): %0,7. GPU yük altında gösterilen değer elle denenmedi.
- ADR-0068 Faz 2 yok; "Alt ajan ayrıntısı" ayarı gizli (`[ai] bubble_agents` korunur)
- PawnIO aygıt iznini kurucu vermiyor (ADR-0061 madde 3); son hâli kurulu serviste denenmedi
- CLI açıkken süresi dolan Claude girişi yenilenmiyor (`token expired`)
- Task Scheduler'da eski "LowMonitor soak" görevi kalmış olabilir (yönetici PowerShell ile bakılmalı)

## Açık sorular
- "Seçili süreç için EcoQoS" düğmesi (başka sürecin ayarını değiştirir): istenir mi?
- `lowmon-ui` veriyi doğrudan servisten mi alsın (rafta, kullanıcı 2026-11-17)?
- Home Assistant olay bildirimi; MQTT, `wss://`, 64'ten çok çekirdek, kod imzalama (spek §15)

## Yapılacaklar
- [ ] Elle dene: göstergeye tık → Canlı, simgeye tık → Süreçler, şerit oynamıyor, pil doluyken `CPU … W`; boşta tray CPU'sunu ölç
- [ ] Elle dene: Süreçler ▸ "Ağ 24 sa" sütunu ve ayrıntıdaki ↓ / ↑ (Ayarlar ▸ Ağ ▸ Veri kullanımı ile karşılaştır)
- [ ] Elle dene: AI açılışı ve iskelet, Geçmiş'te başlıktan sürükle, Canlı kota kartları
- [ ] Elle dene: Ayarlar ▸ Taskbar göstergeleri ızgarasında tıkla aç / sürükle; büyük monitörden dönünce pencere boyutu
- [ ] Gece değişikliklerini elle dene: sağ tık menüsü, sol tık ayarı, simgeler (başlık, görev çubuğu, kısayol), Süreçler sütunları ve toplamları, "Dosya konumunu aç", Geçmiş'te iki GPU
- [ ] ADR-0077, 0079, 0080, 0081, 0085'in denenmemiş kalan yerlerini dene
- [ ] `lowmon-net` `one_sample` boru okumasında zaman aşımı yok (`docs/referans/2026-12-22-kod-incelemesi.md` madde C; B, D, E kodda çözülmüş)
- [ ] Servis: gece 03:00 bakımının sonucu, dakikalık özet boyutu, `run` modunda Ctrl+C, EcoQoS ve `opt-level` karşılaştırması
- [ ] Süreçler: UAC ile sonlandırmayı SYSTEM sürecinde dene
- [ ] Sıcaklık alarmları servis geçmişine yazılmıyor (yeni ADR gerekir)
- [ ] `lowmon-net` otomatik başlatma; LowDeck Claude etkinlik listesi (rafta)
- [ ] `TaskCreate` / `TaskUpdate` plan araçlarını oku
- [ ] widget-sync: telefonda widget, `lowmonitor-msix-fix` klasörü atlansın mı, exe'ye geçiş
- [ ] Elle dene: gerçek Wi-Fi kesintisi, ses tekerleği, port değiştirme, kurulumu iptal, USB "Güvenle kaldır", açık tema, GitHub'dan güncelleme

## Sıradaki 3 adım
1. Evde: `main`'den release derle, tray'i yeniden başlat; ADR-0093, ızgara, pencere boyutu ve gece değişikliklerini elle dene
2. Onayla v1.8.0 (CHANGELOG başlığı + Run workflow), kur
3. Kurulumdan sonra ilk iş: `pwsh -File scripts\soak.ps1 -Install -Name v1.8.0` (bellek ve CPU burada ölçülür)

## Dokunma
- `docs/spesifikasyon.md` tek doğruluk kaynağı: sapma önce ADR. Kabul edilmiş ADR'nin karar metni değişmez
- `target/`, `graphify-out/`, `lowmonitor_full.txt` okunmaz; takip edilmeyen yerel dosyalar commit'e girmez (`git add -A` yok)
- Kurulu `Program Files` exe'leri elle değiştirilmez; `test/soak-24h` ve `claude/inspiring-galileo-8b6d07` dalları silinmez
- UAC / güvenlik duvarı açabilecek adımdan önce haber ver, o pencerelere tıklama (deck testleri LAN'a bağlanır)

## Doğrulama
`cargo fmt --check` · `cargo clippy --workspace --all-targets -- -D warnings` · `cargo test --workspace`; sürüm `CHANGELOG.md` + main'den elle release (ADR-0062).

> Geri dönüş: HANDOFF.md'yi oku; başka ajandan gelen çıktıyı önce kodla karşılaştır, sonra uygula, devlog'a ekle, bu dosyayı güncelle.
