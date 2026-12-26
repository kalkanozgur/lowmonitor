# ADR-0098: Göstergede iki GPU, akıllı yuva varsayılan kapalı

- Tarih: 2026-12-26
- Durum: Kabul edildi (ADR-0097'yi günceller)

## Bağlam

ADR-0097 kurulu denendi. Kullanıcı: grafik hep en solda olsun; yuvadaki süreç satırı ("svchost 5 %") beğenilmedi; GPU hücresi yalnız ayrık kartı (RTX 3060) gösteriyor, o da çoğu zaman %0. Yuva ayrıca yanındaki hücreyi tekrar ediyordu. Konsey (Opus, Gemini Helium, ChatGPT, 2 OpenCode) süreç satırının kalkmasında birleşti; GPU biçimi ve yuvayı kullanıcı seçti.

## Karar

- Çekirdek çubukları bloğun en solunda (CPU hücresinin yerinden bağımsız).
- Akıllı yuva varsayılan **kapalı**; açılırsa tek satır yükselen gösterge, süreç adı yok; gösterge tabanının altına düşünce hemen boşalır. Tray `CH_TOP` aboneliği kaldırıldı.
- Hibrit sistemde GPU sütunu çalışan kartı gösterir: üstte `iG` / `dG` kullanımı. Ayrık karta, kullanımı ≥ %30 ya da ≥ %5 olup tümleşikten az değilken hemen geçilir; 3 okuma (≈ 6 s) çalışmayınca tümleşiğe dönülür.
- Alt satır hep ayrık kartın sıcaklığı; kart uyuyorsa `dG: uyku`. Uyuyan kart yine sorgulanmaz (ADR-0091).
- Tümleşik GPU 10 s yerine 4 s'de bir okunur (sorgu 1,4–2,3 ms → ek ≈ 0,3 ms/s).

## Sonuçlar

- Tümleşik GPU'nun sıcaklığı gösterilmez.
- Tek GPU'lu sistemde hücreler değişmez.
