# ADR-0090 — Tepsi simgesi saatin yanında, menü temalı (belgelenmemiş davranış)

- **Durum:** Kabul (kullanıcı ekranda onayladı, 2026-12-26: simge ve koyu menü; açık temaya geçiş denenmedi).
- **Karar:**
  1. Açılışta arka planda (1 sn arayla en çok 10 kez) `HKCU\Control Panel\NotifyIconSettings\*` taranır; `ExecutablePath` exe'mizse ve `IsPromoted` **yoksa** 1 yazılır. `{GUID}\...` yolları sondan eşleşir.
  2. Sağ tık menüsü `uxtheme` ordinal 135 / 136 ile koyu / açık zorlanır (Windows 10 1903+). Uygulamada tema ayarı yok: `AppsUseLightTheme` izlenir.
- **Sonuç / sınırlar:** İkisi de belgelenmemiş; Windows güncellemesiyle sessizce etkisiz kalabilir. Kullanıcının gizlediği simgeye (0) dokunulmaz. Yeni bağımlılık yok.
