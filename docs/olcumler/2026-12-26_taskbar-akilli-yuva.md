# Taskbar akıllı yuva: çizim maliyeti (2026-12-26)

- Düzenek: Ryzen 7 5800H, release derleme, `draw` 1000 kez, 48 px / 96 DPI, 2×4 ızgara; 3 tekrar. Pencereye basma dahil değil.
- Araç: geçici `zz_cost_grid` testi (repoda tutulmadı).

| Izgara | µs / çizim |
|---|---|
| Önceki (yalnız hücreler) | 174–179 |
| 16 çubuk + yuva | 218–225 |

- Sonuç: çizim başına ~45 µs fazla. Izgara 2 s'de bir çizilir → ≈ 0,02 ms/s; tray bütçesi (~3 ms/s) içinde.
- ADR-0098: `CH_TOP` aboneliği kaldırıldı. Tümleşik GPU sorgusu (release, 100 kez, 3 tekrar, 4 düğüm): 1,42 / 1,60 / 2,32 ms; 10 s yerine 4 s'de bir → ≈ +0,3 ms/s.
- Kurulu tray (ADR-0097, oturum balonu çalışırken, 30 s): 15,1 ve 5,2 ms/s; boşta ölçülmedi.
