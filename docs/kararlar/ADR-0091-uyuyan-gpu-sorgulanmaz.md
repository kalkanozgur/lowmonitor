# ADR-0091 — Uyuyan ayrık GPU sorgulanmaz

- **Durum:** Kabul (2026-12-26; ölçüm `docs/olcumler/2026-12-26_gpu-uyku.md`: D0 %38 → %0,7).
- **Sorun:** Tray'in 2 s'lik D3DKMT sorgusu hibrit dizüstünde NVIDIA'yı her seferinde D0'a kaldırıyor. Ölçüm 2026-12-26 (60 örnek): tray kapalı %0, açık %38 uyanık (~1,1 s / ~2,1 s).
- **Karar:** Hibrit ayrık GPU için her okumadan önce güç durumu PnP'den okunur (`DEVPKEY_Device_PowerData`; aygıt `DEVPKEY_Gpu_Luid` ile eşlenir). D0 değilse hiçbir D3DKMT sorgusu gönderilmez: kullanım %0, sıcaklık yok. Süreçler sekmesi (`ProcGpu`) de aynı kurala uyar. Durum okunamazsa eski davranış.
- **Maliyet:** okuma başına ~50 µs CPU, açılışta bir kez ~0,16 ms eşleme. Yeni bağımlılık yok (`windows-sys`'te iki özellik).
- **Sonuç / sınırlar:**
  - Uyurken GPU °C boş; sıcaklık geçmişinde boşluk olur.
  - İki okuma arasında başlayıp biten kısa bir GPU işi sonraki uyanık okumaya eklenir.
  - Açılışta ve yeni motor taramasında (GPU uyanıkken) sorgu yapılır.
  - Bir başka uygulama GPU'yu uyandırdığında tray sorgular; uyku zaman aşımı 2 s'den uzun sürücülerde tray onu uyanık tutabilir (bu cihazda ~1 s).
