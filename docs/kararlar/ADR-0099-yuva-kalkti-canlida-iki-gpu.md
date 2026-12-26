# ADR-0099: Akıllı yuva kalktı, GPU hücre adları, Canlı'da iki GPU

- Tarih: 2026-12-26
- Durum: Kabul edildi (ADR-0097 ve ADR-0098'i günceller)

## Bağlam

ADR-0098 kurulu denendi. Kullanıcı: 3060 çalışmazken `iG` değil `GPU` yazsın; sıcaklık hücresi de `GPU` yazsın; aynı bilgi iki kez görünmesin (yuva `MEM ↑ 90 %` yazarken yanında MEM hücresi vardı); Geçmiş'teki tümleşik GPU Canlı'da da olsun. Yuva yalnız ızgaradaki hücreleri tekrar edebiliyordu ve beş renk tonu yükseleni zaten gösteriyor.

## Karar

- Akıllı yuva ve ayarı tamamen kaldırıldı. `taskbar.toml`'daki eski `[sys] smart` anahtarı okunur ama yok sayılır (bilinmeyen anahtar tüm taskbar ayarını varsayılana düşürürdü).
- GPU kullanım hücresi: tümleşik gösterilirken `GPU`, ayrık kart çalışırken `dG`. Sıcaklık hücresi hep `GPU` (değer ayrık kartın; uyuyorsa `GPU: uyku`).
- Canlı ▸ GPU: ayrık ve tümleşik ayrı çizgi ve satır; büyük değer ikisinden yüksek olan.
- Tümleşik kullanımı arayüz kendisi okur (`SecondGpu`, 4 s'de bir); ana adaptörü açmaz, uyandırmaz. `lowdeck-proto` `Sensors` mesajına alan eklenmedi: protokol ayrı depoda ve telefonla ortak.

## Sonuçlar

- Okuma ≈ 1,2–1,7 ms (8 okumanın biri 14,5 ms), açılış 4,4 ms; arayüz CPU'suna ek ≈ 0,4 ms/s (hesap).
- Tray de aynı adaptörü okur: arayüz açıkken sorgu iki kez yapılır.
