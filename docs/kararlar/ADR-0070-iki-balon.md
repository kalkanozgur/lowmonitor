# ADR-0070: "Çalışıyor" ve dikkat isteyen oturumlar için ayrı iki balon
- Tarih: 2026-12-22
- Durum: Kabul (kullanıcı, 2026-12-22: "iş hesabımdan gelen ai bubble'a tıklayamadım"; üç seçenekten "İki balon")
- İlgili: yerini ADR-0104 aldı; madde 3'ün yerini ADR-0078 aldı; ADR-0051'in tek balon önceliğini değiştirir; ADR-0056 (tıklama), ADR-0059 (hesap bloğu), ADR-0067, ADR-0069

## Bağlam
Tek balonda "çalışıyor" "bitti"nin önündeydi. Bir hesapta oturum biterken başka bir oturum çalışıyorsa "bitti" görünmüyor, görünen "çalışıyor" balonu da tıklamayı alttaki pencereye geçiriyordu. 2026-12-22 olayında iş oturumu 19:20:06'da bitti, kişisel oturum o sırada çalışıyordu; tıklama tray günlüğünde iz bırakmadı.

## Karar
1. İki balon penceresi: "çalışıyor" (fareyi geçirir, üzerine gelince saydamlaşır, ADR-0069) ve bekliyor / hata / bitti (her zaman tıklanır).
2. Her balon kendi oturumunun hesap bloğundan çıkar. Dikkat balonunda öncelik bekliyor > hata > bitti; diğerleri `+N oturum` olarak sayılır (bitenler dahil). Tık "bitti" / "hata" kaydını siler, sıradaki gelir.
3. Dikkat balonu kendi bloğunun hemen üstünde durur; yalnız "çalışıyor" balonuyla yatayda çakışırsa onun üstüne çıkar (kullanıcı, 2026-12-22: "done yukarlarda kaldı"). Çıktıktan sonra içeriği değişene ya da alttaki kapanana dek inmez (tıklanırken zıplamasın).
4. AI bloğuna tık, balon görünürken önce dikkat balonundaki oturumu, yoksa çalışanı açar.
5. Penceresi bilinmeyen oturumun balonu da fareyi alır: "bitti" / "hata" tıkla kapanır.

## Alternatifler
- Üç ayrı balon: ekranda en çok yeri kaplar.
- Tek balonda "bitti"yi öne almak: tıklanana kadar çalışan oturumun adımları görünmez.

## Sonuçlar
- Bir ek katmanlı pencere (ilk gösterimde kurulur); CPU / bellek etkisi ölçülmedi.
- Ayrıntısız görünümde "çalışıyor" 10 s sonra solunca çakışan dikkat balonu aşağı iner, yeni araçta geri çıkar.
- Deneme balonu artık "çalışıyor" penceresini kullanır: şeffaflık ayarı ona da tam uygulanır (ADR-0069 madde 3'ün deneme balonu kısmı değişti).
