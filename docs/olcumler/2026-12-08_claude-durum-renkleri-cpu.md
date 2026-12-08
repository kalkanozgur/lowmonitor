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

## Yorum
- Spek §1 kaydı ~1,7 ms/s (`2026-11-17_tray-sys-taskbar`). Bugünkü "bitti" ölçümleri kontrollü değil (kullanıcı etkinliği); fark bu değişiklikten mi, ortamdan mı (sistem ızgarası, sensörler, taskbar olayları) ayrılamadı.
- **Karar:** ayrı kontrollü ölçüm — PC 5 dk dokunulmadan, 3 dk pencere; aynı koşulda main (v1.4.3) build'iyle A/B. Fark bu dalda ise yeniden açılır.
