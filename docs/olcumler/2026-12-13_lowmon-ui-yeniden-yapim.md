# 2026-12-13 — Yeni PC arayüzü ile v1.4.4 (ADR-0054, ADR-0055)

## Düzenek
- PC: XAN-LAPTOP, Windows 11 Pro 26300, 16 mantıksal çekirdek. Kurulu `lowmon-svc` 1.4.4 + dal `feat/ui-redesign` tray'i (release), canlı deck verisi.
- Eski: kurulu `C:\Program Files\LowMonitor\lowmon-ui.exe` (v1.4.4). Yeni: `cargo build --profile release-ui -p lowmon-ui`.
- Araç: `Start-Process` → 18 s ısınma → 40 s `TotalProcessorTime` farkı, `Get-Process` private / WS. Pencere 1000 × 640, açık. Bilgisayar ölçüm sırasında kullanımdaydı.

## Sonuç
| | exe | private | WS | CPU (40 s koşular) |
|---|---|---|---|---|
| v1.4.4, Canlı (5 koşu) | 9 860 608 B | 5,4–5,5 MiB | 21–28 MiB | 1,56 · 3,91 · 1,56 · 4,30 · 2,34 ms/s |
| Yeni, Canlı (5 koşu) | 11 128 320 B | 6,9–7,3 MiB | 23–25 MiB | 2,34 · 1,17 · 2,34 · 3,51 · 12,50 ms/s |
| Yeni, Ayarlar (2 koşu) | | 6,5–6,6 MiB | 23 MiB | 0,39 · 0,39 ms/s |

## Notlar
- CPU medyanı iki sürümde aynı (2,34 ms/s). 12,50'lik koşunun nedeni belirlenmedi (pencere üzerinde fare hareketi olabilir).
- Private bellek +~1,7 MiB, exe +1,27 MB. Spek §1'deki ~5 MB yön hedefi aşılıyor.
