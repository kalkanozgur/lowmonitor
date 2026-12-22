# ADR-0072: Yanıp sönmede hızlı yol, 125 ms zamanlayıcı
- Tarih: 2026-12-22
- Durum: Kabul (konsey 4/4; madde 3 konsey 3/4; kullanıcı, 2026-12-22: "üçü onaylıyosa uygula")
- İlgili: ADR-0051 madde 7, ADR-0066, ADR-0069 madde 4 (66 ms zamanlayıcı bu kararla değişir)

## Bağlam
Canlı profilde tray yükünün ~%60'ı yanıp sönmeydi: her karede tam yerleşim, widget sorgusu, tam ekran sorgusu ve metin üretimi yapılıyordu; değişen yalnız simge rengi.

## Karar
1. `TIMER_BLINK` 66 → 125 ms. En kısa renk kademesi ~160 ms, dalga ve balon karesi 250 ms: kare atlanmaz.
2. Yalnız simge değiştiyse hazır resim basılır (`Bar::swap_icon`); pencere geçersiz, gizli ya da taskbar'ın XAML penceresinin altındaysa tam yerleşim.
3. Kareler arasında `render` yerine `recolor`; tam `render` en geç 2 s'de bir (Codex / Gemini okuması, süre metni).
4. Tam ekran denetimi balon varken ~1 s'de bir (`Bar::bubble_track`).

## Sonuçlar
- Balon tam ekran uygulamanın üstünden ≤ 0,5 s yerine ≤ ~1 s'de kalkar; üzerine gelme 66 yerine 125 ms'de algılanır.
- Sistem ızgarası kapalıyken, olaysız değişen widget konumu AI metni değişene dek eski kalabilir.
- Reddedilen: `UpdateLayeredWindowIndirect` + kirli dikdörtgen; ölçüldü, kazanç yok (83 → 90–105 µs).
