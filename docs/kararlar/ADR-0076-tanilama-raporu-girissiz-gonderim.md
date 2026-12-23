# ADR-0076: Tanılama raporu GitHub girişi olmadan gönderilir
- Tarih: 2026-12-23
- Durum: Kabul (kullanıcı, 2026-12-23: "github'a giriş yapmadan da diagnostics çalışsın", seçim: "Tek tıkla sana ulaşsın")
- İlgili: ADR-0043 (madde 4'teki "yükleme yok" bu kararla değişir; issue taslağı yolu kalır)

## Bağlam
Rapor oluşturmak hesap istemiyor, ama göndermenin tek yolu GitHub issue sayfasıydı. GitHub hesabı olmayan kullanıcı raporu iletemiyordu.

## Karar
1. Tray ve arayüzde "Raporu geliştiriciye gönder…": rapor Not Defteri'nde açılır, kullanıcı satır silebilir ya da sorunu yazabilir, onaylarsa kaydedilmiş dosya yollanır. Göndermeden önce maskeleme yeniden uygulanır.
2. Alıcı küçük bir Cloudflare Worker'dır (`infra/diag-worker`, bağımlılıksız tek dosya): raporu doğrular ve **gizli** `lowmonitor-reports` deposunda issue açar. `lowmonitor` herkese açık olduğu için oraya yazılmaz (rapor günlük satırları ve IP içerir).
3. GitHub anahtarı yalnız Worker'ın gizli değişkenindedir: ince ayarlı, tek depo, yalnız Issues yazma. Uygulamada anahtar yoktur.
4. Kötüye kullanım sınırı: gövde ≤ 60 KB, IP başına dakikada 3 istek, rapor biçimi denetimi; metin kod çitinde kalır (bağlantı ve @bahsetme çalışmaz). Worker IP'yi kaydetmez.
5. Kendiliğinden gönderim yok; her gönderim kullanıcının onayıyla.

## Sonuçlar
- (+) Tek onayla, hesapsız gönderim; raporlar herkese açık olmaz.
- (−) İşletilecek bir sunucu ve süresi dolan bir anahtar var. Anahtar dolunca gönderim `HTTP 502` verir; uygulama dosya yolunu gösterir.
- (−) Adres herkesçe görülebilir: dağıtık spam mümkün (Cloudflare sınırı yaklaşık, konum başına). Gerekirse Worker kapatılır, uygulama hata gösterir.
- (−) Rapor adsızdır: geri dönüş için kullanıcı iletişim bilgisini kendisi yazmalı.
