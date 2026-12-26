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
