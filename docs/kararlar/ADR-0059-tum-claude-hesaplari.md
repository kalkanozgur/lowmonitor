# ADR-0059: İsteğe bağlı olarak tüm Claude hesapları aynı anda gösterilir
- Tarih: 2026-12-13
- Durum: Kabul (kullanıcı, 2026-12-13: soru kartı "Gösterge: iki hesap aynı anda"; "uygulamayı kullananların çoğunun tek hesabı var. onu seçilebilir yap")
- İlgili: ADR-0052 (aktif Claude hesabı), ADR-0045 / ADR-0046 (AI bloğu, sağlayıcılar), ADR-0055 (Ayarlar)

## Bağlam
ADR-0052 ile gösterge yalnız aktif hesabı (son yazılan oturumun org'u) gösteriyor. İki hesapla (kişisel + iş) çalışan kullanıcı iki limiti birlikte görmek istiyor. Kullanıcıların çoğunun tek hesabı var; onlarda davranış ve sorgu sayısı değişmemeli.

## Karar
1. `ai.toml` `all_accounts` (varsayılan `false`). Ayarlar ▸ AI kullanımı ▸ "Tüm Claude hesaplarını göster".
2. Açıkken ve ≥ 2 Claude Code girişi (`.claude` + `.claude-<ad>`, ADR-0052 §2) varsa işçi her turda diğer girişleri de sorgular. Gösterilen (aktif) hesap yeniden sorgulanmaz. Hangi girişin hangi hesap olduğu org eşlemesiyle (`oauth/profile`, önbellekli) bulunur.
3. Taskbar Claude bloğu: her giriş bir sütun, sıra dosya sırası (`.claude` solda, ek girişler ada göre). Simge ve etkinlik rengi tek.
4. Tray menüsü ve Ayarlar durum satırı hesap başına `ad · S x% · W y%` satırı gösterir.
5. AI sekmesi: tray her hook olayında oturum → org eşlemesini `ai/session-org.txt`'ye bir kez yazar; Fetcher öğrendiği org → giriş adını `ai/accounts.txt`'ye. Ayar açık ve ≥ 2 hesabın oturumu varsa "Tüm hesaplar / claude / work" çipleri; kartlar, grafik ve listeler seçili hesaba göre. Eşlemesi olmayan (özellikten önceki) oturumlar "bilinmiyor".
6. Telefon (`AiUsage`), Canlı AI bandı ve CSV değişmez: aktif hesap (ADR-0052). Protokol değişmez.

## Sonuçlar
- Açıkken her turda ek hesap başına bir usage isteği.
- Sütunlarda hesap adı yazmıyor; ayırt etmek için sıra sabit, adlar menüde ve Ayarlar'da görünür.
- Ek girişin token'ı tray tarafından yenilenir (ADR-0052 §4); aynı girişi kullanan CLI varsa oturumdan düşebilir (aynı risk).
- Aktif org'un girişi yoksa gösterge hatası (ADR-0052 §3) sütunlarda görünmez, menüde görünür.
