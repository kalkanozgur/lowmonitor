# HANDOFF — LowMonitor
**Güncelleme:** 2026-12-28 · **Güncelleyen:** Claude Code (claude-opus-5-6) · **Kaynak:** `main` (`4260196`) + PR #190 (ADR-0103), son sürüm v1.7.0
> En çok 60 satır, üzerine yazılır. Geçmiş ve uzun ayrıntılar `docs/devlog/`'da.

## Durum
- `main`, v1.7.0'dan ~40 commit ileride (`CHANGELOG.md` > Unreleased, ADR-0077–0103); sürüm çıkarılmadı, sıradaki v1.8.0 (onay ve tag kullanıcıda). Her merge `dev` ön sürümünü yeniler.
- Kurulu: `dev` derlemesi (`4260196`, 2026-12-28 00:33). ADR-0103 henüz kurulu değil: ayrı portta deneme sunucusuyla denendi (devlog 2026-12-28).
- 24 saatlik soak bitti (`docs/olcumler/soak/dev-2026-12-25-sayac/report.md`): araya derlemeler girdiği için sürüm kanıtı sayılmaz.
- ADR-0101 kurulu sürümde denendi: tam ekranda gizleme (test penceresi, iki monitör), arka plan satırı (gerçek `Stop` hook'u), Codex bloğu.
- ADR-0102 kurulu: üzerine kurulum klasör denetiminden geçti, 31 günlük geçmiş duruyor. Saat, bozuk dosya ve dolu disk yolları yalnız testte. Durma kodu düzeltmesi (#189) gerçek kapanışta doğrulandı.

## Repo haritası
- `docs/referans/repo-haritasi.md`: süreçler, kanallar, dosyalar, crate başına modüller, "şunu değiştirmek istiyorum" tablosu. Önce onu oku; crate ya da kanal değişince güncelle.
- Atla: `target/`, `graphify-out/` (yerel, güncelliği bilinmiyor), `lowmonitor_full.txt`.

## Açık sorun
- Servis belleği hedefin üstünde (soak 24 sa: private ort. 3,6 / en çok 5,0 MB, hedef <3 MB); #169'un etkisi ayrı ölçülmedi
- Ayrık GPU: tray uyandırıyordu (kapalı %0, açık %38). Düzeltildi (ADR-0091): %0,7. GPU yük altında gösterilen değer elle denenmedi.
- ADR-0068 Faz 2 yok; "Alt ajan ayrıntısı" ayarı gizli (`[ai] bubble_agents` korunur)
- PawnIO aygıt iznini kurucu vermiyor (ADR-0061 madde 3); son hâli kurulu serviste denenmedi
- CLI açıkken süresi dolan Claude girişi yenilenmiyor (`token expired`)
- Task Scheduler'da eski "LowMonitor soak" görevi kalmış olabilir (yönetici PowerShell ile bakılmalı)

## Açık sorular
- "Seçili süreç için EcoQoS" düğmesi (başka sürecin ayarını değiştirir): istenir mi?
- `lowmon-ui` Canlı, Geçmiş ve Olaylar'ı doğrudan servisten mi alsın (250–500 satır; ADR-0103 ayrı karara bıraktı, öneri: sonra)?
- Home Assistant olay bildirimi; MQTT, `wss://`, 64'ten çok çekirdek, kod imzalama (spek §15)

## Yapılacaklar
- [ ] ADR-0103'ü kurulu sürümde dene: tray'i kapat (uyarı + "Başlat"), Wi-Fi değiştir (grafik silinmemeli), yönetici servis penceresi açıkken normal pencere
- [ ] ADR-0101 kalanlar: gerçek tam ekran video / F11 / oyun; gizli balonken AI bloğuna tık; `↻`, araç süresi, alt ajan satırı, izin bekleyen araç
- [ ] Tam ekran pencerede göstergeye tıkla (#183: küçülmemeli); boşta tray CPU'sunu ölç
- [ ] Elle dene: Süreçler ▸ "Ağ 24 sa" sütunu ve ayrıntıdaki ↓ / ↑ (Ayarlar ▸ Ağ ▸ Veri kullanımı ile karşılaştır)
- [ ] Elle dene: AI açılışı ve iskelet, Geçmiş'te başlıktan sürükle, Canlı kota kartları
- [ ] Elle dene: Ayarlar ▸ Taskbar göstergeleri ızgarasında tıkla aç / sürükle; büyük monitörden dönünce pencere boyutu
- [ ] Gece değişikliklerini elle dene: sağ tık menüsü, sol tık ayarı, simgeler (başlık, görev çubuğu, kısayol), Süreçler sütunları ve toplamları, "Dosya konumunu aç", Geçmiş'te iki GPU
- [ ] ADR-0077, 0079, 0080, 0081, 0085'in kalan yerlerini dene; `lowmon-net` `one_sample` boru okumasında zaman aşımı yok (`docs/referans/2026-12-22-kod-incelemesi.md` madde C; B, D, E kodda çözülmüş)
- [ ] Servis: gece 03:00 bakımının sonucu, dakikalık özet boyutu, `run` modunda Ctrl+C, EcoQoS ve `opt-level` karşılaştırması
- [ ] Süreçler: UAC ile sonlandırmayı SYSTEM sürecinde dene
- [ ] Sıcaklık alarmları servis geçmişine yazılmıyor (yeni ADR gerekir)
- [ ] `lowmon-net` otomatik başlatma; LowDeck Claude etkinlik listesi (rafta)
- [ ] `TaskCreate` / `TaskUpdate` plan araçlarını oku
- [ ] widget-sync: telefonda widget, `lowmonitor-msix-fix` klasörü atlansın mı, exe'ye geçiş
- [ ] Elle dene: gerçek Wi-Fi kesintisi, ses tekerleği, port değiştirme, kurulumu iptal, USB "Güvenle kaldır", açık tema, GitHub'dan güncelleme

## Sıradaki 3 adım
1. ADR-0103'ü içeren `dev` derlemesini kur ve ekranda dene; boşta tray CPU ölçümü
2. Kalan elle denemeler, sonra onayla v1.8.0 (CHANGELOG başlığı + Run workflow, iki işli akışı izle: ADR-0102), kur
3. Kurulumdan sonra ilk iş: `pwsh -File scripts\soak.ps1 -Install -Name v1.8.0` (bellek ve CPU burada ölçülür)

## Dokunma
- `docs/spesifikasyon.md` tek doğruluk kaynağı: sapma önce ADR. Kabul edilmiş ADR'nin karar metni değişmez
- `target/`, `graphify-out/`, `lowmonitor_full.txt` okunmaz; takip edilmeyen yerel dosyalar commit'e girmez (`git add -A` yok)
- Kurulu `Program Files` exe'leri elle değiştirilmez; `test/soak-24h` ve `claude/inspiring-galileo-8b6d07` dalları silinmez
- UAC / güvenlik duvarı açabilecek adımdan önce haber ver, o pencerelere tıklama (deck testleri LAN'a bağlanır)

## Doğrulama
`cargo fmt --check` · `cargo clippy --workspace --all-targets -- -D warnings` · `cargo test --workspace`; sürüm `CHANGELOG.md` + main'den elle release (ADR-0062).

> Geri dönüş: HANDOFF.md'yi oku; başka ajandan gelen çıktıyı önce kodla karşılaştır, sonra uygula, devlog'a ekle, bu dosyayı güncelle.
