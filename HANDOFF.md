# HANDOFF — LowMonitor
**Güncelleme:** 2026-12-29 · **Güncelleyen:** Claude Code (claude-opus-5-6) · **Kaynak:** `main`, son sürüm v1.8.0
> En çok 60 satır, üzerine yazılır. Geçmiş ve uzun ayrıntılar `docs/devlog/`'da.

## Durum
- v1.8.0 yayında (2026-12-28, main'den elle release, `975f8df`; ADR-0077–0103). Her merge `dev` ön sürümünü yeniler.
- Kurulu: v1.8.0 (2026-12-28 11:42, uygulama içi güncellemeyle); dosyalar yayındaki SHA-256 ile aynı. ADR-0103 kurulu sürümde denendi.
- v1.8.0 soak'ı sürüyor (6,65 / 24 sa, 2026-12-29 08:45; PC uykudayken sayılmaz): servis 2,05 ms/s, 2,9 / 3,0 MB; tray 6,95 ms/s (boşta 4,23), 18,2 / 20,1 MB. Tray tutamaç artışı bulundu, düzeltildi (`main`'de, v1.8.0'da yok).
- ADR-0101 kurulu sürümde denendi: tam ekranda gizleme (test penceresi, iki monitör), arka plan satırı (gerçek `Stop` hook'u), Codex bloğu.
- ADR-0102 kurulu: üzerine kurulum klasör denetiminden geçti, 31 günlük geçmiş duruyor. Saat, bozuk dosya ve dolu disk yolları yalnız testte. Durma kodu düzeltmesi (#189) gerçek kapanışta doğrulandı.

## Repo haritası
- `docs/referans/repo-haritasi.md`: süreçler, kanallar, dosyalar, crate başına modüller, "şunu değiştirmek istiyorum" tablosu. Önce onu oku; crate ya da kanal değişince güncelle.
- Atla: `target/`, `graphify-out/` (yerel, güncelliği bilinmiyor), `lowmonitor_full.txt`.

## Açık sorun
- Servis belleği hedefin sınırında (<3 MB): önceki soak 3,6 / 5,0 MB, v1.8.0 ara sonuç 2,9 / 3,0 MB
- Tray yükü ve belleği spek §1 değerlerinin üstünde (~3 ms/s, ~13,4 MB); nedeni aranmadı, soak bitince bakılır
- Ayrık GPU: tray uyandırıyordu (kapalı %0, açık %38). Düzeltildi (ADR-0091): %0,7. GPU yük altında gösterilen değer elle denenmedi.
- ADR-0068 Faz 3 (dönen nokta) yok; "Alt ajan ayrıntısı" ayarı gizli (`[ai] bubble_agents` korunur, panel de ona uyar)
- PawnIO aygıt iznini kurucu vermiyor (ADR-0061 madde 3); son hâli kurulu serviste denenmedi
- CLI açıkken süresi dolan Claude girişi yenilenmiyor (`token expired`). Masaüstünün kendi `claude.exe`'si artık CLI sayılmıyor (2026-12-30, sürüme girmedi, kurulu sürümde denenmedi)

## Açık sorular
- "Seçili süreç için EcoQoS" düğmesi (başka sürecin ayarını değiştirir): istenir mi?
- `lowmon-ui` Canlı, Geçmiş ve Olaylar'ı doğrudan servisten mi alsın (250–500 satır; ADR-0103 ayrı karara bıraktı, öneri: sonra)?
- Home Assistant olay bildirimi; MQTT, `wss://`, 64'ten çok çekirdek, kod imzalama (spek §15)

## Yapılacaklar
- [ ] Oturum paneli, kalan denemeler: satırdan gerçek Claude oturumunu açma, açık tema, %125 / %150 ölçek, AI bloğu ikinci monitördeyken
- [ ] Eski "LowMonitor soak" görevi kalmış mı, yönetici PowerShell ile bak; ADR-0103 kalanlar: Wi-Fi değiştir (grafik silinmemeli), yönetici servis penceresi açıkken normal pencere
- [ ] Tray kapanırken bitmemiş dakikanın sıcaklığı yazılmıyor: grafikte 1 dakikalık boşluk kalıyor
- [ ] ADR-0101 kalanlar: gerçek tam ekran video / F11 / oyun; gizli balonken AI bloğuna tık; `↻`, araç süresi, alt ajan satırı, izin bekleyen araç
- [ ] Tam ekran pencerede göstergeye tıkla (#183: küçülmemeli); boşta tray CPU'sunu ölç
- [ ] Elle dene: Süreçler ▸ "Ağ 24 sa" sütunu ve ayrıntıdaki ↓ / ↑ (Ayarlar ▸ Ağ ▸ Veri kullanımı ile karşılaştır)
- [ ] Elle dene: Geçmiş'te başlıktan sürükle; Ayarlar ▸ Taskbar göstergeleri ızgarasında tıkla aç / sürükle; büyük monitörden dönünce pencere boyutu
- [ ] Elle dene: tepsi sağ tık menüsü, sol tık ayarı, "Dosya konumunu aç"
- [ ] ADR-0077, 0079, 0080, 0081, 0085'in kalan yerlerini dene; `lowmon-net` `one_sample` boru okumasında zaman aşımı yok (`docs/referans/2026-12-22-kod-incelemesi.md` madde C; B, D, E kodda çözülmüş)
- [ ] Servis: gece 03:00 bakımının sonucu, dakikalık özet boyutu, `run` modunda Ctrl+C, EcoQoS ve `opt-level` karşılaştırması
- [ ] Süreçler: UAC ile sonlandırmayı SYSTEM sürecinde dene
- [ ] Sıcaklık alarmları servis geçmişine yazılmıyor (yeni ADR gerekir)
- [ ] `lowmon-net` otomatik başlatma; LowDeck Claude etkinlik listesi (rafta)
- [ ] `TaskCreate` / `TaskUpdate` plan araçlarını oku
- [ ] Elle dene: gerçek Wi-Fi kesintisi, ses tekerleği, port değiştirme, kurulumu iptal, USB "Güvenle kaldır", açık tema; `.claude` junction iken sonraki kurulumda tray Gezgin'den yeniden açılıyor mu (`deck.log`, 448), kaldırmada `--hooks off` aynı engele takılıyor mu

## Sıradaki 3 adım
1. 24 saatlik soak sürüyor (`v1.8.0`, 11:45'te başladı): bitince `docs/olcumler/soak/v1.8.0/report.md` commit edilir
2. Soak raporundan bellek ve CPU'yu spek §1 tablosuna işle: genel değer kullanımdaki yükü, "Boşta" sütunu bilgisayara dokunulmayan aralıkları gösterir
3. Kalan elle denemeler (Yapılacaklar)

## Dokunma
- `docs/spesifikasyon.md` tek doğruluk kaynağı: sapma önce ADR. Kabul edilmiş ADR'nin karar metni değişmez
- `target/`, `graphify-out/`, `lowmonitor_full.txt` okunmaz; takip edilmeyen yerel dosyalar commit'e girmez (`git add -A` yok)
- Kurulu `Program Files` exe'leri elle değiştirilmez; `test/soak-24h` ve `claude/inspiring-galileo-8b6d07` dalları silinmez
- UAC / güvenlik duvarı açabilecek adımdan önce haber ver, o pencerelere tıklama (deck testleri LAN'a bağlanır)

## Doğrulama
`cargo fmt --check` · `cargo clippy --workspace --all-targets -- -D warnings` · `cargo test --workspace`; sürüm `CHANGELOG.md` + main'den elle release (ADR-0062).

> Geri dönüş: HANDOFF.md'yi oku; başka ajandan gelen çıktıyı önce kodla karşılaştır, sonra uygula, devlog'a ekle, bu dosyayı güncelle.
