# ADR-0104: AI bloğunun üstünde tek oturum listesi

- Tarih: 2027-01-02
- Durum: Kabul (kullanıcı, 2027-01-02: "tek bi bubble mekanizmamız olsun ya. böyle çok karmaşık oldu"; konsey önerisinden "Her zaman 3 satır" seçildi)
- Yerine geçtikleri: ADR-0070 (iki balon), ADR-0069 (şeffaflık ayarı), ADR-0067'nin görünümü (4 satır, daktilo, kayan yazı; plan verisi kalır), ADR-0068 Faz 2 eki (balonların yerine açılan panel), ADR-0056'nın balon tıklaması, ADR-0075 ve ADR-0078'in balon kısımları
- Değişen kısım: zeminin opaklığı → ADR-0105
- İlgili: ADR-0051 (durum renkleri), ADR-0059 (hesap bloğu), ADR-0101 (arka plan işi, tam ekran)

## Bağlam
Aynı bilgiyi üç pencere gösteriyordu: "çalışıyor" balonu, dikkat balonu, fareyle açılan oturum paneli. Her birinin yeri, çizimi, saydamlığı, tıklaması ve zamanlayıcısı ayrıydı; balonlar birbirini izliyor, panel açılınca ikisi de gizleniyordu. Kullanıcı hangisinin ne zaman çıktığını izleyemiyordu.

## Karar
1. **Tek pencere, tek satır biçimi.** En sağdaki AI bloğunun üstünde, sağ alt köşesi sabit, yukarı büyür. Zemin her yerde opak.
2. **Dururken** en önemli 3 oturum, çalışanlar dahil; fazlası üstte `+N oturum`. Öncelik: bekliyor > hata > bitti > çalışıyor, eşitlikte en yeni; bitenlerin en yeni üçü sayılır. İlk üçte çalışan yoksa ve üçüncü satır "bitti" ise yerine en yeni çalışan gelir; bekleyen ve hata yer vermez.
3. **En önemli satır en altta**, bloğa en yakın: göz ve fare hep aynı yere gider.
4. **Fare blokta 200 ms durunca** aynı yerde büyür: bütün oturumlar (en çok 10 + `+N`), altlarında alt ajanları. Büyükken sıra sabittir, yeni oturum en üste eklenir. Fare ~0,4 s dışarıda kalınca 3 satıra iner.
5. **Tık:** satır o oturumu açar, biten / hatalı kaydı listeden düşürür. Bloğa tık en alttaki oturumu açar; açılacak penceresi yoksa kullanım raporu.
6. **Fareyi geçirme:** küçük listede çalışan satırın üstünde pencere soluklaşır ve tık alttaki pencereye geçer. Dikkat isteyen satır her zaman tıklanır. Büyük listede her satır tıklanır.
7. **Kalkan:** solma, daktilo / kayan yazı, `[ai] bubble_verbose`, `[ai] bubble_transparency`. Plan adımı, son araç ve araç süresi artık her zaman satırdadır. Eski dosyadaki iki anahtar yok sayılır, dosya reddedilmez.
8. Tek zamanlayıcı: fare izlenirken 100 ms, liste ekrandayken 1 s (süre yazısı, tam ekran denetimi), liste boşken yok.

## Alternatifler
Konsey (6 model) tek pencere, tek çizim ve animasyonların kalkmasında oybirliğine vardı; dururken ne görüneceğinde ayrıştı:
- Yalnız en önemli oturum: en az yer, ama çalışan oturumlar fareyle bakmadan görünmez.
- Çalışırken hiçbir şey, yalnız simge: en sakin, ama adım izlenmez.

## Sonuçlar
- Liste oturum varken hep ekranda: "çalışıyor" balonunun 10 s sonra solması yok. İstenmezse `bubble = false`.
- Çok hesapta liste çalışan hesabın bloğuna taşınmaz; hesap satırdaki harften okunur.
- Gerçek ekranda deneme ve tray CPU ölçümü birleştirmeden sonraki adımdır (HANDOFF).
