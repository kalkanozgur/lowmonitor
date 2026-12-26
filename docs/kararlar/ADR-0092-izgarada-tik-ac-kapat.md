# ADR-0092 — Hücre ızgarasında tık aç / kapat

- **Durum:** Kabul (kullanıcı, 2026-12-26: "aktif hale getiremedim, hep pasif gri görünüyorlar"; ekranda henüz denenmedi).
- **İlgili:** ADR-0083 (madde 2'deki "iki tık ile yer değiştirme"nin yerine geçer), ADR-0085
- **Sorun:** Sürüklemek kapalı hücreyi açmıyordu; aç / kapa anahtarları ızgaranın altındaki ayrı listedeydi.
- **Karar:**
  1. Izgaradaki hücreye tıklamak onu açar / kapatır (tray komutu; tray kapalıyken ya da gösterge kapalıyken etkisiz). Her hücrede "açık / kapalı" yazar.
  2. Sürükle-bırak yer değiştirir; ızgaraya (ilk 8 yuva) bırakılan kapalı hücre aynı anda açılır.
  3. Alttaki anahtar listesi kalır (klavye ile erişim).
- **Sonuç:** Yer değiştirme yalnız sürüklemeyle.
