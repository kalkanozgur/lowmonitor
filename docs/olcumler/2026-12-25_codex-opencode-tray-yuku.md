# 2026-12-25 — Codex / OpenCode eklemeleri sonrası yük (PR #153 sonrası)

## Düzenek
- 16 mantıksal çekirdek. `lowmon-tray` dev build (main ile aynı kod), `lowmon-svc` kurulu 1.7.0 (bugünkü değişikliklerden etkilenmedi). `lowmon-ui` kapalı.
- Araç: `Win32_Process` çekirdek + kullanıcı süresi farkı, `PrivatePageCount`.
- Koşullar: bilgisayar kullanımda; Claude Code oturumu ölçümün ilk bölümünde de çalışıyordu (simge animasyonu açık olabilir), yani "olağan" değer boşta değeri değildir.

## Sonuç
| Süreç | Durum | CPU (ms/s) | Toplam CPU payı | Private | Handle / thread |
|---|---|---|---|---|---|
| `lowmon-tray` | olağan, 300 s | 2,81 | %0,018 | 14,5 MB | 676 / 24 |
| `lowmon-tray` | Codex "çalışıyor" (deneme olayı), 120 s | 6,24 | %0,039 | 14,7 MB | 683 / 25 |
| `lowmon-svc` | olağan, 300 s | 1,98 | %0,012 | 3,1 MB | 96 / 6 |

Exe boyutu (dev / kurulu 1.7.0): tray 2020 / 1974 KB, hook 252 / 248 KB.

## Yorum
- Tray CPU'su spek dökümündeki ~3 ms/s değerinin altında. Yanıp sönerken 6,2 ms/s (spek: kayan adımda ~7,5 ms/s).
- Tray private bellek spekteki ~13,4 MB'tan (v1.4.5) 1,1 MB yüksek; hangi sürümde arttığı ölçülmedi.
- Servis CPU'su bütçede (< %0,05). Private 3,1 MB, < 3 MB hedefinin az üstünde (v1.4.5: 2,6–2,7 MB).

## Eksik
- Boşta (hiç ajan çalışmazken) ölçüm, `lowmon-ui` açıkken ölçüm, 24 saatlik soak.
