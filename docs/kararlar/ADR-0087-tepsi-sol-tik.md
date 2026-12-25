# ADR-0087: Tepsi simgesine sol tık

- Durum: Kabul (kullanıcı isteği, 2026-12-26)
- Tarih: 2026-12-26

## Bağlam
Sol tık hiçbir şey yapmıyordu.

## Karar
- `tray.toml` `left_click`: `open` (varsayılan), `processes`, `ai`, `menu`, `none`; Ayarlar > Genel'den seçilir.
- Açılacak arayüz yoksa menü gösterilir.
- Çift tık ayrıca ele alınmaz (tek tık gecikmesiz kalsın; arayüz tek örnek).
- Arayüz `--processes` ve `--settings` argümanlarını `--ai` gibi karşılar.

## Sonuç
Eski bir tray `left_click` alanını tanımaz ve `tray.toml`'u varsayılan sayar (balon ve güncelleme denetimi açık).
