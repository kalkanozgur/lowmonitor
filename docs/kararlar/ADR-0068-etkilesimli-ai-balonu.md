# ADR-0068 — Etkileşimli AI balonu: alt ajanlar, oturum paneli, hareket

- **Durum:** Kabul (2026-12-20; taslak aynı gün, açık sorular kullanıcıyla kapandı). Faz 0–1 uygulandı (PR #130: alt ajan verisi ve ayar); Faz 2 (oturum paneli) 2027-01-02'de eklendi, sondaki ek (aynı gün yerini ADR-0104'ün tek listesi aldı); Faz 3 (dönen nokta) yok
- **Bağlam:**
  1. Kullanıcı fikri (2026-12-20): balon yalnız oturumları değil ajanları, alt ajanları da göstersin; kullanıcı arkada ne olduğunu görsün; balon etkileşimli olsun, hareket etsin. ADR-0067 Faz 1 elle denendi ("bilgiler çok güzel"); `proje · +1 oturum` satırı yerine daha etkileşimli bir görünüm istendi.
  2. Bugün balon tek oturumu gösterir (öncelik: bekliyor > hata > çalışıyor > bitti), diğerleri `+N oturum` sayısıdır (ADR-0051). ADR-0067 ayrıntılı görünümü plan adımı ve son aracı ekler.
  3. Balon çalışırken fareyi alttaki pencereye geçirir (`WS_EX_TRANSPARENT`, ADR-0056); yalnız bekliyor / bitti / hatada tıklanır. AI bloğu penceresi (`Bar` blok penceresi) fareyi alır; balon görünürken bloğa sol tık o oturumu açar (ADR-0051).
  4. Elde olan veri: `PreToolUse` / `PostToolUse` `Agent` / `Task` araçları açıklamayla gelir (`detail`, ADR-0034 eki); `SubagentStop` olayı geliyor ama `parse_hook` yok sayıyor; Antigravity `invoke_subagent` yalnız `PostToolUse`'ta `Role` ile gelir (`PreToolUse` yalnız `ask_question` için kurulu, ADR-0066).
  5. Doğrulanmadı: hook yükünde `tool_use_id` (paralel alt ajanların başlangıç / bitişini eşlemek için), alt ajan içindeki araç çağrılarını ayıran bir alan (`agent_id` / `agent_type` gibi) ve `SubagentStart` benzeri bir olay var mı.
- **Karar:**
  1. **Faz 0, veri doğrulama (önce):** ADR-0067 `arg_keys` yöntemiyle `lowmon-hook`, `Agent` / `Task` `PreToolUse` / `PostToolUse` ve `SubagentStop` yüklerinin üst düzey alan **adlarını** (değer değil) yollar; tray her olay türünü süreç başına bir kez log'a yazar. Kullanıcı gerçek bir oturumda paralel alt ajan çalıştırır; çıktıya göre bağlam 5 kapanır, alan adları bu ADR'ye ek olarak yazılır. Tahminle kod yazılmaz.
  2. **Faz 1, alt ajan modeli + ayar grubu:** `Activity` oturum başına `agents: Vec<Agent { id, label, kind, since }>`. Başlangıç `PreToolUse` `Agent`/`Task` (etiket: açıklama, 80 karaktere kırpılı), bitiş aynı kimlikli `PostToolUse` / `PostToolUseFailure` (yoksa `SubagentStop`); kimlik alanı Faz 0'da seçilir. Tur sonu (`Stop`) açık kalanları kapatır; bayatlık ADR-0051 kuralıyla. Antigravity: yalnız "son alt ajan: Role" (süre bilinmez).
     - Ayrıntı düzeyi ayarla seçilir: `taskbar.toml` `[ai] bubble_agents = "list" | "steps" | "count"`, varsayılan `"list"`: (a) `list` ad + açıklama + süre ("Explore · API taraması · 0:42"); (b) `steps` ek olarak alt ajanın o anki aracı ("└ Explore · Grep…"; Faz 0 alt ajanı ayıran alan bulamazsa `list` gibi davranır); (c) `count` yalnız "2 alt ajan".
     - `lowmon-ui` Ayarlar'da ayrı **"AI balonu"** grubu: balon aç/kapa (`bubble`), ayrıntılı balon (`bubble_verbose`), alt ajan ayrıntısı (a / b / c seçici). Bugünkü iki anahtar "AI göstergesi" grubundan buraya taşınır.
  3. **Faz 2, oturum paneli (etkileşim):** AI bloğunun üstüne fareyle gelince (`TrackMouseEvent` / `WM_MOUSELEAVE`, blok penceresi; balon geçirgen kalır) balon yerine panel açılır. İçerik: açık oturumların hepsi (çalışan, bekleyen, hata) + en yeni 3 biten (soluk). Satır: durum simgesi, proje, durum metni, plan adımı `n/m`, geçen süre; altında girintili alt ajanlar (Faz 1 ayrıntı düzeyiyle). Sıra ADR-0051 önceliği. Satıra tık o oturumun penceresini öne getirir / `claude://code/continue` açar (ADR-0051 eki); bitti / hata satırına tık kaydı da kapatır. Fare çıkınca panel kapanır, balon geri gelir. Panel yalnız açıkken çizilir.
  4. **Faz 3, hareket:** çalışan oturum ve alt ajan satırının başında dönen nokta (`◜ ◝ ◞ ◟`), ADR-0067 `FRAME_MS` (250 ms) karesinde, yalnız çalışan varken ve panel / balon görünürken; bekliyor / hata / bitti sabit simge (`●` renkli, biten `○`). Bütçe: logo animasyonuyla aynı, en çok 4 çizim/sn; metin / kare değişmezse çizim yok. ADR-0067 CPU ölçümüne panel açık / kapalı satırı eklenir.
  5. **Gizlilik:** ADR-0066 / ADR-0067 kuralı sürer: komut metni, tam yol, araç çıktısı, alt ajan istemi (`prompt`) çıkmaz; yalnız açıklama (`description`), alt ajan türü ve rol.
- **Alternatifler:**
  - Balonda hep görünen mini satırlar: etkileşimsiz, balon uzar ve taskbar üstünü örter (kullanıcı paneli seçti).
  - Alt ajan transcript'lerini (`transcript_path`, alt ajan JSONL'leri) izlemek: dosya izleme / polling, 0-yoklama ilkesine aykırı; biçim kararsız.
  - Balonun kendisini fareye açmak (çalışırken de tıklanabilir): balon taskbar'ın üstünde pencereleri örter, çalışırken tıklamayı yutar (ADR-0056'nın tersi).
  - Ayrı bir "etkinlik" penceresi / `lowmon-ui` sekmesi: taskbar'dan uzak, bir tık fazla.
