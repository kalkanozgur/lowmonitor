# Arayüz kaynak kullanımı: Canlı ve Süreçler (eski / yeni)

**Tarih:** 2026-12-26 · **Makine:** 16 mantıksal işlemci, hibrit dizüstü (AMD tümleşik + NVIDIA ayrık, ayrık uyku hâlinde), ~310 süreç

## Düzenek
- Eski: `9a18dde` (G/Ç ve GPU sütunlarından önce). Yeni: `89ec116` (#161 + #162). İkisi de `cargo build --release`.
- Veri kaynağı ikisinde de aynı çalışan tray. Pencere 1000×640 mantıksal, imleç pencerenin dışında (liste üzerinde durursa tarama donar).
- Sekme geçici `LOCALAPPDATA`'daki `ui-state.txt` ile seçildi. Isınma 10–15 s, ölçüm 55–60 s, `TotalProcessorTime` farkı; bellek `WorkingSetPrivate`.

## Sonuç (tek çekirdek yüzdesi; 16'ya bölününce toplam CPU)

| Durum | CPU % | Private WS MB | Tutamaç |
|---|---|---|---|
| Canlı, eski (5 koşu) | 0,09 – 0,26 | 7,4 – 10,9 | 236 – 238 |
| Canlı, yeni (5 koşu) | 0,13 – 0,23 | 7,6 – 7,9 | 241 – 243 |
| Süreçler, eski (2 koşu) | 0,11 – 0,37 | 6,9 – 7,1 | 222 |
| Süreçler, yeni (2 koşu) | 0,82 – 1,05 | 7,0 – 7,7 | 407 – 409 |

## Karar
- Canlı: ölçülebilir fark yok (aralıklar örtüşüyor; `TotalProcessorTime` çözünürlüğü 15,6 ms).
- Süreçler: ek ~0,6 – 0,9 puan tek çekirdek (toplam CPU'nun ~%0,05'i). Süreç başına GPU sorgusu ve süreç tutamaçları (süreç başına +1); yalnız sekme açıkken. Bellek aynı. Kabul (ADR-0089).
- Sonradan eklenen kaydedilen bellek + pil (2 s'de birer çağrı) bu ölçümde yok; ölçülmedi.

## GPU örneğinin kırılımı ve ana adaptör sorgusunun kaldırılması

`ProcGpu::sample`, 307–308 süreç, `--release`, 60 örnek × 2 tur (geçici test, depoda değil):

| Durum | CPU ms / örnek | Süre ms / örnek |
|---|---|---|
| Yalnız adaptör toplamları (süreç yok) | 4,4 – 5,0 | 63 – 68 |
| Tüm süreçler | 7,0 – 7,3 | 70 – 84 |
| Ana adaptör toplamı sorgulanmadan, yalnız toplam | 3,4 – 3,7 | 3,3 – 3,4 |
| Ana adaptör toplamı sorgulanmadan, tüm süreçler | 4,7 – 5,0 | 5,0 – 5,1 |

- Karar: ana (ayrık) adaptörün toplamı tray'in canlı örneğinden (≤ 5 s); yoksa arayüz sorgular.
- Uygulama içi (Süreçler, 90 s, iş parçacığı CPU'su): `gpu` 328 ms (önce, 1 koşu) → 344 / 203 / 266 ms; toplam tek çekirdek %0,78 → 0,71 – 0,92. Fark ölçüm gürültüsü içinde.

## Tray sensör okuması: ikinci GPU aralığı

`Sensors::read` (yalnız GPU'lar), `--release`, 120 okuma, 500 ms arayla (geçici test, depoda değil):

| Durum | CPU ms / okuma | Süre ms / okuma |
|---|---|---|
| İkinci GPU her okumada | 6,12 | 32,2 |
| İkinci GPU 5 okumada bir | 3,52 | 26,5 |

- Karar: ikinci GPU 10 s'de bir (tray okuma aralığı 2 s). `RunningTime` birikimli olduğundan ortalama korunur; dakika içi tepe 10 s ortalamasıdır.
- Uygulama içinde (tray süreci) ayrıca ölçülmedi.

