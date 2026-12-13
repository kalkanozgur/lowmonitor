# ADR-0057: Süreçler'de satırdan ve gruptan sonlandırma
- Tarih: 2026-12-13
- Durum: Kabul (kullanıcı, 2026-12-13: "ayrıntı görmeden end task diyebilmeliyiz … üst başlıktan altındaki tüm görevleri sonlandırabilmeliyiz")
- İlgili: ADR-0030 (sonlandırma, yükseltilmiş kopya), ADR-0054 (arayüz)

## Karar
1. Satırda iki düğme: bilgi (ayrıntı paneli) ve sonlandır; grup başlığında "hepsini sonlandır". Satıra tık artık ayrıntı açmaz, grup başlığında açar / kapatır.
2. İki aşamalı onay sürer. Hedef liste (PID + CreationTime) ilk tıkta sabitlenir; arama süzgeci açıksa yalnız görünen üyeler.
3. Erişim reddedilenler **tek** UAC ile: `lowmon-ui.exe --kill <pid> <ctime> [<pid> <ctime> …]`. Her süreç için denetimler (CreationTime, yasak liste) yükseltilmiş kopyada tekrarlanır. Çıkış kodu: ilk gerçek hata, yoksa 0.
4. `svchost.exe` grubu toplu sonlandırılamaz. `IsProcessCritical` olan süreç hiçbir yoldan (telefon dahil) sonlandırılamaz → `PROTECTED`.

## Sonuçlar
- Grupta ana süreçle birlikte kapanmakta olan çocuk süreç "erişim reddedildi" döndürür; boşuna UAC çıkmasın diye 200 ms sonra yeniden taranır.
- Yükseltilmiş kopya tek kod döndürür: kısmi hatada yükseltilenlerin hepsi hatalı sayılır, liste sonraki taramada düzelir.
