# Kod incelemesi ve OpenCode denemesi — 2026-12-22
Kapsam: `lowmon-svc` (`pipe`, `writer`, `retention`, `uac`), `lowmon-net` (`server`, `auth`), `lowmon-core` (`crypto`, `codec`); 8 dosya, ~4.150 satır. İncelenen kod: `4f8c6f1` (main `80c4b47` ile aynı içerik).
Yöntem: OpenCode ajanları salt okunur inceledi; Claude aynı dosyaları (testler hariç) okudu ve her bulguyu kodda ya da testle doğruladı.

## 1. Kod incelemesi
### Düzeltilenler (dal `fix/svc-log-durability`)
| # | Önem | Hata | Etki | Bulan | Kanıt |
|---|---|---|---|---|---|
| 1 | yüksek | `writer.rs` `flush`: disk yazması başarısız olunca mühürlü blok atılıyor, zincir ilerliyordu | Disk dolduktan sonra o günün kalan kayıtları okunamaz; servis yeniden açılınca dosya karantinaya gider | Claude | test düzeltmeden önce `Auth { block: 0 }`, sonra 120/120 örnek |
| 2 | orta | `writer.rs` `sample`: gün dönümünde dosya zaten varsa (yarım oluşturma, saat düzeltmesi) `create_new` her örnekte hata veriyordu | Servis yeniden başlayana kadar kayıt yok | Claude | test önce `AlreadyExists`, sonra 5/5 örnek |
| 3 | orta | `pipe.rs` `reply`: kuyruk doluyken yanıt `try_send` ile düşüyordu | İstemci yanıtı süresiz bekler | OpenCode (Super VL) | test önce kaldı, sonra 3/3 geçti |
| 4 | düşük | `retention.rs` `downsample`: özet diske inmeden ham dosya siliniyordu | Elektrik kesintisinde o gün kaybolabilir | Claude | `sync_all` eklendi; kesinti denenmedi |
| 5 | orta | `writer.rs` `sample`: uyku ya da duraklama UTC gün dönümünü (TSİ 03:00) aşınca `Gap` yazılmıyor, alarm süreleri sıfırlanmıyordu (eski A maddesi); gün dönümünde dolu disk de iz bırakmıyordu | Geceyi uykuda geçiren PC'de her gece boşluk görünmez, uyanınca yanlış alarm olabilir | Claude; önemi ikinci denetimde yükseltildi | iki test önce kaldı, sonra geçti |
| 6 | düşük | `writer.rs` `sample`: yazma hatası veren örnek tampona girmeden dönülüyordu | Disk doluyken dakikada 1 örnek kaybı | Claude (ikinci denetim) | test önce 237/240, sonra 240/240 |

Doğrulama: `cargo fmt --check` ve `clippy --workspace --all-targets -D warnings` temiz; `cargo test --workspace` 327 geçti, 0 kaldı, 6 yok sayıldı. Gerçek dolu diskle ve kurulu serviste denenmedi.

### Ayrı oturuma kalanlar (düzeltilmedi)
| # | Önem | Konu | Not |
|---|---|---|---|
| B | düşük | `retention.rs` `run`: tek dosyadaki G/Ç hatası (ör. kilitli dosya) turu keser, sıradaki dosyalar işlenmez | Hatayı say, devam et |
| C | düşük | `server.rs` `one_sample`: pipe okumasında zaman aşımı yok; yorumdaki "≤ 1 s" garanti değil | Servis takılırsa ağ thread'i de takılır |
| D | düşük | `server.rs` `serve`: `tokens.bin` bir an okunamazsa `unwrap_or_default` bütün istemcileri düşürür | Hata hâlinde listeye dokunma |
| E | düşük | `lowmon-core/fs.rs` `write_atomic` diske inmeyi beklemiyor (`state.bin`, `tokens.bin`) | Dakikada bir çağrılıyor, önce maliyetini ölç |

Bakılmadı: `lowmon-ui`, `lowmon-deck`, `lowmon-tray`, `lowmon-taskbar`, `lowmon-ai`, `lowmon-sensors`, `tools/`.

### Yanlış alarmlar (tekrar açılmasın)
- `pipe.rs` `ResetEvent` eksik: `ReadFile` / `WriteFile` olayı her çağrıda kendisi sıfırlar.
- `pipe.rs` `encode().len() - 4` taşması: `proto::encode` her zaman 4 baytlık uzunlukla başlar.
- `server.rs` `c.every` ile sıfıra bölme: `parse_rate` yalnız 1000 / 2000 / 5000 kabul eder.
- `server.rs` kapanan soketin `WSAPoll`'u düşürmesi: denendi, `POLLNVAL` döner, sunucu sürer.
- `pipe.rs` ACL'i istemciye pipe açma hakkı veriyor (ADR-0018 ile çelişki): denendi, istemci okuyup yazar ama ikinci sunucu ucu reddedilir (hata 5), koruma çalışıyor.

## 2. Ajanlar
| Model | Biten dosya | Süre | Bulgu | Gerçek ve yeni |
|---|---|---|---|---|
| Nemotron Super VL, düşünme açık | 4/8 | 146–410 sn (3 dosya 420 sn'de bitmedi, 1'i izin hatası) | 4 | 1 |
| Nemotron Super VL, düşünme kapalı | 1/1 (`writer.rs`) | 93 sn | 1 (kodda belgeli sınır) | 0 |
| Gemini 3 Flash | 1/4, sonra ücretsiz kota doldu | 70 sn | 2 (1 yanlış, 1 kodda belgeli) | 0 |
| Nemotron Lightning (yalnız yedek olarak) | 0/3 | 240–420 sn'de bitmedi | — | — |

- "Yüksek" önemli 3 bulgunun 3'ü de yanlış çıktı; güven etiketi işe yaramıyor.
- Super VL, Claude'un bulduğu 1, 2 ve 4 numaralı hataların hiçbirini görmedi: `writer.rs` ve `retention.rs` düşünme açıkken bitmedi, `writer.rs`'yi düşünme kapalıyken bitirdi ama 1 ve 2'yi kaçırdı.
- Claude dosyaları yine okuduğu için bu işte token tasarrufu olmadı.
- Raporlarının sonundaki saatler uydurma (19:35 civarı biten işte `09:47`, `14:15`).

**Sonuç:** kod incelemesi Claude'da kalmalı. Ajanlar özet, listeleme, çeviri ve ilk web taraması için uygun.

### Yapılan
- `opencode` becerisi (`ai-skill/opencode` `9f09360`): zaman aşımında zayıf modele geçmez; "dosya başına bir iş" ve inceleme sınırı yazıldı.

### Önerilen (karar kullanıcıda)
1. Super VL kullanan toplu iş ajanlarında düşünmeyi kapat (`chat_template_kwargs.enable_thinking: false`): bu denemede en az 4 kat hızlı, tek dosyada denendi.
2. Ajan rollerinden zaman damgası kuralını çıkar.
3. Gemini'yi yalnız kısa web araştırmasında kullan; büyük işlerin yedeği olmasın.
