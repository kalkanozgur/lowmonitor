# Soak: dev-2026-12-25-sayac

Ölçülen süre: 24.07 / 24 sa · aralık 5 dk · 16 mantıksal çekirdek

| Süreç | Yol | Örnek | Yeniden açılış | CPU ms/s | Toplam CPU % | Private MB ort / en çok | Private WS KB (son) | Handle ilk → son |
|---|---|---|---|---|---|---|---|---|
| lowmon-svc.exe |  | 294 | 9 | 1.91 | 0.0119 | 3.6 / 5 | 1804 | 96 → 100 |
| lowmon-tray.exe | target\release\lowmon-tray.exe | 85 | 1 | 3.77 | 0.0236 | 15.5 / 17 | 5800 | 558 → 694 |
| lowmon-ui.exe | target\release\lowmon-ui.exe | 86 | 5 | 3.56 | 0.0222 | 20.3 / 34.4 | 18484 | 239 → 271 |
| lowmon-tray.exe | target\clean-tray-1226b\lowmon-tray.exe | 62 | 0 | 2.31 | 0.0144 | 13.4 / 14.2 | 6208 | 566 → 553 |
| lowmon-ui.exe | target\measure-new\release\lowmon-ui.exe | 3 | 2 |  |  | 12.6 / 20.7 | 7852 | 423 → 392 |
| lowmon-ui.exe | target\measure-old\release\lowmon-ui.exe | 2 | 1 |  |  | 7.8 / 7.9 | 7164 | 219 → 222 |
| lowmon_ai-78a4639905f228ab.exe | target\verify\debug\build\lowmon-ai\78a4639905f228ab\out\lowmon_ai-78a4639905f228ab.exe | 1 | 0 |  |  | 2.8 / 2.8 | 2068 | 182 → 182 |
| lowmon_ui-59b83ab57d68c52c.exe | target\debug\build\lowmon-ui\59b83ab57d68c52c\out\lowmon_ui-59b83ab57d68c52c.exe | 1 | 0 |  |  | 17.3 / 17.3 | 20096 | 557 → 557 |
| lowmon-endtest.exe | %TEMP%\lowmon-endtest-27788\lowmon-endtest.exe | 3 | 2 |  |  | 1 / 1 | 752 | 95 → 95 |
| lowmon_ai-5cdc1843b67c1235.exe | target\verify\debug\build\lowmon-ai\5cdc1843b67c1235\out\lowmon_ai-5cdc1843b67c1235.exe | 1 | 0 |  |  | 1.3 / 1.3 | 924 | 123 → 123 |
| lowmon_ai-434fad86fc80c7ce.exe | target\debug\build\lowmon-ai\434fad86fc80c7ce\out\lowmon_ai-434fad86fc80c7ce.exe | 1 | 0 |  |  | 2.8 / 2.8 | 2152 | 174 → 174 |
| lowmon-tray.exe | target\ready-1226\release\lowmon-tray.exe | 16 | 2 | 4.22 | 0.0264 | 14.4 / 16.6 | 7820 | 602 → 802 |
| lowmon-ui.exe | target\ready-1226\release\lowmon-ui.exe | 17 | 0 | 6.37 | 0.0398 | 16.1 / 29.7 | 16764 | 232 → 242 |
| lowmon-tray.exe | target\ready-gpu\release\lowmon-tray.exe | 35 | 0 | 5.48 | 0.0342 | 16.9 / 17.9 | 6460 | 734 → 808 |
| lowmon-ui.exe | target\ready-gpu\release\lowmon-ui.exe | 25 | 3 | 7.32 | 0.0458 | 15.4 / 23.4 | 13436 | 233 → 530 |
| lowmon-tray.exe | C:\Program Files\LowMonitor\lowmon-tray.exe | 94 | 7 | 5.83 | 0.0364 | 13.7 / 16.2 | 4980 | 653 → 640 |
| lowmon-ui.exe | C:\Program Files\LowMonitor\lowmon-ui.exe | 53 | 6 | 10.03 | 0.0627 | 28.3 / 34.2 | 14012 | 593 → 320 |
| lowmon_ai-ba0f32949cf4d0a6.exe | target\verify\debug\build\lowmon-ai\ba0f32949cf4d0a6\out\lowmon_ai-ba0f32949cf4d0a6.exe | 1 | 0 |  |  | 3 / 3 | 2304 | 177 → 177 |

## Değerlendirme (2026-12-28)

- Bitiş: 2026-12-27 00:56. Geçerli bir sürüm soak'ı **değil**: 24 saat iki güne yayıldı (PC kapalıyken örnek yok), o sırada bu PC'de derleme ve test yapıldı, tray ve arayüz yedi ayrı klasörden çalıştı, servis 9 kez yeniden açıldı.
- Servis belleği ort. 3,6 / en çok 5 MB (özel); hedef < 3 MB tutmadı. İşlemci 1,9 ms/s.
- Sızıntı hakkında sonuç çıkmaz: serviste handle 96 → 100, ama servis arada yeniden açıldı; tray ve arayüz satırları da derlemelere bölündü.
- Karar: v1.8.0 kurulunca soak tek derlemeyle, araya derleme girmeden yinelenir.
