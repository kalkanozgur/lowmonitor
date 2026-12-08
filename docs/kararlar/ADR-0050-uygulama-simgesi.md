# ADR-0050: Uygulama simgesi (`assets/lowmonitor.ico`)
- Tarih: 2026-12-08
- Durum: Kabul (kullanıcı, 2026-12-08: soru kartları + tasarım geri bildirimi)
- İlgili: ADR-0049 (Başlat menüsü başlatıcısı), ADR-0038 (Inno Setup kurucusu)

## Bağlam
Repoda `.ico` yoktu; `LowMonitor.exe` kısayolu, tray ve arayüz exe'leri Windows'un varsayılan simgesiyle görünüyordu (ADR-0049 Sonuç).

## Karar
1. **Tasarım:** tray simgesinin çift çubuğu; koyu yuvarlak köşeli zemin `#1C1C1C` (arayüz yüzeyi), gri iz (`#8A8A8A`, alfa 97). Sol çubuk beyaz `#E6E6E6` (%45), sağ çubuk turuncu `#F0A030` (%80, tray uyarı rengi). Kullanıcı isteği: arayüz renkleri, daha dolu çubuk sağda ve turuncu.
2. **Üretim:** `scripts/make-icon.ps1` (PS 5.1, System.Drawing) 16–256 px PNG girdili ICO yazar; `.ico` repoda takip edilir, betik yalnız tasarım değişince çalışır. Çubuklar piksel hizalı (küçük boyutta keskin).
3. **Gömme:** exe kaynağına, yeni bağımlılık olmadan: `assets/embed-icon.rs` (`build.rs`'lere `include!`) Windows SDK `rc.exe` ile `.res` derler, `cargo:rustc-link-arg-bins` ile bağlar. Hedefler: `LowMonitor.exe`, `lowmon-tray.exe`, `lowmon-ui.exe`. `rc.exe` yoksa uyarı + simgesiz exe; `CI` ortamında build durur (sürüm simgesiz çıkmasın).
4. **Kurucu:** `SetupIconFile` aynı `.ico`; Başlat menüsü kısayolu simgeyi exe'den alır.

## Sonuç
- (+) Kısayol, görev çubuğu ve Gezgin'de tutarlı simge; bağımlılık yok (`embed-resource` / `winres` eklenmedi).
- (−) Derleme makinesinde Windows SDK (`rc.exe`) gerekir; yoksa `RC` ortam değişkeniyle verilir.
- (−) Tray'in kendi bildirim alanı simgesi değişmez (çalışma anında çizilir, ADR-0032).
