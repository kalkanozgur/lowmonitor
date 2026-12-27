# ADR-0101: AI balonunda arka plan işi ve ayrıntı, tam ekranda gizleme, Codex sayacı

- Tarih: 2026-12-27
- Durum: Kabul edildi (ADR-0047'nin bayatlık ve dosya seçimini, ADR-0068'in "balon alt ajanı göstermez" durumunu günceller)

## Bağlam

Kullanıcı: AI balonları ve taskbar göstergesi daha çok şey anlatsın; tam ekranda kapansınlar; arka planda süren komut anlaşılsın; Codex bloğu doğru görünmüyor. Konsey (ChatGPT önerdi, Gemini eleştirdi, Claude hüküm verdi) şunları doğruladı:

- Tam ekran yalnız "çalışıyor" yanıp sönme tikinde yoklanıyordu; "bitti / bekliyor / hata" balonu videonun üstünde kalıyordu.
- Claude `Stop` hook'u `background_tasks` listesi taşıyor, okunmuyordu: komut sürerken balon "Bitti" diyordu.
- Açık duran Codex oturum dosyasının NTFS değişme zamanı donuyor (ölçülen fark 9 saat); süresi dolan 5 saatlik pencere "—" oluyordu; blok 6 dakikada soluyordu.

## Karar

- **Tam ekran:** balon varken 1 s'lik zamanlayıcı; balon, ön plan penceresi ya da bloğun ortasını örten pencere bloğun monitörünü tümüyle kaplıyorsa gizlenir (masaüstü, büyütülmüş, tıklamayı geçiren ve gizli pencereler sayılmaz). Kabuğun bildirim durumundan yalnız sunum ayarı kullanılır: meşgul / D3D durumu sistem genelidir, öteki monitördeki oyun buradaki balonu gizlerdi. Balon yokken zamanlayıcı yok.
- **Arka plan işi:** tur bittiği için durum "bitti" kalır; satır "Bitti · N arka planda" olur, altında ilk işin açıklaması. Komut metni ve yol gönderilmez. Sonraki istem ya da `Stop` ile yenilenir. Geç gelen araç sonu olayı "bitti"yi geri çevirmez.
- **Ayrıntılı balon:** süren alt ajanlar, 30 s'yi aşan aracın süresi, izin bekleyen aracın adı. Açık aracı olan oturum 10 dk'da değil 60 dk'da düşer.
- **Codex sayacı:** en yeni kayıt satırın `timestamp` alanıyla seçilir (dosya zamanı yedek); yalnız `codex` sınırı; süresi dolan pencere "↻"; blok yalnız kayıt 60 dk'dan eski ve kısa pencere yenilenmişse solar.

## Sonuçlar

- Arka plan komutu sessizce biterse hook gelmez: "N arka planda" sonraki istem, `Stop` ya da tıka kadar kalır.
- `background_tasks` biçimi belgeden; canlı yakalanmadı. Alan yoksa eski davranış.
- En yeni 7 gün klasöründen eski bir Codex konuşması sürdürülürse görülmez.
- Araç sürerken Claude süreci çökerse "çalışıyor" 60 dk kalır (önceden 10 dk).
- Tam ekran algılama ekranda video / oyunla henüz denenmedi.
- Balon görünürken saniyede bir uyanma (ölçülmedi, iş yalnız pencere sorgusu).
- Yapılmadı: tıklanan blok / hesaba göre balon seçimi, `MAX_SESSIONS` dolunca bekleyen oturumu koruma, ADR-0068 üzerine gelme paneli.
