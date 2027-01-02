# ADR-0067 — AI balonu ayrıntılı (verbose) görünüm

- **Durum:** Kabul (2026-12-19; taslak aynı gün, açık sorular kullanıcıyla kapandı); Faz 1 uygulandı. Uzun adımın sürekli kayması ADR-0075 ile iki tura indi; görünümün ve ayarın yerini ADR-0104 aldı
- **Bağlam:**
  1. Etkinlik balonu (ADR-0066, `lowmon-ai/src/activity.rs`) `Label::Thinking` durumunda yalnız "Düşünüyor…" yazar; `detail` yalnız `Tool` / `ToolFailed` / `ApiError` etiketlerinde taşınır. Uzun turlarda (ör. Claude masaüstünde "Thinking 5m 9s") kullanıcı ajanın ne yaptığını görmüyor.
  2. Kullanıcı isteği (2026-12-19): ayrıntılı görünümde "Thinking" yerine animasyonlu, açıklayıcı yazı: ajan ne düşünüyor, ne kodluyor.
  3. Kısıt: hook'lar thinking metnini görmez. Yalnız araç adı/girdisi (`PreToolUse`), plan listesi araç çağrısı (`mcp__ccd_turn__update_plan` / `TodoWrite` girdisi) ve oturum transcript JSONL'i (`transcript_path`; thinking orada özetli ya da boş olabilir) erişilebilir.
  4. `update_plan` çağrılarının çoğu `{"advance": true}` ya da `{"done": [..], "start": N}`: adım metni taşımaz. `lowmon-hook` her çağrıda yeni süreçtir (durumsuz), metni bilemez.
  5. Balon taskbar'ın üstünde ayrı katmanlı penceredir (`Bar::place_bubble`); yüksekliği taskbar'la sınırlı değil, bugün 3 satır (proje / durum / ayrıntı).
  6. `taskbar.toml` `[ai] bubble` zaten bool (balon aç/kapa; `lowmon-ui`, `lowmon-deck::tomlw` yazar).
- **Karar:**
  1. **Plan adımı (Claude Code):** `lowmon-hook` yalnız `PreToolUse`'ta (`PostToolUse` `advance`'ı ikinci kez uygulamasın) plan aracını tanır: `mcp__ccd_turn__update_plan` (`items` → adım metinleri + `in_progress` sırası, `start: N`, `advance`) ve `TodoWrite` (`todos`). Tray'e iki alan gider: `plan` (adım metinleri dizisi; en çok 20 adım, adım başına ≤ 120 bayt ham, uzunu boş yer tutucu) ve `step` (`"N"` 1-tabanlı, `"0"` sürmekte olan yok, `"+"` sıradaki). `done` tek başına yok sayılır. Tray `HOOK_MAX` 2048 → 4096 bayt.
  2. **Durum makinesi (`Activity`):** oturum başına `plan`, `step`, `last` (son araç: "Edit · ui.rs"). `plan` gelince liste yenilenir; `step` sırayı kurar / ilerletir (liste dışı → yok). Plan turlar arasında korunur (devam turunda yalnız `advance` gelir), `SessionEnd` ile oturumla düşer. `last` plan aracı ve soru dışındaki her `PreToolUse`'ta yazılır, tur başında (`UserPromptSubmit`) silinir.
  3. **Görünüm (4 satır):** proje [· +N oturum] / durum (`Düşünüyor…`, `Bash…` …) / `Adım n/m · metin` / ayrıntı (araç sürerken bugünkü özet, düşünürken `son: Edit · ui.rs`). Boş satırlar atlanır. Compact görünüm değişmez.
  4. **Animasyon:** adım değişince daktilo (metin 4 karede, ~1 sn'de açılır); 32 karakterden uzun adım ardından 1 sn durup karakter karakter kayar (kayan yazı). Kare 250 ms (en çok 4 balon çizimi/sn, logo animasyonuyla aynı bütçe); ayrı zamanlayıcı yok, yalnız "çalışıyor"da kurulu `TIMER_BLINK` tikinde ilerler. Bekliyor / hata / bittide metin sabit ve `…` ile kesik. Kayarken balon genişliği daralmaz (sol kenar titremesin). Tüketim elle ölçülür, sonuç `docs/olcumler/`'e.
  5. **Solma:** verbose'ta "çalışıyor" balonu solmaz (adım görünür kalsın; çalışırken fare geçirgen, ADR-0056); compact'ta 10 sn kuralı (ADR-0051) sürer.
  6. **Ayar:** `[ai] bubble` bool kalır (tür değişimi eski dosyaları bozardı); yeni `[ai] bubble_verbose = false` (varsayılan bugünkü davranış). `lowmon-ui` Ayarlar ▸ Taskbar göstergeleri ▸ "AI etkinlik balonu" altında "Ayrıntılı balon" anahtarı.
  7. **Antigravity:** plan adımı karşılığı doğrulanmadı → Faz 2. Faz 1 veri toplar: `lowmon-hook` bilinen listede olmayan Antigravity araçlarında `toolCall.args` anahtar **adlarını** (değerleri değil; `[A-Za-z0-9_]`, ≤ 200 bayt) `arg_keys` olarak yollar; tray her yeni araç adını anahtarlarıyla süreç başına bir kez log'a yazar. Aday `task_boundary` (doğrulanmadı).
  8. **LowDeck:** kapsam dışı (kullanıcı 2026-12-19: LowDeck artık kullanılmıyor).
  9. **Gizlilik:** ADR-0066 kuralı sürer: komut metni, tam yol, araç çıktısı çıkmaz; plan adımı tray'de 80 karaktere kırpılır.
- **Alternatifler:**
  - Adımı hook'ta `detail`'e koymak (taslak): `advance` metin taşımadığı için çoğu adım değişiminde boş kalır.
  - `[ai] bubble = "compact" | "verbose"` (taslak): mevcut bool anahtarı ve onu yazan arayüzü bozar.
  - Transcript JSONL'den thinking özetini okumak: dosya izleme / polling gerektirir, biçimi kararsızdır, özet çoğu zaman boştur. Faz 2 adayı, ölçümle.
  - Model çıktısını değiştirmek (ajandan durum cümlesi yazmasını istemek): token harcar, 0-token ilkesine aykırı.
- **Sonuç:** Balon thinking süresinde de plan adımı ve son aracı gösterir; ek bağımlılık ve ek token yok. Çalışırken balon çizimi en çok 4/sn artar (ölçülecek). Bilinen sınır: Claude Code'un yeni görev araçları (`TaskCreate` / `TaskUpdate`) Faz 1'de okunmaz.
