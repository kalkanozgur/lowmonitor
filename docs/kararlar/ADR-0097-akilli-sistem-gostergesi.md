# ADR-0097: Akıllı sistem göstergesi

- Tarih: 2026-12-26
- Durum: Kabul edildi (kullanıcı: tasarım seçeneklerinde "A + B")

## Bağlam

Kullanıcı taskbar ızgarasının boştayken sakin kalmasını, yük artınca o an yükseleni göstermesini ve CPU'da hem ortalamayı hem çekirdek başına yükü istedi. Konsey (2 Opus, Gemini Helium + Hydrogen, 2 OpenCode) üç istek için tek davranış önerdi.

## Karar

- **Beş ton:** gri → beyaz → sarı → turuncu → kırmızı. Yüzde: 15 / 60 / `warn_pct` / `crit_pct`; MEM: 60 / 70 / `warn_pct` / `crit_pct`; CPU-GPU °C: eşik−20 / eşik−10 / eşik / kritik; disk °C: eşik−10 / eşik−5 / eşik / kritik; ağ: ≥ 100 KB/s beyaz, ≥ 10 MB/s sarı. Ton hemen yükselir, eşiğin 3 birim altına inince düşer.
- **Akıllı yuva** (ızgaranın dış, sol kenarında): üst satır yükselen gösterge (CPU / GPU / MEM / DISK), alt satır en çok CPU kullanan süreç. Yükselme: taban üstü ve yavaş ortalamadan 15 puan (MEM 5) fazla ya da `warn_pct` üstü (MEM `crit_pct`). En az 5 örnek (≈ 10 s) kalır; başka gösterge ancak 10 puan önde ise alır.
- **Yuva biçimi ayarlanır** (`[sys] smart`): `fixed` (varsayılan; boşken yeri durur, komşu göstergeler kaymaz), `compact` (boşken daralır), `off`.
- **Çekirdek çubukları** (`[sys] cores`): CPU hücresinin solunda en çok 16 çubuk. Yükler büyükten küçüğe sıralanıp 3 örnek ortalanır: iş parçacığı çekirdek değiştirince çubuklar titremez, tek uzun çubuk = tek çekirdek tıkanması.
- Süreç adı için tray `CH_TOP`'a da abone olur (servis varsayılan 5 s'de bir yollar); protokol ve servis değişmez.

## Sonuçlar

- Ryzen 7 5800H'de çekirdek başına sıcaklık okunamıyor (yalnız paket Tctl); uydurma ısı haritası yok, `CPU °C` hücresi olduğu gibi.
- Sabit biçimde blok çubuk + yuva kadar genişler.
- Eşikler yargıya dayanıyor; kullanımda ayarlanabilir.
