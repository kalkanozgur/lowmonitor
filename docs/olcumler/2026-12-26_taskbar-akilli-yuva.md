# Taskbar akıllı yuva: çizim maliyeti (2026-12-26)

- Düzenek: Ryzen 7 5800H, release derleme, `draw` 1000 kez, 48 px / 96 DPI, 2×4 ızgara; 3 tekrar. Pencereye basma dahil değil.
- Araç: geçici `zz_cost_grid` testi (repoda tutulmadı).

| Izgara | µs / çizim |
|---|---|
| Önceki (yalnız hücreler) | 174–179 |
| 16 çubuk + yuva | 218–225 |

- Sonuç: çizim başına ~45 µs fazla. Izgara 2 s'de bir çizilir → ≈ 0,02 ms/s; tray bütçesi (~3 ms/s) içinde.
- Ölçülmeyen: `CH_TOP` aboneliğinin trafiği (5 s'de bir ≤ 5 kayıt), çalışan tray'de toplam CPU.
