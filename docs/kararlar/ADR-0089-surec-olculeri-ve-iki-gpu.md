# ADR-0089: Süreçlerde G/Ç ve GPU, geçmişte iki GPU

- Durum: Kabul (kullanıcı isteği, 2026-12-26)
- Tarih: 2026-12-26
- İlgili: ADR-0009, ADR-0033, ADR-0035, ADR-0054

## Karar
- Süreçler tablosuna **G/Ç** (okunan + yazılan, `SYSTEM_PROCESS_INFORMATION` `IO_COUNTERS`; zaten yapılan
  çağrı) ve **GPU** (D3DKMT `PROCESS_NODE`, en yoğun motor, iki donanım adaptörü) sütunları; ikisine de
  sıralama. Üstte toplam şeridi: CPU, bellek, disk okuma · yazma, ağ ↓↑, GPU (adaptör başına).
- GPU örneklemesi yalnız sekme açıkken, ayrı thread'de.
- Geçmiş ▸ GPU kartı hibrit sistemde ayrık ve tümleşik GPU'yu ayrı çizer. `sensors.bin` kaydının boş
  18–19. baytları (değer + 1; 0 = yok): boyut ve eski kayıtlar değişmez.
- Dar listede sütunlar PID → GPU → G/Ç sırasıyla gizlenir.

## Ölçüm (2026-12-26, AMD tümleşik + RTX 3060 dizüstü, ~330 süreç)
- Süreç başına GPU sorguları toplam ~2 ms (≈190 süreç açılabiliyor).
- Uyuyan ayrık GPU'nun genel düğüm sorgusu 20–55 ms (çoğu bekleme) → ayrı thread.

## Elenenler
- **Süreç başına ağ:** ETW ister (yönetici) → serviste ayrı iş ve UAC; şimdilik yalnız toplam.
- Süreç başına VRAM, iş parçacığı / tanıtıcı sayısı: istenmedi.

## Sınırlar
- G/Ç dosya önbelleğinden okunanı da sayar; diske giden bayt değildir.
- Açılamayan (sistem / korumalı) süreçlerde GPU "—".
- Canlı sekmesi ve telefon yalnız ayrık GPU'yu gösterir (protokol `lowdeck-proto`'da).
