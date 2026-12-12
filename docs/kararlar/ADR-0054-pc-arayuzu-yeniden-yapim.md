# ADR-0054: PC arayüzü yeniden yapımı — Slint kalır, tiny-skia grafik, Fluent çerçeve
- Tarih: 2026-12-12
- Durum: Kabul (kullanıcı, 2026-12-12: soru kartları "Slint + tiny-skia", "Menü: otomatik daralt"; sekmeler tek tek kullanıcıyla yeniden tasarlanır)
- İlgili: ADR-0019 / ADR-0031 (Slint, `lowmon-ui`), ADR-0005 (geçmiş), ADR-0032 (AI sekmesi), ADR-0030 (yükseltilmiş kopya)

## Bağlam
- Kullanıcı mevcut PC arayüzünü beğenmiyor: Win11'e yakın, sistemli, az kaynak tüketen, grafiklerde sorun çıkarmayan bir arayüz istiyor. İleride Linux olasılığı var. Telefon (LowDeck) ve `lowdeck-proto` kapsam dışı.
- Ölçüm (`docs/olcumler/2026-12-12_ui-teknoloji-spike.md`): aynı "Canlı" sahnesi (5 kart × 300 nokta, 1 Hz).

  | | exe | private | CPU |
  |---|---|---|---|
  | Mevcut Slint (`Path` grafik) | 9,87 MB | ~5,5 MiB | ~1–2,4 ms/s |
  | Slint + tiny-skia (spike S) | 7,47 MB | 6,3–8,5 MiB | 3,8–13 ms/s; maliyetin çoğu satırları her saniye `set_vec` ile yeniden kurmak |
  | iced 0.14 tiny-skia (spike I) | 2,63 MB | 7,5 MiB | 33–34 ms/s; her tick tüm pencere rasterleniyor |

- Slint yazılım renderer + winit Windows'ta saydam pencere açmıyor: gerçek Mica yok. Slint fluent stili sistem vurgu rengini (`DwmGetColorizationColor`) ve açık/koyu temayı zaten okuyor.
- WinUI 3: yalnız Windows, bellek bütçesini aşar, C++ / App SDK getirir → elendi.

## Karar
1. **Slint kalır** (yazılım renderer, winit). Arayüz baştan yapılandırılır: tasarım token'ları (`ui/theme.slint`: renk Fluent `Palette`'ten, aralık, yazı, köşe), ortak bileşenler (`ui/components/`), sayfa başına dosya (`ui/pages/`).
2. **Grafikler Rust'ta tiny-skia ile** piksel tamponuna çizilir (`SharedPixelBuffer` → `Image`), fiziksel piksel boyutunda (DPI duyarlı); yalnız yeni veride / boyut ya da tema değişince. tiny-skia 0.12 Slint → resvg ağacında zaten var (yeni bağımlılık değil, yalnız doğrudan bildirim). Hover çizgisi ve kutucuk Slint katmanında, görüntü yeniden çizilmez.
3. **Çerçeve:** sol gezinme menüsü (Canlı, Olaylar, Geçmiş, Süreçler, AI; altta Ayarlar), Segoe Fluent Icons glifleri (sistem yazı tipi, dosya gömülmez). Pencere ≥ 900 px → 200 px etiketli, altında 48 px simge rayı. Renkler sistem temasını ve vurgu rengini izler; Mica yerine düz Fluent zemin.
4. **Performans kuralları:** liste modelleri yerinde güncellenir (`set_row_data`; uzunluk değişmedikçe `set_vec` yok); sürekli animasyon / timer yok. Fluent std-widgets'ın kısa hover geçişleri yalnız etkileşimde çalışır (sürekli değil).
5. **Davranış aynı:** deck istemcisi ve abonelikler, küçültmede abonelik düşmesi, `WM_APP + 6` ile tray'e yeniden yükleme, tek örnek (pencere başlığı `LowMonitor`), `--ai` / `--kill` / `--service-settings`, sekme indeksleri 0–5.
6. Sekme içerikleri kullanıcıyla tek tek yeniden tasarlanır; her sekme ayrı commit, gerekirse bu ADR'ye ek.

## Sonuçlar
- Kod ve görünüm sistemli hale gelir; Linux'a taşınırken UI katmanı değişmez (Windows kodu `win.rs`'te).
- Bellek bütçesi (spek §1, ~5 MiB) korunmalı: her sekme sonrası ölçüm.
- Gerçek Mica / akrilik yok; istenirse ileride GPU renderer ayrı karar (bellek maliyeti).