- **Varsayımlar (kullanıcı belirtmedi):** alt ajan ayrıntısı varsayılanı `list`; panel fareyle açılır, tıkla açma yok; "AI balonu" grubu Taskbar göstergeleri kategorisi içinde ayrı grup.
- **Sonuç:** Kullanıcı arka planda çalışan alt ajanları ve tüm oturumları taskbar'dan tek fare hareketiyle görür; ek bağımlılık ve ek token yok. Bağımlılık: ADR-0067 Faz 1 (ayrıntılı balon, kare zamanlaması; 2026-12-20 elle denendi, CPU ölçümü bekliyor). Uygulama sırası Faz 0 → 1 → 2 → 3.

## Faz 0 eki (2026-12-20) — `deck.log` canlı doğrulama
Kaynak: `%APPDATA%\LowMonitor\deck.log` (`2026-12-20 13:30`, `feat/ai-bubble-agents-probe` `b97e433`):
- **`PreToolUse:Agent`:** `session_id, transcript_path, cwd, scratchpad_dir, prompt_id, permission_mode, effort, model, context_window, hook_event_name, tool_name, tool_input, tool_use_id`
- **`PostToolUse:Agent`:** aynı alanlar + `tool_response, duration_ms`
- **Karar:** Paralel alt ajan eşlemesi **`tool_use_id`** ile yapılır; `PostToolUse:Agent` ayrıca `duration_ms` taşır.
- **`SubagentStop`:** Log'da görülmedi; `crates/lowmon-ai/src/hooks.rs` `EVENTS` listesinde `SubagentStop` yok.
- **Hâlâ doğrulanmadı:** Alt ajan içindeki normal araç çağrılarında (`Read`/`Grep`/`Bash`) `agent_id` / `agent_type` alanı var mı (mevcut prob yalnız `Agent`/`Task`/`SubagentStop` okuyor). Yoksa `bubble_agents = "steps"` Faz 1'de `list` gibi davranır.
- **Ek gözlem (ADR-0067 Faz 2, Antigravity):** `deck.log`'da `update_focus` ve `update_steps` tetikleniyor, ancak tüm bilinmeyen Antigravity araçlarında `arg_keys` `[]` döndü (`lowmon-hook` sabit `toolCall.args` arıyor). Kesin şema için `toolCall` üst düzey anahtar adı probu gerekecek.

