# ADR-0075: Ağ değişince tray donmaz; boşta animasyon durur; bekleme yalnız isteyenle kapanır
- Tarih: 2026-12-23
- Durum: Kabul (konsey, her madde en az 3/4; kullanıcı, 2026-12-22: "üçü onaylıyosa uygula")
- İlgili: ADR-0031 (telefon sunucusu), ADR-0067 (kayan yazı maddesi bu kararla değişir), ADR-0051 ve ADR-0072 (yanıp sönme), ADR-0052 (hesap), ADR-0068 (alt ajan), ADR-0073 (servis kayıtları), ADR-0074 (`Interrupt` notu)

## Bağlam
- Telefon dinleyicisi kapanırken bekleyen `accept`, kendine bağlanarak uyandırılıyordu. Ağ değişince dinlenen adres PC'den silinmiş oluyor, bağlantı kurulamıyor, tray'in UI thread'i sonsuza dek bekliyordu. `deck.log` (2026-11-23 → 2026-12-22): 35 "IP değişti" kaydının 18'inde dinleyici bir daha açılmamış, 4'ünde sonraki satır "askıdaki tray sonlandırıldı".
- Canlı ölçüm: Claude çalışırken, PC başında kimse yokken tray 10,5–12,3 ms/s CPU harcıyordu. Ana neden 32 karakterden uzun plan adımının sonsuz kayan yazısı.
- İzin istemi beklerken başka bir ajanın araç olayı "bekliyor" durumunu ve telefon alarmını siliyordu.
- Sunucunun reddettiği (`invalid_grant`) Claude girişi her turda yeniden deneniyordu; yenileme yanıtı 15 s'de gelmezse aynı tek kullanımlık token ikinci sunucuya da gidiyordu.

## Karar
1. Dinleyici ve keşif soketi `CancelIoEx` ile uyandırılır. `stop` en çok 2 s bekler, sonra günlüğe yazıp bırakır.
2. Uzun adım iki tam tur kayar, sonra `…` ile kesik durur; adım değişince baştan başlar.
3. 5 dk klavye / fare girdisi yoksa yanıp sönme, dalga ve kayan yazı durur (simge taban renginde), zamanlayıcı 125 ms → 1 s. İlk girdiden sonra ≤ 1 s'de geri gelir.
4. Hook, olayı yollayan alt ajanın kimliğini (`agent_id`) iletir. İzin beklemesini yalnız açık aracı olan ajanın olayı, soruyu yalnız yanıtı ya da ana ajanın yeni aracı kapatır.
5. `invalid_grant` alan refresh token, kimlik dosyası değişene dek yeniden gönderilmez. Yenileme yanıtı 60 s beklenir; ikinci sunucuya yalnız bağlantı kurulamazsa ya da 404'te geçilir.
6. Terminaldeki oturumda org değişkeni yoksa hesap, `CLAUDE_CONFIG_DIR` klasör adından bulunur (`ai\accounts.txt`).
7. Claude Code'un yenileme kilidi okunmaz ve alınmaz (belgesiz; 2–2, kabul edilmedi).

## Sonuçlar
- Bağlantı kurmadan uyandırma testte: bloklu `accept` ve `recv_from` 2,7–4,2 ms'de döndü. Gerçek Wi-Fi kesintisiyle denenmedi.
- Balon karesi, yazı tipi ailesi bellekte tutulunca canlı hızda 1548 → 1140 µs (ortanca). Yeni tray'in toplam yükü canlı ölçülmedi.
- `agent_id`'nin araç başlangıcında geldiği `deck.log`'da görüldü; bitiş olayında geldiği yalnız Claude Code değişiklik notuna (2.1.69) dayanır. Gelmezse alt ajanın izni, ana ajanın sonraki olayına dek "bekliyor" kalır.
- Reddedilen aracın bitiş olayı yok: o ajanın kaydı en çok 32 girişlik listede kalır, sonraki olayı beklemeyi siler.
- ADR-0074 eki: `Interrupt`, Claude Code ≤ 2.1.331'de oturum açılışında uyarı penceresi açabilir; ≥ 2.1.335 önerilir.
