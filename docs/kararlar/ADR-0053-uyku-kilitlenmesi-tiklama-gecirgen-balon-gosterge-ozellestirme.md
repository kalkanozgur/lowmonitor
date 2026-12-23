# ADR-0053: Uyku / ekran değişiminde explorer kilitlenmesi, tıklama geçirgen balon, gösterge özelleştirme
- Tarih: 2026-12-12
- Durum: Kabul (kullanıcı, 2026-12-12: soru kartları "Balon: hep tıklama geçirgen", "Kısayol: tray kapalıysa yalnız tray", "Özelleştirme: tray menüsü", "Kaybolan: tüm taskbar"); ADR-0049'un "tray + arayüz birlikte" ve ADR-0051'in "bitti / hata balonu tıklanana dek kalır, balon tıklanabilir" kısımlarının yerini alır; madde 8'in (balon: hep geçirgen, ~%55 opak, 30 s solma) yerini ADR-0056, ADR-0060 ve ADR-0069 aldı
- İlgili: ADR-0032 / ADR-0033 (taskbar alt pencereleri), ADR-0034 / ADR-0051 (balon; 0051'in "balon tıklanana dek kalır, tıklanabilir" kısmının yerini alır), ADR-0040 (UIA worker), ADR-0049 (başlatıcı)

## Bağlam
- Olay günlüğü 2026-12-07…12: explorer.exe `AppHangXProcB1`, P6 = `lowmon-tray.exe` (6 kez); her biri `Power-Troubleshooter` uyanışından 1–10 dk sonra. Ayrıca `lowmon-tray.exe` `BEX64` 0xc0000409 (2 kez; `panic = "abort"` ile Rust paniği) ve `AppHangB1` (12-12 10:57, uyanıştan 3,5 dk sonra).
- Gösterge blokları explorer'ın `Shell_TrayWnd`'sinin alt penceresi; tray thread'i explorer'a eşzamanlı mesaj gönderen çağrılar yapıyor (`CreateWindowEx` / `DestroyWindow` → `WM_PARENTNOTIFY`, `SetWindowPos`). Beklerken tray'e **gönderilmiş** mesajlar (`WM_COPYDATA` hook, `WM_DISPLAYCHANGE`, `WM_SETTINGCHANGE`, `TaskbarCreated`) işlenir; bunlar `BAR` `RefCell`'i ödünçteyken yeniden giriyordu → panik.
- `WM_DISPLAYCHANGE` (uyanış, oyunun çözünürlük değişimi) anında `reset` yapılıyordu: explorer taskbar'ı yeniden kurarken bizim alt pencerelerimizi söküp yeniden takıyorduk.
- Deck hub kilidi telefon soketine yazarken tutuluyor (yazma zaman aşımı 2 s); UI thread her çizimde (`set_ai`, yanıp sönmede 66 ms) bu kilidi alıyordu.
- Askıdaki tray `Local\LowMonitorTray` kilidini tuttuğu için Başlat kısayolu yeni tray açamıyor, arayüz bağlanacak tray bulamıyordu.
- Balon tıklanabilir moddayken arkasındaki pencereye tıklanamıyordu; bitti / hata balonu tıklanana dek kalıyordu.

## Karar
1. **Göstergeye yalnız kuyruktan dokunulur.** Gönderilmiş mesaj işleyicileri `BAR`'a dokunmaz: `WM_COPYDATA` olayı kopyalayıp kuyruğa alır + `WM_HOOK`; tema → `WM_DEFER`; ekran / `TaskbarCreated` → `defer_pause` (kuyruk + zamanlayıcı).
2. **Uyku ve ekran değişiminde sök, durulunca kur.** `PBT_APMSUSPEND` ve `WM_DISPLAYCHANGE` → `Bar::pause` (pencereler explorer'dan sökülür, `reset`'e dek çizim yok). Uyanış → 5 s, ekran değişimi / `TaskbarCreated` → son mesajdan 3 s sonra `reset`.
3. Blok pencereleri `WS_EX_NOPARENTNOTIFY` (oluştur / yok et explorer'a eşzamanlı bildirim göndermez).
4. AI kullanımı deck'e yalnız değişince yayınlanır (yanıp sönme çizimlerinde hub kilidi alınmaz). Tooltip (`phone_name`) ve sensör aboneliği (`wanted`) kilidi 2 s'de bir almaya devam eder.
5. Panik `deck.log`'a `PANİK:` satırıyla yazılır; uyku, uyanış, ekran değişimi, sökme ve yeniden kurma da birer satır (tekrar donarsa son yol görünür).
6. **Tek örnek devri:** ikinci tray kopyası, çalışan kopya yanıt veriyorsa ona `WM_REBUILD` (ikon + gösterge) gönderip çıkar; 3 s'de yanıt yoksa (askıda) onu sonlandırıp devam eder.
7. **Başlatıcı:** tray penceresi yok ya da askıdaysa yalnız `lowmon-tray.exe` (arayüz açılmaz); tray sağlıklıysa `lowmon-ui.exe`. ADR-0049'daki "tray + arayüz birlikte" davranışının yerini alır.
8. **Balon:** her zaman tıklama geçirgen, zemin ~%55 opak (eski ~%70). Çalışıyor 10 s, bitti / hata 30 s sonra solar; bekliyor kalır. Oturuma gitmek: balon görünürken AI bloğuna sol tık (görünmüyorsa eskisi gibi AI raporu).
9. **Özelleştirme:** `taskbar.toml` `[sys] show_cpu, show_cpu_c, show_gpu, show_gpu_c, show_mem, show_disk_c, show_up, show_down` (varsayılan hepsi açık = eski 2×4 düzen). Sütunlar sabit çift: CPU %/°C, GPU %/°C, MEM/HDD °C, ↑/↓; çiftin ikisi kapalıysa sütun çıkar, biri kapalıysa yeri boş kalır; hepsi kapalıysa blok gizlenir. Kök `font_pt` hazır boyları 8 / 9 / 10,5 / 12 pt. İkisi de tray "Göstergeler ▸" menüsünden, anında uygulanır.

## Sonuçlar
- Uyanıştan sonra gösterge ~5 s, çözünürlük değişiminden sonra ~3 s görünmez.
- Kilitlenmeler uyanıştan 1–10 dk sonra görüldü: yalnız uyku sökmesi değil, yeniden giriş düzeltmesi ve ekran değişimi (kilit açılınca monitör uyanır) sökmesi de gerekli.
- Askıdaki tray kullanıcıya sorulmadan sonlandırılır (yalnız aynı kullanıcının `LowMonitorTray` penceresinin süreci).
- Balona tıklayarak oturuma gitme kalktı; yerine AI bloğu tıklaması.
- 12 pt iki satır 32 px'lik küçük taskbar'a sığmaz (kırpılır); varsayılan 48 px'te sığar.
- Uyku / tam ekran senaryosu otomatik test edilemez: elle doğrulama gerekir. `SHQueryUserNotificationState` (balon tam ekran denetimi) çağrısı UI thread'inde kaldı.
