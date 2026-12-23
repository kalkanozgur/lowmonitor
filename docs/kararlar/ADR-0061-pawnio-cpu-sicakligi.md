# ADR-0061: AMD CPU °C için isteğe bağlı PawnIO
- Tarih: 2026-12-13
- Durum: Kabul (v1.6.0'da uygulandı, PR #116). Açık: aygıt izni (madde 3) hâlâ elle verilir
- İlgili: ADR-0033 (sürücü reddi, ACPI termal bölge), ADR-0048 §4 (HWiNFO yedeği), issue #101

## Bağlam
Termal bölgesi olmayan kartlarda (çoğu AMD masaüstü) CPU °C yalnız HWiNFO açıkken ve "Shared Memory Support" etkinken geliyor; ücretsiz sürümde bellek 12 saatle sınırlı. Zen sıcaklığı (SMN `THM_TCON_CUR_TMP`) yalnız çekirdek modundan okunur.

## Karar
1. **ADR-0033'teki "çekirdek sürücüsü yok" kuralı yalnız PawnIO için gevşer.** PawnIO (GPL-2.0, imzalı) yalnız imzalı modülleri çalıştırır. Kullanıcı kendisi kurar; LowMonitor kurucusu kurmaz.
2. **Okuma serviste.** `lowmon-svc`, son örnekten beri değer istendiyse `ioctl_read_smn(0x00059800)` çağırır (`Global\Access_PCI` mutex'i, 10 ms; açılamazsa mutex'siz). Mutex'i servis oluşturursa DACL `D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x00100001;;;WD)`: HWiNFO / LHM de açabilir. Servis LocalService kalır. Gerekli ayrıcalıklarına `SeCreateGlobalPrivilege` eklenir (Global paylaşılan bellek). Modül: PawnIO.Modules 0.2.12 `AMDFamily17.bin` (LGPL-2.1, `include_bytes!`, 10,4 KB).
3. **Aygıt izni.** PawnIO aygıtı yalnız SYSTEM ve yöneticilere açık; servis SID'i eklenmeli: `D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;<NT SERVICE\LowMonitor SID>)` (`SetupDiSetDeviceRegistryProperty` `SPDRP_SECURITY_SDS`, sonra `pnputil /restart-device ROOT\PAWNIO\0000`, yönetici).
4. **Tray'e paylaşılan bellek:** `Global\LowMonitorCpuTemp`, 16 bayt `[GetTickCount64 ms: u64][°C: f32]`, DACL `D:P(A;;GA;;;SY)(A;;GR;;;AU)`. 65 s'den eski, NaN ya da -20..150 dışı → `None`. Protokol ve log biçimi değişmez.
   - **İstek:** tray her okumada `Global\LowMonitorCpuTempReq` olayını kurar (otomatik sıfırlanır; kullanıcılara yalnız `EVENT_MODIFY_STATE`). Olay kurulmadıysa servis sürücüye dokunmaz: gösterge kapalıyken ve ACPI termal bölge varken IOCTL yok. İstek belleğe yazılmadı, çünkü bellek kullanıcılara salt okunur kalmalı.
   - Bellek ya da olay adı önceden alınmışsa (`ERROR_ALREADY_EXISTS`) özellik kapanır; yabancı DACL'lı nesne kullanılmaz.
5. **Sıra:** ACPI termal bölge → PawnIO → HWiNFO. PawnIO yok, izin yok ya da işlemci AMD 17h–1Ah değil → özellik kapalı, davranış bugünküyle aynı.
6. **°C:** LibreHardwareMonitor `Amd17Cpu.cs` ile aynı: `(raw >> 21) × 0,125`; bit 19 ya da bit 17:16 = 11 → −49. Tctl gösterilir (Tdie ofseti uygulanmaz).

## Sonuç
- (+) HWiNFO gerekmez; değer servis çalıştıkça gelir. Sürücüye yalnız servis dokunur.
- (−) **Açık iş:** aygıt izni (madde 3) elle verilir; kurucu / `lowmon-svc install` yapmıyor. PawnIO yeniden kurulursa izin sıfırlanabilir.
- (−) Yalnız AMD Zen (17h–1Ah).
- (−) Gösterge açıkken servis örnek başına en fazla bir IOCTL yapar; maliyeti ölçülmedi.
- (−) **Güvenlik:** aygıt izni alan servis, PawnIO'nun kabul ettiği her imzalı modülü yükleyebilir. AMDFamily17 P-state / CPPC MSR yazımına ve sınırsız SMN okumasına izin verir. Servis ele geçirilirse etki LocalService'in ötesine geçer.
- (−) Sürücü yalnız servis başlarken açılır. PawnIO ya da aygıt izni sonradan gelirse servis yeniden başlatılmalı.
- (−) Tctl, Zen1 X serisinde (ör. 1700X / 1800X) Tdie'den 20 °C, 2700X'te 10 °C yüksektir.

## Doğrulama (Ryzen 5 3600X, PawnIO 2.2.0)
Aşağıdaki ölçüm istek olayı ve mutex DACL'ı eklenmeden önceki sürümle yapıldı; son hâli birim testleriyle sınandı, kurulu serviste denenmedi.
- 2026-12-13, v1.5.0 üzerine uygulanmış derleme: servis saniyede bir 52–53 °C yazdı; tray `sensors.bin` kaydında CPU °C boştan 52,3 °C'ye geçti.
