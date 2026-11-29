# ADR-0046: AI sağlayıcıları — yerleşim ve sağlayıcı arayüzü
- Tarih: 2026-11-29
- Durum: Taslak (kullanıcı onayı bekliyor)
- İlgili: ADR-0045 (hep görünür, S/W, simge), ADR-0032 (AI taskbar), ADR-0047 (Codex / Gemini veri kaynakları)

## Bağlam
AI bloğu yalnız Claude'u gösteriyor (`lowmon-ai`). Codex ve Gemini (Antigravity üzerinden) de eklenecek. Veri kaynakları ayrı araştırılıyor (ADR-0047); önce yerleşim ve sağlayıcı arayüzü sabitlenir, böylece kaynak hazır olunca yalnız okuyucu eklenir.

## Karar
1. **Sağlayıcı**: `Provider { Claude, Codex, Gemini }`. Her sağlayıcının kendi simge maskesi (`claude.a8` gibi 64×64 alfa, renksiz) ve satır çifti (`S` / `W` + yüzde + geri sayım) vardır. Maske yoksa simge çizilmez.
2. **Okuyucu arayüzü**: sağlayıcı başına `fn state() -> State` (`lowmon-ai`'daki `State` ile aynı: anlık görüntü, `fetched_at`, `error`, `active`). Veri okuyucusu olmayan sağlayıcı "veri yok" durumunda kalır (gri `S —` / `W —`, ADR-0045).
3. **Gösterim modu** (`taskbar.toml` `[ai] mode`, tray menüsü "AI ▸ Görünüm" ile değişir):
   - `side` — etkin sağlayıcılar yan yana ayrı bloklar (Claude sağda, sonra Codex, Gemini; mevcut blok mekanizması, sistem ızgarasının solunda)
   - `rotate` — tek blok, sağlayıcılar `rotate_sec` (varsayılan 8) aralıkla dönüşür; sol tık tüm sağlayıcıların raporunu açar
4. **Etkinlik**: `[ai] providers = ["claude"]` (varsayılan yalnız Claude). Listede olmayan sağlayıcı çizilmez, sorgulanmaz. Tray menüsünde her biri onay kutusudur.
5. **Kapsam dışı**: etkinlik balonu (ADR-0034) yalnız Claude Code hook'larıyla kalır; deck/telefon `TOPIC_AI` Claude'da kalır (sağlayıcı alanı ayrı ADR).

## Sonuçlar
- (+) Yeni sağlayıcı = bir okuyucu + bir simge maskesi; yerleşim kodu değişmez.
- (+) Varsayılan davranış aynı (yalnız Claude).
- (−) `side` modunda 3 blok dar taskbar'da yer yer kısılabilir; `rotate` bunun için var.
- (−) Menü ve ayar yüzeyi büyür (`[ai] mode`, `providers`, `rotate_sec`).
