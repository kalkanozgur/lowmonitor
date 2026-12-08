# 2026-12-08 — Claude durum renkleri: tray CPU (ADR-0051)

## Düzenek
- Makine: geliştirme PC'si (Windows 11 Pro 10.0.26300), kurulu `lowmon-tray.exe` (dal `feat/claude-states`).
- Araç: PowerShell `Get-Process lowmon-tray` → `TotalProcessorTime` farkı ÷ süre (ms/s, tek çekirdek ms'si).
- Koşul: Claude masaüstü açık; ölçen komut Claude Code oturumunun içinden (ölçüm sırasında durum "işlemde").

## Sonuç
| Build | Durum | Süre | ms/s | Not |
|---|---|---|---|---|
| Kademesiz (15 kare/s, 1 s tur) | İşlemde (yanıp sönme) | 20 s | 11,7 | |
| Kademesiz | Bitti (yanıp sönme yok) | 30 s | 7,8 | Kullanıcı aynı anda başka iş yapıyordu |
| 5 kademe, 2 s tur (≈ 4 çizim/s) | İşlemde (yanıp sönme) | 30 s | 9,9 | |
| 5 kademe, 2 s tur | Bitti | 60 s | 13,5 | Kullanıcı ölçüm sırasında oturum değiştirip balona tıkladı (derin bağlantı); boşta sayılmaz |

## Kontrollü A/B (16:19–16:28)
- Kullanıcı PC'ye dokunmadı, Claude etkinliği yok; 120 s bekleme, sonra her build 180 s. Aynı kullanıcı ayarları; A `explorer.exe` ile build klasöründen başlatıldı (MSIX sanallaştırması dışı), ölçüm sonunda kurulu tray geri başlatıldı.

| Build | Durum | ms/s |
|---|---|---|
| B: `feat/claude-states` (kurulu) | Bitti balonu açık (kalıcı, yeşil kenar), yanıp sönme yok | 2,60 |
| A: main (v1.4.3 + simge) | Etkinlik yok | 2,52 |

## Yorum
- Fark +0,08 ms/s (%3): ölçüm gürültüsü düzeyinde, boşta regresyon yok. Önceki 7,8 / 13,5 kullanıcı etkinliğinden (taskbar / pencere olayları, balon tıklaması).
- İkisi de spek §1 kaydının (~1,7 ms/s, `2026-11-17_tray-sys-taskbar`) üstünde; bu dalla ilgisiz (main de 2,5). Ayrı inceleme konusu.
- Yanıp sönme payı yalnız "işlemde" sürerken; kademeli sürümde ölçülen 9,9 ms/s ölçen komutun kendi etkinliğini de içerir (kontrollü değil).
