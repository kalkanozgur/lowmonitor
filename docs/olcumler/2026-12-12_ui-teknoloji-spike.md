# 2026-12-12 — PC arayüzü teknoloji spike'ı (ADR-0054)

## Düzenek
- PC: XAN-LAPTOP, Windows 11 Pro 26300, 16 mantıksal çekirdek. Kurulu `lowmon-svc` + `lowmon-tray` (deck 127.0.0.1:47810).
- Araç: `Start-Process` → 10 s ısınma → 45–120 s `TotalProcessorTime` farkı, `Get-Process` private / WS / thread. Pencere açık, fare dışarıda.
- Baseline: `main` aeaa55f, `cargo build --profile release-ui -p lowmon-ui`, canlı deck verisi (Canlı sekmesi).
- Spike S: Slint 1.19 + tiny-skia 0.12, `opt-level = "s"`, LTO fat, sahte 1 Hz veri (5 kart × 300 nokta, 16 çekirdek, Top-5). Spike I: iced 0.14 tiny-skia, aynı senaryo (pencere 1100 × 600; ayrıntı spike notunda). Spike kodları repoya girmedi.

## Sonuç
| | exe | private | CPU | thread |
|---|---|---|---|---|
| Baseline (5 koşu) | 9 865 728 B | 5,3–5,5 MiB (ilk koşu 7,0) | 1,0–2,4 ms/s (ilk koşu 7,55) | 8 |
| S tam (6 koşu) | 7 469 056 B | 6,6–8,5 MiB | 6,6–13,5 ms/s | 4 |
| S, Top listesi güncellenmiyor | | 7,0 MiB | 3,8 ms/s | |
| S, hiçbir şey güncellenmiyor | | 6,3 MiB | 0,0 ms/s | |
| I (4 koşu) | 2 756 096 B | 7,5–8,5 MiB | 33–37 ms/s | 5–20 |

## Notlar
- Ölçümler gürültülü (aynı varyant ±%40); yön tutarlı: iced tick başına ~33 ms (tüm pencere rasterleniyor), Slint'te maliyet satır modellerini `set_vec` ile yeniden kurmaktan.
- Yazı tipi (Segoe UI Variable Text) ve kart kenarlığı / köşe yarıçapı ölçülebilir fark yaratmadı.
- Karar: Slint kalır, grafik tiny-skia ile (ADR-0054).
