# ADR-0078 — Alt ajan `agy` bitişinde balon yok; dikkat balonu alttakini izler

- **Durum:** Kabul (kullanıcı, 2026-12-25; konsey: Claude, `agy` Gemini ×2, opencode ×2)
- **İlgili:** ADR-0070 madde 3'ün yerini alır; ADR-0060 (kalıcı "bitti"), ADR-0077
- **Bağlam:** Claude Code'dan `agy` alt ajanı / konsey çağrıldığında her biri tıklanana dek kalan bir "Bitti" balonu bırakıyor. Dikkat balonu da bir kez yükselince alttaki küçülse bile inmiyor.
- **Karar:**
  1. `agy` hook'u Claude Code'un ortam değişkenlerini miras alır (2026-12-25'te ölçüldü). `CLAUDECODE` varsa `lowmon-hook` hatasız `Stop` yerine `SessionEnd` yollar: oturum kaydı silinir. `StopFailure` ve çalışırken "bekliyor" / "çalışıyor" aynı kalır.
  2. Tray kota yenilemesini (ADR-0077) `SessionEnd`'de de tetikler.
  3. Dikkat balonu "çalışıyor" balonunu iki yönde izler; imleç dikkat balonundayken aşağı inmez.
- **Alternatifler:** 10 sn'lik geçici yeşil balon (ikinci bir "bitti" yaşam döngüsü); üst Claude oturumuna toplama (eşleme durumu); sağlayıcı başına ayrı balon (yerleşim kodu büyür). Reddedildi.
- **Sonuç:** Claude terminalinden elle açılan etkileşimli `agy` de "Bitti" göstermez. Araç hatasından sonra normal biten alt ajanın hata balonu da silinir (sonucu üst oturum görür). Alttaki metin değiştikçe dikkat balonu oynar.