## Faz 2 eki (2027-01-02): oturum paneli
- **Açılma:** fare AI bloğunda 200 ms durunca (`TME_HOVER`); üstünden geçmek açmaz. "AI balonu" ayarı kapalıysa ya da tam ekran uygulama varsa açılmaz.
- **Kapanma:** `WM_MOUSELEAVE` yerine 100 ms'lik imleç denetimi (yalnız panel açıkken): blokla panel arasındaki boşluk geçilebilsin diye 300 ms tanınır (konseyden sonra 400 ms). 5 dk girdi yoksa da kapanır. Tıktan sonra fare bloktan çıkmadan yeniden açılmaz.
- **Balonlar** panel açıkken gizlenir, içerik ve solma durumu korunur; bloğa tık panel yokmuş gibi davranır.
- **Satır sırası** açılışta ADR-0051 önceliğidir, panel açıkken değişmez (tam tıklanırken satır kaymasın); yeni oturum üste eklenir. Tık, sıra değil oturum numarası taşır.
- **Süre:** çalışırken turun başından, diğer durumlarda son durumdan beri. Oturum başına en çok 4 alt ajan satırı, kalanı `+N`. Claude dışı oturumda kaynak adı yazılır.

### Görünüm (UI/UX konseyi, 2027-01-02)
İki tur: Claude Opus 5.5, gpt-6.3-astra, Gemini Helium ve Hydrogen; OpenCode'dan 1. turda Nemotron, 2. turda DeepSeek yanıt verdi. Hüküm Claude Opus 5.6.
- **Zemin opak**, balonun şeffaflık ayarını izlemez: %55 opak zeminde beyaz pencere üstünde gri yazı 1,2:1'e düşüyordu. Yazı renkleri düz ve vurgulu satırda ≥ 4,5:1 (`panel_colors_are_readable`).
- **Durum şekille de ayrılır:** bekliyor ◆, hata ✕, çalışıyor ⬤, bitti ✓. Bekliyor / hata satırında solda 3 px şerit, başlık kalın; bitenlerin üstünde ince çizgi.
- **Satır** 28 px, alt ajan 22 px (DPI ile ölçekli); alt ajan proje sütununda girintili; vurgu oturum ve alt ajanlarını birlikte kapsar.
- **Tık önceden yazılır:** fare satırdayken süre yerine `Aç`, `Aç · kaldır`, `Kaldır` ya da `Pencere yok`.
- **Kalabalık:** en çok 10 oturum, kalanı `+N oturum` (öncelik sırasıyla kesilir, bekleyen en son düşer); 6'dan çok oturumda alt ajanlar yalnız sayı.
- **Reddedilen:** satır içi × düğmesi (küçük hedef; balona tık da açıp kapatıyor), kaydırma, akrilik, animasyon, emoji, hesap harfini kaldırma (ADR-0071 kullanıcı isteği).
