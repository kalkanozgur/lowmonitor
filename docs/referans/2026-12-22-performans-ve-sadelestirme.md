# Performans, tekrar ve şişkinlik analizi — 2026-12-22

Kapsam: tüm workspace (`f55aa9e`), 27.450 satır üretim + 8.191 satır test kodu (Rust).
Yöntem: çalışan süreçlerin salt okunur ölçümü, mikro-ölçüm (`cargo test --release -p lowmon-taskbar cost -- --ignored --nocapture`), kopya blok taraması (≥ 7 aynı satır), elle okuma.

## 1. Taban ölçüm (canlı, Claude "çalışıyor", arayüz açık)
| Süreç | CPU | Private | Spek kaydı |
|---|---|---|---|
| `lowmon-tray` (geliştirme derlemesi, 23 thread) | **8,33 ms/s** (60 s) | **14,4 MB** | ~1,7 ms/s, ~9,3 MB |
| `lowmon-ui` | 2,34 ms/s | 9,1 MB | ~2,3 ms/s, ~7 MB |
| `lowmon-svc` | okunamadı (yetki) | 3,1 MB | < %0,05, < 3 MB |

Tray'in toplam CPU'sunun ~%66'sı tek thread'de (20,05 / 30,2 s); UI thread'i olduğu koddan çıkarıldı. Rakam süreç ömrünün toplamıdır, 60 s'lik ölçümün değil.

## 2. Darboğaz adayları
Mikro-ölçüm (96 dpi, µs/çağrı): `draw` (AI bloğu) 295 · `draw_bubble` 654 · `fullscreen()` 107 · `widget_possible()` 31 · `light_theme()` 19 · font ailesi + font 11.

