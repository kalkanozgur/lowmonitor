# Gereksinimler — LowMonitor
Kaynak: [spesifikasyon.md](spesifikasyon.md). Çelişkide spek geçerlidir.

## Amaç
Windows'ta sürekli çalışan, ölçülebilir derecede düşük tüketimli kaynak izleme, şifreli loglama, alarm ve süreç müdahalesi.

## Fonksiyonel gereksinimler
- CPU (toplam + çekirdek), RAM/commit/cache, disk r/w, ağ rx/tx 1 s; Top-N süreç 5 s (§4)
- Şifreli + hash zincirli günlük log, 7 gün ham / 30 gün 1 dk downsample (§5)
- Named pipe IPC, abone yoksa sıfır akış (§6)
- Histerezisli alarmlar, tray bildirimi (§7–8)
- Tray: taskbar göstergeleri (sistem ızgarası, AI kullanımı), AI etkinlik balonu, telefon sunucusu, ses tekerleği (§8)
- Slint arayüz: canlı, olaylar, geçmiş, süreçler, AI, ayarlar (§9)
- Müdahale: sonlandırma, PID reuse koruması, UAC ile yükseltilmiş kopya; priority / affinity / EcoQoS sonra (§10)
- Setup exe, profiller, GitHub'dan güncelleme (§11); LAN WebSocket yayını (§16)

## Performans bütçesi (lowmon-svc)
| Metrik | Hedef |
|---|---|
| CPU (24 saat ort.) | < %0.05 toplam CPU (ADR-0026) |
| Private WS + Private Bytes | < 3 MB (ADR-0015) |
| Disk yazma | Dakikada 1 (~1.5 KB) |
| Wake-up | 1/s (coalescing) |
| Exe boyutu | < 500 KB |

## Çevre
- Windows 10/11 x64, MSVC target, statik CRT
- Servis: LocalService + servis SID; UI/tray kullanıcı oturumu

## Kabul kriterleri
Kilometre taşı bazında spek §13 "Tamam kriteri" sütunu.

## TBD
- Desteklenen en düşük Windows sürümü (EcoQoS: Win11 / Win10 21H2+?)
- Spek §15 açık konuları
