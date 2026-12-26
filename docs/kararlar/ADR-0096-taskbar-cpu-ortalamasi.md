# ADR-0096 — Taskbar CPU'su son 3 örneğin ortalaması

- **Durum:** Kabul (kullanıcı, 2026-12-26: "cpu verilerini belli bi mantıkla yansıtalım").
- **İlgili:** ADR-0033 (sistem ızgarası)
- **Sorun:** tray 2 sn'de bir son 1 sn'lik ölçümü gösteriyor; "%100" sık sık beliriyor, değer zıplıyor.
- **Ölçüm (iki gün, 95 836 örnek, servis kaydı):** %100 anlarında 16 çekirdeğin hepsi dolu (ölçüm hatası değil).

| Gösterim | "%100" belirme | "%100" süresi | kırmızı (≥ 90) | ≥ 30 puan sıçrama |
|---|---|---|---|---|
| son 1 sn (eski) | 72 | 19,4 dk | 143 | 1137 |
| **gelen son 3 örneğin ortalaması** | 22 | 17,1 dk | 56 | 5 |
| gelen son 5 örneğin ortalaması | 18 | 16,4 dk | 30 | 0 |

- **Karar:** tray, taskbar / simge / ipucu CPU'sunu gelen son 3 örneğin ortalaması olarak gösterir. Ek uyanma ve protokol değişikliği yok. Arayüz (Canlı, Geçmiş), kayıt ve alarmlar ham 1 sn ile kalır.
- **Sınır:** süren yük ~5 sn gecikmeyle %100 görünür; gerçek yük gizlenmez.
