# ADR-0051: Claude durum renkleri ve kalıcı balon
- Tarih: 2026-12-08
- Durum: Kabul (kullanıcı, 2026-12-08: soru kartları)
- İlgili: ADR-0034 (etkinlik balonu, hook'lar), ADR-0048 (balona tık), ADR-0045 (sağlayıcı simgesi)

## Bağlam
Taskbar AI bloğundaki Claude simgesi yalnız veri durumunu gösteriyordu (canlı / eski / giriş hatası). Balon "bitti"yi 5 s gösterip düşürüyor, "bekliyor" dışındakiler 10 s'de soluyordu; tık yalnız "bekliyor"da çalışıyordu. Hata durumu yoktu. Kullanıcı Claude oturumunun durumunu simge renginden okumak, bitince balonun görene kadar kalmasını ve her durumda balona tıklayınca o oturuma gitmeyi istedi.

## Karar
1. **Durumlar ve öncelik** (`activity::Kind`, birden çok oturumda gösterilen): **Bekliyor > Hata > İşlemde > Bitti**; eşitlikte en yeni olay.

   | Durum | Tetik | Claude simgesi | Balon |
   |---|---|---|---|
   | İşlemde | `UserPromptSubmit`, `PreToolUse`, `PostToolUse` | Sarı `#FFB74D` ↔ metin rengi, yumuşak geçiş, 2 s tur | 10 s sonra solar (değişmedi) |
   | Bekliyor | `Notification`, `PreToolUse(AskUserQuestion)` | Turuncu `#F0A030` | Solmaz |
   | Hata | `StopFailure` (API hatası), `PostToolUseFailure` (araç hatası; `is_interrupt` hariç) | Kırmızı `#E5484D` | Solmaz |
   | Bitti | `Stop` | Yeşil (koyu tema `#66BB6A`, açık tema `#2E7D32`) | Solmaz; yazı soluk, kenar yeşil (2 px) |

   Etkinlik yokken simge eski kuralla boyanır (canlı / eski / giriş hatası, issue #101).
2. **Kalıcılık:** "Bitti" ve "Hata" süreyle düşmez (`DONE_SEC` kalkar); o oturumun sonraki olayı, `SessionEnd` ya da balona tık kaldırır. "İşlemde" 10 dk, "Bekliyor" 60 dk bayatlık süresi aynı.
3. **Balona tık, her durumda:** gösterilen oturumun penceresi öne gelir; "Bitti" / "Hata" ise kayıt da silinir (sıradaki oturum görünür). Pencere bilinmiyorsa balon fareyi geçirir.
4. **Pencere tutamacı:** `lowmon-hook` `hwnd`'yi bekleme olaylarına ek olarak `UserPromptSubmit`, `Stop`, `StopFailure`'da da gönderir (her turun başı ve sonu). Araç olaylarında göndermez: süreç ağacı taraması araç başına tekrarlanmasın. Tray oturum başına son tutamacı saklar.
5. **Hata ayrıntısı:** `StopFailure` `error` türü (`rate_limit`, `authentication_failed` …) yalnız `[a-z_]` ve ≤ 32 karakterse balona gider. `PostToolUseFailure`'ın `error` metni (komut çıktısı, sır içerebilir) okunmaz; balonda araç adı + güvenli özet (ADR-0034 eki).
6. **Hook güncellemesi:** olay listesine `StopFailure`, `PostToolUseFailure` eklenir. Tray açılışta `settings.json`'da bizim hook'lar varsa ama olay listesi eskiyse yalnız kendi girdilerini yeniden yazar (kullanıcı kurmamışsa dokunmaz).
7. **Yanıp sönme:** yalnız gösterilen durum "İşlemde" ve Claude bloğu görünürken 66 ms'lik zamanlayıcı; renk `sin²` ile zaman tabanlı karışır (zamanlayıcı kayması rengi bozmaz) ve 5 kademeye yuvarlanır (metin rengi, ¼, ½, ¾, sarı). Kademe değişmeyen tikte çizim atlanır: 2 s'lik tur başına 8 çizim (≈ 4/s) (ölçüm: kademesiz 15 kare/s ~+3,9 ms/s).

8. **Masaüstü oturumu (kullanıcı, 2026-12-08):** Claude masaüstü Claude Code sürecine `CLAUDE_CODE_HOST_SESSION_ID=local_…` verir; uygulama `claude://code/continue?session=local_…` derin bağlantısını işler (paketteki yönlendirici, doğrulama `^local_[A-Za-z0-9-]{1,64}$`). `lowmon-hook` bu değeri biçime uyarsa pencere olaylarında `host` alanıyla yollar; tray biçimi yeniden denetler, balona tıkta pencereyi öne getirip bağlantıyı `ShellExecuteW` ile açar. Terminal / VS Code oturumlarında değişken yok → yalnız pencere. Belgelenmemiş iç yol: değişirse yalnız pencere öne gelir.

## Sonuç
- (+) Claude'un durumu balon kapalıyken de simgeden okunur; biten / hata veren oturum kaçmaz.
- (−) "İşlemde" sürerken tray saniyede ~8 kez blok çizer: CPU ölçümü `docs/olcumler/` (spek §1 bütçesi).
- (−) Tray, kullanıcı daha önce kurduysa `~/.claude/settings.json`'daki kendi girdilerini kendiliğinden günceller.
- (−) Sarı / turuncu açık temada düşük kontrastlı (mevcut paletle aynı sınır).
