# ADR-0067 — AI balonu ayrıntılı (verbose) görünüm

- **Durum:** Taslak (2026-12-19; fikir aşaması, kod yok; açık sorular kullanıcıyla kapanınca Kabul)
- **Bağlam:**
  1. Etkinlik balonu (ADR-0066, `lowmon-ai/src/activity.rs`) `Label::Thinking` durumunda yalnız "Düşünüyor…" yazar; `detail` yalnız `Tool` / `ToolFailed` / `ApiError` etiketlerinde taşınır. Uzun turlarda (ör. Claude masaüstünde "Thinking 5m 9s") kullanıcı ajanın ne yaptığını görmüyor.
  2. Kullanıcı isteği (2026-12-19): ayrıntılı görünümde "Thinking" yerine animasyonlu, açıklayıcı yazı: ajan ne düşünüyor, ne kodluyor.
  3. Kısıt: hook'lar thinking metnini görmez. Yalnız araç adı/girdisi (`PreToolUse`), plan listesi araç çağrısı (`mcp__ccd_turn__update_plan` / `TodoWrite` girdisi) ve oturum transcript JSONL'i (`transcript_path`; thinking orada özetli ya da boş olabilir) erişilebilir.
- **Öneri (karar değil):**
  1. **Plan adımı:** `lowmon-hook`, plan aracının `PreToolUse` girdisinden `in_progress` adımın metnini ve `n/m` sayacını `detail`'e koyar. `Label::Thinking` olaylarında son adım korunur, böylece balon "Düşünüyor…" yerine "Adım 2/5 · KnobHinge çözümlerini hesapla" gösterir.
  2. **Araç ayrıntısı:** mevcut `detail` (Bash açıklaması, dosya adı, desen) `Thinking` arasında silinmez; son araç soluk ikinci satır olarak kalır ("son: Edit ui.rs").
  3. **Animasyon:** uzun metin balonda kayar (marquee) ya da adım değişince yazılır gibi açılır; bütçe ADR-0066 ile aynı, en çok 4 çizim/sn, boştayken 0.
  4. **Ayar:** `taskbar.toml` `[ai] bubble = "compact" | "verbose"`, varsayılan `compact` (bugünkü davranış). `lowmon-ui` AI ayarlarına anahtar.
  5. **Gizlilik:** ADR-0066 kuralı sürer: komut metni ve tam yol çıkmaz; plan adımı metni `AI_TEXT_MAX`'a kırpılır.
- **Alternatifler:**
  - Transcript JSONL'den thinking özetini okumak: dosya izleme / polling gerektirir, biçimi kararsızdır, özet çoğu zaman boştur. Faz 2 adayı, ölçümle.
  - Model çıktısını değiştirmek (ajandan durum cümlesi yazmasını istemek): token harcar, 0-token ilkesine aykırı.
- **Açık sorular:**
  - Balon kaç satır olsun? İki satır taskbar yüksekliğine sığıyor mu?
  - Animasyon: kayan yazı mı, daktilo efekti mi?
  - Antigravity tarafında plan adımının karşılığı var mı (`hooks.json` payload'ı)?
  - LowDeck telefon etkinlik listesine (HANDOFF) aynı alan gitsin mi?
- **Sonuç:** Kabul edilirse balon thinking süresinde de bilgi taşır; ek bağımlılık ve ek token yoktur.