| # | Yer | Bulgu |
|---|---|---|
| D1 | `lowmon-taskbar/bar.rs` `place` / `draw` | Yanıp sönmede yalnız simge rengi değişir, ama metin ölçümü ve bütün blok yeniden çizilir (≈ 4 / s × blok) |
| D2 | `bar.rs` `place` | Tek blok değişince **bütün** bloklara `SetWindowPos` + `ShowWindow` (explorer'ın alt pencereleri: süreçler arası), genişlik aynı kalsa da |
| D3 | `bar.rs` `place_bubble` | Her `place` sonunda görünen balon başına bir `fullscreen()` (≤ 2 × 107 µs), konum değişmese de |
| D4 | `tray/ai.rs` `blink_tick` | 66 ms'de bir uyanma (15 / s); her birinde tema kayıt defterinden okunur (19 µs) |
| D5 | `tray/ai.rs` `render` | Her karede `State` ve Gemini grupları kopyalanır, `slots_of` birkaç kez hesaplanır |
| D6 | `tray/main.rs` `notify` | 2 s'de bir simge yeniden üretilir ve `Shell_NotifyIconW` çağrılır, simge ve ipucu aynı kalsa da |

## 3. Tekrar eden kod
| # | Yer | Not |
|---|---|---|
| T1 | `bar.rs` 343 ↔ 577, 279 ↔ 542, 367 ↔ 473, 495 ↔ 686 | `draw` ile `draw_bubble` arasında DIB / GDI+ kurulumu (~50 satır) |
| T2 | `wide()` 6 kopya | `lowmon-ai`, `-core`, `-sensors`, `-svc`, `-taskbar`, `lowmon-launch` |
| T3 | `deck/lowmon.rs` `session` / `query_events` / `query_history` | Hello + sorgu + Ack döngüsü |
| T4 | `svc/main.rs` 275 ↔ 335 | `collect_loop` çağrısı |
| T5 | `reg_dword` 2 kopya | `taskbar` / `tray/diag.rs` (`now_ms` tekrar değil, konsey düzeltti) |

Kopya oranı düşük (> 10 satırlık yalnız 2 üretim çifti).

## 4. Şişkinlik
Büyük dosyalar: `ui/main.rs` 2541, `tray/ai.rs` 2136, `deck/lib.rs` 2058, `tray/main.rs` 1676, `taskbar/bar.rs` 1337 satır. Boyut tek başına bölme gerekçesi değildir.
Exe (kurulu v1.6.1): `lowmon-ui` 11,68 MB, `lowmon-tray` 1,81 MB, `lowmon-svc` 851 KB (hedef < 500 KB), `lowmon-net` 583 KB.

## 5. Konsey (Opus 5.6 × 2, Sonnet 5.6, Gemini Helium)
25 madde oylandı; yalnız 4/4 evet alan 17'si uygulandı.

**Asıl darboğaz:** çizim değil, D2. Yanıp sönme karesinde 8 `SetWindowPos` ≈ 2,6 ms (karenin ~%65'i).

| Alan | Uygulanan |
|---|---|
| Taskbar | M3 blok resmi önbelleği (≤ 8) · M4 yeri değişmeyen bloğa `SetWindowPos` yok · M5 `fullscreen()` yerleşim başına ≤ 1 · M9 solma / üzerine gelmede yalnız saydamlık |
| Tray | M1 zamanlayıcı kimliği çakışması · M7 yanıp sönmede tema okunmaz · M8 gereksiz ayıklama yok · M10 aynı simge yeniden üretilmez · M14 pipe açma `OpenOptions` |
| AI / deck / net | M20 toplama yerinde · M16 ölü `chart_path` silindi · M11 telefon adı kopyası · M24 süreç satırı kopyası yok · M14 |
| Arayüz | M2 servis yanıtı sırası · M17 Canlı grafikleri yalnız sekme açıkken · M18 Canlı turu kotaları yeniden kurmaz · M21 `ai.toml` bir kez okunur |

**Bulunan gerçek hatalar**
- H1: `TIMER_UPDATE` ile `TIMER_FADE` aynı kimlikteydi (0xA4): balon solmuyor, onun yerine güncelleme denetimi tetikleniyor ya da iptal oluyordu.
- H2: `reload_service` selamlaşma yanıtını (Hello Ack) komut sonucu sanıyordu; reddedilen yeniden yükleme başarılı görünüyordu.

Reddedilen: M6 tam ekran sonucunu 250 ms saklama, M12 DIB yardımcısı, M13 sorgu birleştirme, M15 kota tablosu, M19 Codex önbelleği, M22, M23, M25.

## 6. Öncesi / sonrası
Mikro-ölçüm, release, 2 koşu, ekran dışı sahte taskbar:

| Kare | Önce duvar / CPU (µs) | Sonra duvar / CPU (µs) | Duvar |
|---|---|---|---|
| Yanıp sönme (2 blok) | 4450–4619 / 3906–3984 | 757 / 273–352 | ~6× hızlı |
| Üzerine gelme | 1113–1136 / 898–977 | 278–305 / 0–78 | ~3,9× hızlı |
| Kayan yazı | 1010–1043 / 859–938 | 1119–1204 / 938–1055 | kazanç yok (~%13 yavaş; gürültü mü, bilinmiyor) |

CPU sayacı 15,6 ms adımlıdır, küçük değerler kabadır.

**Canlı tray** (aynı makine ve ayarlar, Claude çalışıyor, tek blok yanıp sönüyor, arayüz kapalı, koşu başına 30 s; sıra yeni → eski → yeni):

| Derleme | CPU | Private | Ekrandaki değişim |
|---|---|---|---|
| Yeni | 3,09 ms/s | 11,1 MB | 4,0 / s |
| Eski (`f55aa9e`) | **12,94 ms/s** | 11,1 MB | 4,0 / s |
| Yeni (tekrar) | 2,98 ms/s | 11,2 MB | 4,0 / s |

CPU ~%77 az (~4,3×), görünen animasyon aynı, bellek aynı. Eski derleme tek koşuyla ölçüldü. explorer farkı gürültü içinde (1,20–1,30 ms/s).
Ölçü: `QueryProcessCycleTime` / 3194 MHz (nominal frekans varsayımı; oranı etkilemez). Süreç süresi sayacı (`TotalProcessorTime`) kısa zamanlayıcı işlerini kaçırıyor: aynı koşularda 0,52 / 1,56 ms/s gösterdi. §1'deki 8,33 ms/s bu sayaçla ve arayüz açıkken alındı, bu tabloyla karşılaştırılmaz.

Yineleme: test exe'sine `crates/lowmon-taskbar/app.manifest` `mt.exe -outputresource:<exe>;1` ile gömülür (yoksa katmanlı alt pencere açılmaz), sonra `<exe> cost --ignored --nocapture`.

Taban release boyutları (bayt): LowMonitor 228.352 · hook 237.056 · net 678.912 · svc 947.712 · tray 1.934.848 · ui 11.886.080 · lwm-dump 347.648.
Sonrası: tray 1.946.112 (+11.264) · net 677.888 (−1.024) · ui 11.881.984 (−4.096); diğerleri aynı. Boyutta kazanç yok.
(`cargo build --release --locked --workspace --exclude lowmon-ui`; `cargo build --profile release-ui --locked -p lowmon-ui`)

## 7. İkinci ve üçüncü seri (ADR-0072)
Uygulanan: içeriksiz bloğun `keep` denetimini bozması düzeltildi (üç üye ve Helium ayrı ayrı buldu) · N1 hızlı simge yolu · N2 tam ekran yoklaması ~1 s · N3 kare için `recolor` · N4 zamanlayıcı 125 ms.
Reddedilen: N5 kirli dikdörtgen (ölçüldü, kazanç yok) · N6 ipucu karşılaştırması · N7 widget önbelleği.

Ana thread, canlı, 25 s'lik dönüşümlü koşular (bilgisayar kullanımdayken):

| Derleme | Koşu 1 | Koşu 2 |
|---|---|---|
| Tur 1 | 3,06 ms/s | 3,38 ms/s |
| Tur 2 | 2,28 ms/s | 2,13 ms/s |

Yanıp sönme işi (`TIMER_BLINK`) 1,91 → 1,00 ms/s. Mikro-ölçüm, yanıp sönme karesi (2 blok): 4,5 ms → 0,76 → 0,18 ms.
Baştan sona %80 tahmindir: ilk tur 12,94 → ~3,0 (%77, tüm süreç), ikinci tur ana thread'de ~%32 daha; üç derleme tek seride ölçülmedi.

Kalan: simgeyi basma (`UpdateLayeredWindow`, ~145 µs × 4/s; sabit sistem çağrısı), 2 s'de bir sistem ızgarası çizimi (~0,6 ms/s).
- `lowvolume-hook` (ayrı depo): 0,05–2,77 ms/s, kullanım sırasında yükseliyor. `WH_MOUSE_LL` her fare olayında uyanır; neden koddan çıkarıldı, fare hareketiyle ayrıca denenmedi.
- `lowmon-ui` ~0,3 ms/s, eski / yeni farkı küçük (0,31–0,33 → 0,26–0,30).
- Tray exe 1.949.696 bayt (tabana göre +14.848).

## 8. Dördüncü seri: ölçülmemiş yollar ve hata avı (ADR-0073)
| Yol | Ölçüm | Sonuç |
|---|---|---|
| `lowmon-hook` | 13,7 ms (boş exe 10,4; 5 MB girdide 14,8) | Süreç açılışı baskın, pay yok |
| AI raporu, soğuk / önbellekten | 701–854 ms / 24–32 ms (30 döküm) | — |
| AI raporu, etkin oturum büyürken (42 MB) | 129 → 7–10 ms | Uygulandı: kaldığı yerden okuma |
| Servis | 1,2–1,3 ms/s | Pay yok |
| Arayüz açılışı | pencere ~110–125 ms, dolu kare ~190 ms; bizim kod ~20 ms | Pay yok |
| dwm, tray açık / kapalı | 9,18 / 9,13 ms/s | Ek yük yok |
| Blok başına `sync_data` | ortanca 1,2 ms, en çok 8,5 ms; dakikada bir | Kabul |

Oylama (Opus 5.6 × 2, Sonnet 5.6, Gemini Helium; ŞART = şartla evet):

| Bölge | Kabul | Ret |
|---|---|---|
| Servis | bozuk ayar, ileri / geri saat, diske zorlama, komut bekleme, `Boot` nedeni | — |
| Ağ, telefon, arayüz | `/v1/info` kilidi, Hello öncesi sınır, atomik `deck.toml`, port değişimi | eşleştirme kodunu 5 yanlışta silmek (2–2: LAN'daki herkes eşleştirmeyi iptal ettirebilirdi) |
| Tray | `taskbar.toml` koruması, `NIM_ADD` yeniden deneme, balon, sihirbaz iptali, sıcaklık alarmı, menü kuyruktan | — |
| AI | kaybolan token + tek kilit, saat farkı, alt ajan anahtarı, `agy` hatası, kaldığı yerden okuma (3–1) | önbelleği atomik yazmak (1–3: bozuk satır zaten atlanıyor) |

Tray exe 1.949.696 → 1.991.680 bayt (+41.984). Canlı tray 2,58 → 1,60 ms/s, bellek 13,0 → 11,2 MB; tek koşu, etkinlik eşit değildi, kazanç sayılmaz.
Doğrulanmadı: menünün `BAR` ödünçteyken açılıp tray'i düşürdüğü (ucuz önlem olarak uygulandı).

## 9. Beşinci seri: 4. serinin denetimi ve hook yükü (ADR-0074)
| Yol | Önce | Sonra | Yöntem |
|---|---|---|---|
| Hook olayı, CPU (alt süreçler dahil) | 52–53 ms | 17–18 ms | iş nesnesi, boş exe, 2 × 40 |
| Hook olayı, süre | 66 ms | 24 ms | aynı koşu |
| Disk okuması | 1,3 µs (açık tutamaç) | 6,9 µs (aç-oku-kapat) | 500 deneme; saniyede bir, önemsiz |

Oylama (20 madde): 19 kabul. Ret: `uac` alarmının PID yeniden kullanımıyla takılması (3–1; aynı saniyede iki olay gerekir, sonraki istemde temizlenir).
Kabul edilenler: gece bakımı hatada sürer, sorgu silinen günü atlar, token okuma hatası kimseyi düşürmez, `write_atomic` ve `key.bin` diske iner, disk tutamacı saklanmaz, boş `config.toml` hatalı, saat koruması ≥ 30 gün, `/v1/info` bayat hatası, tray alarmları servis listesinden korunur, meşgul port reddi, değişmemiş port doğrulanmaz, `taskbar.toml` yazmadan ayrıştırılır, `Interrupt`, soru korunur, `args`, ek girişler, `--hooks off`, `install.ps1` `Lan`, `widget_sync.py` kök denetimi.
HTTP 400 (OAuth yenileme) incelemesi: nedeni bilinmiyor. Buradaki ilk sonuç ("token'lar tray dışında geçersizleşmiş") yanlıştı: günlükte tray üç girişi de 2026-12-21'de başarıyla yenilemiş (düzeltme, 2026-12-23).

## 10. Altıncı seri: tray donması ve boşta yük (ADR-0075)
| Yol | Önce | Sonra | Yöntem |
|---|---|---|---|
| Dinleyiciyi durdurma (adrese ulaşılamıyorken) | sonsuz (tray donuyor) | 2,7–4,2 ms | bloklu `accept` / `recv_from` + `CancelIoEx`, 3 tur |
| Balon karesi (canlı hızda, 125 ms arayla) | 1548 µs | 1140 µs | ortanca; yazı tipi ailesi bellekte |
| Uzun adımda kayan yazı | adım boyunca 4 kare/s | iki tur, sonra 0 | kod + test |
| PC başında kimse yokken yanıp sönme | 4 çizim/s, 8 tik/s | 0 çizim, 1 tik/s | kod + test; canlı ölçülmedi |

Canlı tray (4. seri kodu, Claude çalışırken): 10,5–12,3 ms/s; ~10'u ana thread. Yeni kodun canlı yükü ölçülmedi.

Oylama (20 madde): 19 kabul. Ret: Claude Code'un yenileme kilidine bakmak (2–2, belgesiz).
Kabul edilenler: kayan yazı iki tur, yazı tipi ailesi bellekte, boşta animasyon yok, izin / soru yalnız isteyenle kapanır, `invalid_grant` yinelenmez, yenileme 60 s ve tek sunucu, terminal oturumunun hesabı, hook durumu ek girişlerde de bakılır, sembolik bağlı ayar dosyası, `CancelIoEx`, ses aygıtı yokken telefonda eski aygıt kalmaz, arayüz tray'in portunu tray'den sorar, boş `config.toml`, `install.ps1` `Lan` kapalıyken kurala dokunmaz, güvenlik duvarı açtıran test, büyük blok, saat geri alma, bakım zamanlaması, `key.bin` izni.
