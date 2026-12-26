# ADR-0095 — Süreç başına anlık ağ hızı ve toplam G/Ç

- **Durum:** Kabul (kullanıcı, 2026-12-26: "sen step1den başla"); kurulu serviste doğrulandı (2026-12-26).
- **İlgili:** ADR-0094 (24 saatlik toplam), ADR-0037 (ETW), ADR-0006 (pipe)
- **Karar:**
  1. Servis ETW `Microsoft-Windows-Kernel-Network` (gönderme / alma, TCP ve UDP, v4 / v6) olaylarını **yalnız bir istemci sorarken** dinler; bağlantı kapanınca oturum durur. Geri döngü adresleri sayılmaz.
  2. Protokol: `ClientMsg::QueryNet` → `ServerMsg::Net(Vec<(pid, alınan, gönderilen)>)`; enum sonuna eklendi, `PROTO` değişmedi. Eski servis bağlantıyı kapatır, arayüz hız göstermez.
  3. Arayüz Süreçler açıkken 2 sn'de bir sorar; "Ağ" sütununda üstte hız, altta 24 saat.
  4. "G/Ç" sütununda hızın altında süreç başladığından beri **yazılan** toplam; ayrıntıda okunan + yazılan (servis gerekmez).
  5. ETW oturum kodu `etw.rs`'te ortaklaştı (UAC algılaması da kullanır).
- **Güvenlik:** pipe'a bağlanabilen her oturum açmış kullanıcı, tüm süreçlerin ağ bayt sayılarını sorabilir (içerik ve adres yok) ve dinlemeyi açtırabilir.
- **Sınırlar:** yük trafikle artar (ölçülmedi); oturum boyunca 1024'ten çok PID sayılmaz; toplam G/Ç dosya, aygıt ve önbellekten okumayı da içerir, ölen süreçlerinki kaybolur.
- **Deneme (2026-12-26):** yönetici olarak gerçek oturum, 15 sn: 16 süreç, PID'ler beklenen uygulamalara denk geldi.
- **Kurulu servis:** LocalService sağlayıcıyı açıyor, sekme kapanınca oturum duruyor, UAC algılaması çalışıyor (`docs/olcumler/2026-12-26_ag-hizi.md`).
- **Not:** VPN (ör. Tailscale) trafiği hem uygulamada hem tünel sürecinde sayılır.
