# ADR-0045: AI göstergesi hep görünür, S/W etiketleri, sağlayıcı simgesi
- Tarih: 2026-11-29
- Durum: Kabul (kullanıcı, 2026-11-29: "Evet, başla")
- İlgili: ADR-0032 (AI taskbar), ADR-0034 (etkinlik balonu)

## Bağlam
Veri hiç yokken (açılış / tray yeniden başlangıcı + Claude kapalı) AI bloğu gizleniyordu; kullanıcı gösterge yerinin sabit kalmasını istiyor. Antigravity üzerinden Gemini/Codex de eklenecek: etiketler kısa, başa sağlayıcı simgesi.

## Karar
1. Blok `[ai] enabled = true` iken **hep görünür**: veri yoksa `S —` / `W —` gri (Dim), eski veri gri, canlı veri tempo rengi. `enabled = false` hâlâ gizler.
2. Taskbar etiketleri **S** ve **W** (TR + EN): `S %33 · 4s16dk` / `W %68 · 16s26dk`. `lowmon-ui` AI sekmesi değişmez.
3. Satırların soluna sağlayıcı simgesi (Claude); veri yoksa/eskiyse soluk. Gemini/Codex ayrı ADR (veri kaynağı belirsiz).

## Sonuçlar
- (+) Gösterge yeri sabit, durum (pasif/aktif) renkten okunur.
- (−) Deck/telefon yolu değişmez (`set_ai(None)` telefonda gizler).
