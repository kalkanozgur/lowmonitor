# HANDOFF — LowMonitor
**Güncelleme:** 2026-12-20 · **Güncelleyen:** Antigravity (Gemini Helium) + Hermes Agent · **Kaynak durumu:** dal `agy/workspace` (`main` `5ec436b` üstü; spek güncellemesi + ADR-0068 Faz 0 eki + Aşama A probu + Faz 1)

## Devir (2026-12-23) — tanılama raporu girişsiz (dal `feat/diag-send`, ADR-0076)
**Durum:** bitti; uçtan uca denendi (gerçek rapor gizli `lowmonitor-reports` deposuna issue olarak düştü).
- Çalışan tray `target\r8\release`'ten (IP ve Claude hesap kimliği maskeli, issue taslağı yok). Claude hook'ları hâlâ `target\r6`'ya bakıyor.
- v1.7.0 çıktıktan sonra (kullanıcı): kurulum, ardından tray menüsünden Claude hook'larını yeniden kur; ondan önce `target\r6` silinmez.
- GitHub anahtarının süresi dolunca gönderim `HTTP 502` verir: `infra/diag-worker/README.md` > Bakım. `preview_urls = false` canlıya sonraki `wrangler deploy` ile geçer.

## Devir (2026-12-22) — performans serileri (dal `claude/sharp-goodall-7bfa3e`)
**Durum:** üç seri bitti (ADR-0072), PR #135 birleşti. Canlı 12,94 → ~3,0 ms/s, sonra ana thread 3,2 → 2,2. 334 test geçti. Yeni tray bu worktree'nin `target\r4\release`'inden çalışıyor. Büyük dosyalar (`tray/ai.rs`, `tray/main.rs`, `ui/main.rs`, `deck/lib.rs`, `taskbar/bar.rs`) alt modüllere bölündü.
- 4. seri (hata avı, dal `perf/round-4`, ADR-0073): 22 düzeltme, 342 test. Servis düzeltmeleri **kurulumla gelir** (kurulu servis eski). Yeni tray `target\r5\release`'ten çalışıyor.
- 5. seri (dal `perf/round-5`, ADR-0074): 19 düzeltme, 348 test. Hook artık kabuk açmıyor (araç çağrısı başına ~70 ms CPU).
- 6. seri (dal `perf/round-6`, ADR-0075): 19 düzeltme, 354 test. Ağ değişince tray donması giderildi (gerçek Wi-Fi kesintisiyle denenmedi); boşta animasyon durur. Yeni tray `target\r6\release`'ten 2026-12-23 08:33'te başlatıldı: eski tray o anda ağ değişimi yüzünden donmuştu. Yük uzun adım kayarken 7,5, durunca ~3,2 ms/s. **Claude hook'ları bu klasöre bakıyor**; worktree silinmeden yeni sürüm kurulup menüden hook'lar yeniden kurulmalı.
- Elle denenecek: tray sağ tık menüsü (artık kuyruktan açılır), arayüzden port değiştirme, kurulum sihirbazını iptal, USB belleği "Güvenle kaldır" (servis disk tutamacını açık tutuyor olabilir; doğrulanmadı).
- Sonra: elle deneme (explorer yeniden başlatma, Başlat menüsü, taskbar gizleme, tam ekran, iki monitör); `lowvolume` 0.1.2 fare kancası: fiziksel tekerlek, ikinci monitör, gizlenen taskbar. Ölçümde `TotalProcessorTime` değil `QueryProcessCycleTime`.

## Devir (2026-12-20) — AI balonu: ADR-0068 Faz 1 + `update_focus` tamam
**Durum:** `docs/spesifikasyon.md` `v1.6.1` + aktif worktree'lerle hizalandı (`ded2d70`). Aşama A probu (`b986fe5`) canlı `deck.log`'da `toolCall.args` (`update_focus [focus]`, `manage_task`, `schedule`) ve `tool_use_id` doğruladı. ADR-0068 Faz 1 (`tool_use_id`, `Agent` modeli, `Ai.bubble_agents`, `lowmon-ui` "AI balonu" grubu, Antigravity `update_focus` detayı) yazıldı; fmt / clippy 0 uyarı / 137 test geçti (`lowmon-ai` 75, `lowmon-hook` 20, `lowmon-taskbar` 8, `lowmon-ui` 34).

## Devir (2026-12-22) — kod incelemesi (dal `fix/svc-log-durability`)
**Durum:** servis kayıt/pipe hatalarından 6'sı düzeltildi, testler geçti.
- Sonra: `docs/referans/2026-12-22-kod-incelemesi.md` "Ayrı oturuma kalanlar" B–E; bakılmayan crate'ler aynı dosyada.

## Devir (2026-12-20) — widget-sync (dal `feat/widget-sync`)
**Durum:** `scripts/widget-sync/widget_sync.py` tüm `E:\Documents\Projects` HANDOFF'larının açık maddelerini (proje başına ≤ 3) Todoist `HANDOFF` projesine yazar (repo başına bir görev); Claude Android widget'ı Todoist'i connector'dan okur → Claude tokenı yok. Görev Zamanlayıcı `LowMonitor widget-sync` (30 dk) + global hook (`PostToolUse` HANDOFF.md düzenlemesi, `SessionEnd`).
- Hook ve görev betiği ana checkout yolundan çağırır: dal merge edilmeden ana checkout başka dala geçerse betik bulunamaz (hook sessiz, görev hata).
- Açık: widget telefonda yapılmadı (Claude Android'de android-widget-builder: "Todoist görevlerim + HANDOFF projesi"); `lowmonitor-msix-fix` kopya klasörü listede (atlansın mı?).
- Sonra: exe'ye geçiş (PyInstaller vb., kullanıcı onayı).
- Kullanıcının PC'sinde dev tray (`target\release\lowmon-tray.exe`) çalışıyor; Claude Code hook'ları `target\release\lowmon-hook.exe`'ye kurulu; `taskbar.toml`'da `bubble_verbose = true`.
- Gemini CLI kapsam dışı; kullanıcı Antigravity CLI (`agy`) kullanıyor. LowDeck (telefon) kullanılmıyor (2026-12-19).

**Açık sorun**
- ADR-0067 CPU ölçümü (ayrıntılı açık / kapalı, ms/s) yapılmadı.
- `TaskCreate` / `TaskUpdate` plan araçları okunmuyor (yalnız `update_plan`, `TodoWrite`).
- Kurulu v1.6.1'e dönüşte `taskbar.toml`'dan `bubble_verbose` silinmeli (`deny_unknown_fields` → taskbar ayarları varsayılana döner); hook'lar kurulu tray menüsünden yeniden kurulmalı.
- v1.6.1'den kalan: `agy usage` zaman aşımında yetim `language_server` (gözlenmedi); Antigravity kapanınca Gemini havuzu yer tutucuya dönüyor.
- Takip edilmeyen yerel dosyalar (`claude-thinking.md`, `lowmonitor_full.txt`, `graphify-out/`, `research/`, `docs/referans/ai_studio_code.md`, `docs/olcumler/2026-11-*.csv`, `scripts/soak.csv`) commit'e girmemeli (`git add -A` yok).

**Açık sorular**

**Sıradaki 3 adım**
1. ADR-0068 Faz 0: hook `Agent` / `Task` / `SubagentStop` yüklerinin alan adlarını yollar, tray log'a yazar; kullanıcı paralel alt ajanlı bir oturum çalıştırır; kimlik alanı ADR-0068'e ek olarak yazılır
2. ADR-0068 Faz 1 → 2 → 3: alt ajan modeli + `bubble_agents` + Ayarlar "AI balonu" grubu → oturum paneli → dönen nokta
3. ADR-0067 CPU ölçümü (`docs/olcumler/`); v1.6.1 açıkları (agy canlı doğrulama, Gemini havuzu "eski" işareti, Codex logo maskesi, PawnIO doğrulaması)

**Orchestrator için kurallar (özet; tam metin `CLAUDE.md` + `CLAUDE-RULES.md`)**
- Dal → PR → squash merge; main'e doğrudan push yok (pre-push hook). PR'lar otomatik merge (`--auto --squash`, zorunlu CI: `check` + `deny`; 2026-12-20).
- Push öncesi `cargo fmt --check` + `cargo clippy --workspace --all-targets -- -D warnings` + `cargo test --workspace`.
- Spekten sapma → önce ADR (`docs/kararlar/ADR-XXXX-<konu>.md`, son: ADR-0068), sonra spek; her anlamlı değişiklikte devlog + CHANGELOG; README EN/TR birlikte.
- Yasak: tokio/async runtime, PDH (istisna ADR-0033), WMI, .NET, WebView. Yeni bağımlılık → boyut + gerekçe + onay.
- Satır sonu: depo CRLF (`* text=auto`); LF yazılan dosyalar git'te uyarı verir, içerik değişmez.
- UAC / kurulum adımından önce kullanıcıya haber; kurucu `explorer.exe` ile açılır, pencereye ajan tıklamaz.

## Durum
v1.4.1 kurulu. **v1.4.2** (bu PR; yama sürümü, günlük otomatik denetim duyurmaz): Codex okuyucusu (yerel `rollout-*.jsonl`, ADR-0047), `col_gap_px` 4, code review düzeltmeleri (#99). Gemini (Antigravity) yok: yerel RPC CSRF belirteci istiyor, belirteç komut satırında değil (`--read_host_bridge_token_from_stdin`); belirteci başka sürecin stdin'inden / belleğinden çıkarmak reddedildi. Rust workspace: svc, tray, ui, net, deck, taskbar, ai, sensors, core, proto + lwm-dump, lowmon-hook; Inno Setup kurucusu (ADR-0038).

## Sırada (2026-12-13)
**v1.6.0** (PR #116 @poyrazwq579 + release PR, tag `v1.6.0`, ADR-0061): ACPI termal bölgesi olmayan AMD Zen (17h–1Ah) kartlarda PawnIO kuruluysa servis Tctl'yi okur, tray `Global\LowMonitorCpuTemp`'ten alır; okuma yalnız tray `Global\LowMonitorCpuTempReq` olayını kurunca. Son hâli kurulu serviste denenmedi.
- Açık: PawnIO aygıt iznini (`NT SERVICE\LowMonitor` SID'i) kurucu / `lowmon-svc install` vermiyor (ADR-0061 madde 3); izin sonradan verilirse servis yeniden başlatılmalı. IOCTL maliyeti ölçülmedi. ADR-0061 durumu hâlâ "Önerildi".
**v1.5.0 yayında** (PR #112 → `f5167ee`, tag `v1.5.0`): tüm Claude hesapları (isteğe bağlı, hesap başına blok + harf rozeti, balon çalışan hesabın bloğunda), AI sekmesi → Claude (hesap seçici, yeniden adlandırma `[account_names]`), Canlı'da token tüketimi + limit tahmini. Kullanıcının PC'sinde dev build (`target\release`) çalışıyor; kuruluma dönüş: tray ▸ Çıkış, Başlat ▸ LowMonitor.
- Açık: bu makinede hook `org` alanı hep boş geldi → bütün oturumlar varsayılan hesaba sayılıyor; iş hesabı oturumunda balonun `w` bloğuna geçtiği denenmedi.
**v1.5.1** (PR #115, tag `v1.5.1`, ADR-0060): aynı hesabın girişleri tek blok, hesap blokları kendi oturumlarıyla aynı anda yanıp söner, ek masaüstü profilindeki (`%APPDATA%\Claude-*`) oturumun balonu `claude-desktop.exe --user-data-dir` ile o profilde açılır, org'suz hook olayı bilinen org'la dolar, bitti / hata balonu tıklanana dek kalır. Elle: kullanıcı dev build ile 2 blok + eş zamanlı yanma + balon tıkı (iş profili, elle komutla) doğruladı; tray'den ek profil bağlantısı ve kalıcı balon kurulu sürümde denenecek.
- Antigravity yerel RPC kotası (ADR-0064, PR #122) + `agy usage` yedek kaynağı (ADR-0065, PR #123); ayrıntı: en üstteki "Devir" bölümü.

**v1.4.5 yayında** (PR #110 → `b8185c2`, GitHub derlemesi hatasız, setup SHA-256 doğrulandı). Kullanıcının PC'sinde `1.4.5-test` kurulu (uygulama kodu aynı).
1. Kullanıcı yayındaki setup'ı kurar ve sonucu yazar: güncellemede telefon / Claude işaretli gelmeli, tray menüsünde "kurulu değil" olmamalı, Spotify başlığından hepsini kapatma, i düğmesi, güncelleme iletisi öne gelmeli, balona tıklama, açık tema + uyku. Sıfırdan kurulum: arkadaşın PC'si (telefon işaretsiz → Telefon bölümü gri). Geri dönüş: v1.4.4 setup; düzeltme v1.4.6
2. Tray CPU artışı (2026-12-15'ten sonra; haftalık kullanım limiti dolmak üzereydi): 7,0 ms/s ölçüldü, spek kaydı ~1,7. Önce Claude boştayken ve arayüz kapalıyken ölç; olası neden çalışma animasyonu (≈ 4 çizim/s), doğrulanmadı. [Ölçüm](docs/olcumler/2026-12-13_v1.4.5-sistem-yuku.md)
3. Bellek: tray 13,4 MB (kayıt ~9,3), arayüz 12,1–12,5 MB (kayıt ~7, yeni açılmış pencere). Yeni açılışla karşılaştır; yavaş sızıntı için 24 saatlik ölçüm

Dokunma: `v1.4.5` etiketi ve yayın dosyaları; kabul edilmiş ADR'ler (değişiklik = yeni ADR).

Repo dışı: `E:\Documents\Claude\Tools\usage_summary.py` aynı isteği araya araç sonucu girince iki kez sayıyor (bu oturumda 165 yerine ~116 istek, ~%40 fazla); istekleri `message.id` ile tekilleştir. Düzeltilmedi.

## Son yapılanlar (2026-12-13) — ADR-0056, dal `feat/ui-redesign`
- Takılı `firewall` alarmı: servis istem PID'lerini her tick'te denetler; elle kapatma (✕ / Olaylar ▸ Kapat / tray ▸ Bildirimler, komut 80). Servis düzeltmesi kurulumla gelir
- Balon bekliyor / bitti / hata'da tıklanabilir; kart ve kutucuklarda sıcaklık; `Ctrl+1…6` / `Ctrl+F` / `Esc`; `ui-state.txt`; Canlı kartı → Geçmiş'te büyük grafik
- fmt / clippy temiz, 271 test geçti, 4 yok sayıldı. Gece ekranda denenmedi; kullanıcı 2026-12-13 sabah `1.5.0-test` ile denedi, geri bildirim aşağıda. O parti: balon tıklaması, alarm kapatma, sıcaklıklar, kısayollar, pencere hatırlama, kart → Geçmiş, servis düzeltmesi
- Geri bildirim düzeltmeleri (ekranda denenmedi): Geçmiş 6–10 sa aralığında parçalanan çizgi (kova < 1 dk), en geniş 30 gün; ADR-0057 sonlandırma düğmeleri; tray iletileri en üstte
- Canlı: 5 kart, sıcaklık kartlarda, ortak imleç, açılışta 5 dk dolgu (`live_fill`); menü 140 px, "Bağlı" yazısı yok; Canlı örneği tüm yuvaların çizgisini siliyordu (Geçmiş kartı büyüyünce boşalma) düzeltildi. Geçmiş'teki sıcaklık kartı da kalktı
- Süreçler'de titreyen / tıklanamayan düğmeler: satır içeriği `TouchArea`'nın kardeşiydi, fare düğmeye geçince satır hover'ı düşüp düğme kayboluyordu → içerik `TouchArea`'nın çocuğu
- Pencere açmadan arayüz testi: `Headless` (`lowmon-ui/src/main.rs`), gerçek fare olayları; `LOWMON_SHOTS=<klasör> cargo test -p lowmon-ui` ekran görüntüsü (PPM) yazar
- Test kurulumu: `target\setup\LowMonitor-Setup-1.4.5-test.exe` (imzasız)
- `cargo test`, `lowmon_deck` test exe'si yeni adla derlenince güvenlik duvarı izni penceresi açtırabiliyor (kod değişince yeni exe adı = yeni kural)

## Önceki (2026-12-12) — ADR-0054 / ADR-0055
- PC arayüzü yeniden: Fluent çerçeve, tiny-skia grafik; Canlı, Olaylar, Geçmiş (zoom/pan, ortak imleç), Süreçler (gruplu tablo, ayrıntı), AI (token harcaması: bugün / hafta / hız, model başına yığılmış sütun; önbellek v3)
- Tray: `WM_APP+13` komut, `WM_APP+14` durum dosyası (`%LOCALAPPDATA%\LowMonitor\tray-status.txt`), ID'ler `lowmon_core::tray`
- Ayarlar sayfası bağlandı (2026-12-13), menülerde tekerlekle gezinme; ekranda doğrulandı. Denenmedi: Kaydet, hook / sessionKey / firewall / güncelleme düğmeleri, yönetici kopyası, açık tema
- Ölçüm: CPU v1.4.4 ile aynı (medyan 2,34 ms/s), private ~7 MiB (eski ~5,4), exe 11,1 MB (`docs/olcumler/2026-12-13_lowmon-ui-yeniden-yapim.md`)

## Önceki (2026-12-12) — ADR-0053
- Uyku / çözünürlük değişiminde explorer kilitlenmesi (`AppHangXProcB1`, P6 = lowmon-tray) ve tray çökmesi (0xc0000409, `RefCell` yeniden girişi): gönderilmiş mesajlar kuyruğa, `Bar::pause` + `WM_POWERBROADCAST`, `WS_EX_NOPARENTNOTIFY`, panik → `deck.log`
- Askıdaki tray devri (`lowmon-tray/src/single.rs`), başlatıcı: tray yok / askıda → yalnız tray, sağlıklı → arayüz
- Balon hep tıklama geçirgen, ~%55 opak, bitti/hata 30 s solma; oturuma git = balon görünürken AI bloğuna tık
- Göstergeler ▸ Sistem göstergesi hücreleri (`[sys] show_*`) + Boyut (`font_pt` 8 / 9 / 10,5 / 12)
- fmt / clippy / test temiz (256 geçti, 4 yok sayıldı). Elle test geçti (kullanıcı, 2026-12-12 21:29): uyku → uyanış, CS2 çözünürlük değişimi, menüden hücre / boyut, balonun arkasına tık, Başlat kısayolu. Askıdaki tray devri canlı denenmedi

## Önceki (2026-12-08) — ADR-0050, ADR-0051, ADR-0052
- ADR-0052 (PR, test sürüyor): AI göstergesi aktif Claude hesabı; tek hesaplı kurulum `session.bin` / OAuth ile eskisi gibi. Bitti balonu yazısı beyaz
- #104 uygulama simgesi (rc.exe ile exe kaynağı); #106 Claude durum renkleri: logo işlemde sarı↔beyaz (2 s), bekliyor turuncu, hata kırmızı (`StopFailure`, `PostToolUseFailure`), bitti yeşil; bitti/hata balonu tıklanana dek kalır, bitti balonu yeşil kenarlı; balona tık oturum penceresi + Claude masaüstünde `claude://code/continue?session=local_…`. Elle test geçti; boşta CPU A/B: dal 2,60 / main 2,52 ms/s (`docs/olcumler/2026-12-08_claude-durum-renkleri-cpu.md`)

## Önceki (2026-12-08) — issue #101, ADR-0048
- Dal `fix/issue-101` (main'den, main origin'in 2 commit önünde: CLAUDE-RULES docs). AI giriş hatası tooltip `⚠` + turuncu simge + `claude` ipucu; hook kurulumunda deneme balonu; `[ai] bubble_pt`; bekleyen balona tık → oturum penceresi (`lowmon-hook` `hwnd` alanı); ACPI yoksa HWiNFO paylaşılan belleğinden CPU °C; `build.rs` manifest yolu çalışma anında
- fmt / clippy / `cargo test --workspace` temiz (244 geçti, 4 yok sayıldı). Balon tıklaması Claude masaüstünde elle doğrulandı (2026-12-08). **Elle test edilmedi:** deneme balonu, tooltip; HWiNFO yolu bu makinede denenemez (ACPI var, HWiNFO yok)

## Önceki (2026-12-01)
- ADR-0047 kabul + Codex okuyucusu (`lowmon-ai/src/codex.rs`, pencere süresine göre S/W; gerçek ücretsiz plan dosyasında `W %1`), Antigravity canlı denemesi (CSRF engeli), `col_gap_px`, code review düzeltmeleri (#99)

## Açık sorun / blokaj
- **İki Claude hesabı (ADR-0052, v1.4.4):** ikinci hesap ek Claude Code girişiyle (`%USERPROFILE%\.claude-work`, `CLAUDE_CONFIG_DIR` ile `/login`); claude.ai sessionKey yolu Cloudflare challenge yüzünden kullanılamaz. Elle test 2026-12-08 19:26: `.claude` → 006147e8 (kişisel), `.claude-work` → 5f5115f2 (iş), gösterge S 1% / W 12%, aktif hesap `account.txt` ile yeniden açılışta korunuyor
- CLI açıkken süresi dolan OAuth token'ı yenilenmez (`token expired`) — ayrı konu
- Tray boşta CPU main'de de ~2,5 ms/s (spek kaydı ~1,7): ayrı inceleme
- ~~Gemini veri kaynağı~~ → çözüldü (ADR-0064 hub + yerel RPC, ADR-0065 `agy usage`). Codex / Gemini logo maskeleri (`crates/lowmon-taskbar/src/*.a8`) yok → baş harf çizilir
- Codex ücretli plan (5 sa / 7 g) çıktısı görülmedi; ücretsiz planda 30 günlük pencere `W`'de
- svc Private Bytes (#92 ETW tamponları) kurulu build'le ölçülmedi; bütçe 3 MB (önceki koşu aştı)
- Servis `state.bin` atomik yazımı kurulu servis ACL'iyle denenmedi (açılamazsa düz yazıma düşer)
- Açık tema canlı kontrolü (simge, balon, S/W) yok
- GitHub'dan güncelleme yolunun gerçek release ile denenmesi bekliyor
- Task Scheduler "LowMonitor soak" görevi hâlâ kayıtlı ve silinen worktree'deki `soak.ps1`'i arıyor → yönetici PowerShell'den sil (`Unregister-ScheduledTask -TaskName 'LowMonitor soak' -Confirm:$false`)
- v1.3.0 soak CSV'leri (`docs/olcumler/2026-11-24_v1.3.0-soak.csv`, `…-local-soak.csv`) ana checkout'ta takip edilmeyen dosya; kabul raporu yazılmadı (soak 6,7 sa'te bitti, svc Private Bytes bütçeyi aştı → #92 sonrası yeni ölçüm gerekir)
- Ana checkout'ta yerel `main` eski olabilir; `git pull`

## Yapılacaklar
> Bilgisayardan o an yapılabilecek proje işleri. Kullanıcının sonra yapacağı işler → Todoist (`todoist-add`). Proje kökünde `TODO.md` yok.

- [~] **AI balonu (kullanıcı, 2026-12-19, dal `feat/ai-bubble-verbose`):** ADR-0067 Faz 1 (ayrıntılı balon) ✅ ekranda denendi, CPU ölçümü bekliyor; ADR-0068 (alt ajanlar, oturum paneli, dönen nokta, "AI balonu" ayar grubu) Kabul, Faz 0'dan başlanacak.
- [ ] **Sonraki sürüm (kullanıcı, 2026-11-19): tek exe kurulum.** `install.ps1` + elle build yerine tek kurulum exe'si (GitHub Release'e eklenir): (aşağıdaki v1.1.0 maddesine göre tek setup exe yapıldı — doğrulanmadı)
  - Modül listesi, her biri kısa açıklamalı ve **varsayılan seçili**: servis (`lowmon-svc`), arayüz (`lowmon-ui`), LAN API (`lowmon-net`), Claude Code hook (`lowmon-hook`), `lwm-dump`, telefon firewall kuralı (TCP deck + UDP 47811)
  - **Tray + taskbar zorunlu** (seçimden çıkarılamaz, gri işaretli)
  - Mevcut `install.ps1` davranışı korunur: süreçleri kapat, `Program Files\LowMonitor`'a kopyala, servis kur/başlat, firewall, tray autostart, eski LowDeck / ai-usage-bar izleri, `%ProgramData%` verisi korunur
  - Açık kararlar (ADR gerekir): araç (Inno Setup / WiX / kendi Rust kurucusu), UAC tek sefer, kaldırma (uninstall) ve güncelleme yolu, MSIX AppData sanallaştırma tuzağı (HKCU yazmaları yükseltilmemiş bağlamda)
- [~] **v1.1.0 (2026-11-20):** tek setup exe ✅ (Inno Setup, ADR-0038, `installer/lowmonitor.iss`, release CI). Kalan: tag + release, temiz kurulum + doğrulama (bileşen sayfası, kaldırma, yeniden kurulum)
- [ ] **Ayrı oturum (kullanıcı, 2026-11-20): LowDeck telefonda Claude etkinlik listesi** (proje · araç / ayrıntı). LowDeck proto: `TOPIC_ACTIVITY = 32`, `S2C::Activity(Vec<ActivityItem>)` enum sonuna (`ActivityItem { project, kind, tool, detail, at }`, ≤ `AI_TEXT_MAX`), `PROTO_VERSION` 4 kalır; telefon AI sayfasında liste; LM: rev güncelle, `Hub::set_activity` (`set_ai` kalıbı), tray `activity_changed` sonrası yayın. Kullanıcı telefon uygulamasında başka değişiklikler de yapacak
- [ ] **Sonra (kullanıcı, 2026-11-20): Home Assistant olay bildirimi.** Opsiyonel modül, feature flag ile kapalı başlar; kapalıyken idle tüketim değişmez, çekirdek logger tüketimi artmaz. Kod yazmadan önce plan + dosya listesi + onay; yeni bağımlılık gerekçeli.
  - Kapsam: (1) UAC istemi algılama: ETW `Microsoft-Windows-Kernel-Process`, `consent.exe` başla/bitir (polling yok); (2) eşik alarmları CPU/RAM/disk/sıcaklık, config'ten, debounce/cooldown; (3) çıkış: HA webhook HTTP POST `http://<HA_IP>:8123/api/webhook/<id>` (URL config'te), JSON `{event, ts, detail}`, bağlantı yalnız olay anında. MQTT sonra.
  - Kapsam dışı: telefon istemcisi, GPU. (Firewall dialog algılama yapıldı: ADR-0037 eki.)
  - Ön analiz (2026-11-20): eşik + debounce/cooldown **zaten var** (servis `lowmon-core` `AlarmRule`, ADR-0028; sıcaklık tray `lowmon-tray/src/sys.rs` `temp_edges`) → yeni motor değil, mevcut olay akışına (`Hub::push_event`) webhook çıkışı. HTTP istemcisi **zaten var** (`lowmon-ai` WinHTTP, `crates/lowmon-ai/src/win.rs`) → yeni bağımlılık yok; en doğal yer tray (servisin LocalService ağ yetkisine dokunulmaz).
  - Açık kararlar (ADR): ETW gerçek zamanlı oturumu yönetici / "Performance Log Users" ister — servis LocalService (ADR-0004), tray yükseltilmemiş → servis SID'ine grup, ayrı yükseltilmiş süreç ya da SYSTEM görev? Feature flag = Cargo feature mı config anahtarı mı (ikisi)? Spek §"Sonra" `MQTT → Home Assistant` satırıyla birleşir
- [ ] Sıcaklık alarmları servis olay deposuna yazılmıyor (Geçmiş'te yok); gerekirse servis tarafı sensör kuralı (yeni ADR)
- [~] 24 saat soak sürüyor (**taban çizgisi**, `b34ee5b`; nihai kabul soak'u M5 dahil sürüm adayında): Task Scheduler "LowMonitor soak" (SYSTEM), `docs/olcumler/2026-11-15_m6d-soak.csv`, bitiş ~2026-11-16 11:13 (ilk koşu 2,76 sa'te kesildi, [kısmi ölçüm](docs/olcumler/2026-11-15_m3-kismi-soak.md)): yönetici pwsh ile `scripts/soak.ps1`, M1 kabulü (CPU < %0,05 toplam — ADR-0026, Private < 3 MB, sızıntı yok)
- [~] CPU: toplayıcılar ~0,5 ms/s (Top-N %83, [bench](docs/olcumler/2026-11-15_toplayici-bench.md)); servis 1,45–2,26 ms/s → ~1 ms/s fark açık. Soak sonrası EcoQoS açık/kapalı karşılaştır
- [ ] Soak sonrası: aynı koşullarda `opt-level` 3 / "s" / "z" karşılaştırması (CPU + exe boyutu)
- [ ] Servis modunda ilk gece 03:00 retention çalışmasının sonucu (export ile kontrol)
- [ ] Dakikalık özet segmentinin gerçek boyutu (7 gün sonra veya elle tetikleyerek)
- [ ] Ctrl+C ile `run` modunda temiz kapanış testi
- [ ] `lowmon-ui` Süreçler: UAC ile sonlandırma (`--kill`, başka kullanıcı/SYSTEM süreci) canlı doğrulanmadı (2026-11-16 atlandı; öneri: SYSTEM zamanlanmış görevde `ping -t`)
- [ ] `lowdeck-proto` rev'i: LowDeck'te proto değişirse `lowmon-deck`/`lowmon-ui` git rev'i güncellenir; `lowmon-proto` `PROTO` artarsa deck `servis: BadHello` loglar
- [ ] Rafta (2026-11-17, kullanıcı): `lowmon-ui` veriyi doğrudan servisten (`lowmon-svc` pipe) alsın; şu an yalnız tray'deki deck üzerinden (ADR-0031), tray kapalıyken boş. Seçenekler: hibrit (metrik/olay/geçmiş pipe, AI bandı deck) ya da tamamen doğrudan; yeni ADR gerekir
- [ ] `install.ps1` Claude masaüstü oturumundan çalıştırılınca HKCU ve AppData yazmaları sanallaşıyor (2026-11-17: `ClaudeUsageBar` Run kaydı gerçekte silinmemiş, eski widget açılışta geri gelmiş; elle düzeltildi). Kurulumu normal yönetici PowerShell'inden çalıştır ya da betiğe uyarı ekle
- [ ] ADR-0034 Claude Code etkinlik balonu (parçalar ADR'de): ~~0 ADR taslağı~~ ✅ → ~~1 `lowmon_ai::activity` durum makinesi~~ ✅ → ~~2 `lowmon-hook` exe + tray alıcısı + ölçüm~~ ✅ → ~~3 balon penceresi~~ ✅ → ~~4 hook kur / kaldır menüsü + `install.ps1` + spek~~ ✅ (kurulumdan sonra menüden "Claude Code hook'larını kur"). Sonra (ayrı karar): telefon, IoT, RGB
- [ ] ADR-0033 taskbar sistem ızgarası: ~~Faz 1 `lowmon-sensors` (D3DKMT GPU, disk °C, ACPI termal bölge + ölçüm)~~ ✅ → ~~2 çok bloklu `lowmon-taskbar` + tray~~ ✅ → ~~3 diğer monitör~~ ✅ (monitör tak / çıkar canlı denenmedi) → 4 geçmiş/telefon (ayrı karar)
- [~] M1: CPU/RAM/Disk/Ağ/Top-N toplayıcı — 24 saatte CPU < %0.05, Private WS / Private Bytes < 3 MB — kod tamam, 24 saat soak bekliyor
- [~] M2: şifreli + zincirli log, seal, retention, `lwm-dump` — kod tamam; servis kurulum testi soak sonrası
- [~] M4: `QueryRange` ✅, Export öncesi flush ✅, `Control` Pause/Resume/ReloadConfig ✅ (2026-11-15). ReloadConfig'te çalışırken `interval_ms` + `lwm-dump` etiketi ✅. Kalan: servis ayarları `lowmon-ui --service-settings` (ADR-0030 eki; `lowmon-elev` iptal), uçtan uca Admin testi (soak sonrası). UI `lowmon-ui` (ADR-0031)
- [~] M5: alarmlar + bildirim — tasarım ✅ [ADR-0028](docs/kararlar/ADR-0028-alarm-ve-event.md) (2026-11-15); kod: config ayrıştırma + durum makinesi + tablo testleri ✅ (adım 1); REC_EVENT (SCHEMA 2) ✅ (adım 2); döngü + sistem olayları ✅ (adım 3); pipe CH_EVENT/Alarms ✅ (adım 4a); tray balonu ✅ (adım 4b); lowmon-net `alarms` ✅ (adım 4c); Event yolu balonu canlı görüldü ✅; kalan: bağlanış balonu canlı gözlemi, nihai kabul soak'u, lowmon-net `alarms`
- [~] M6: M6a–c kod tamam; M6d kurulum (`install.ps1`, firewall) + **telefon kabul testi ✅ 2026-11-15** (Samsung M21, LAN). Kalan: `lowmon-net` HKCU Run/otomatik başlatma (şimdilik elle, konsol), uzun süreli ölçüm; `bind` sabit IP → DHCP rezervasyonu

### Kısayollar (`shortcut:` borcu)
- Kopya Claude girişi `accounts.txt` org önbelleğiyle düşer: yeni kopya ilk sorgudan ve tray yeniden açılışından sonra kaybolur; varsayılan giriş başka hesaba geçerse `accounts.txt` silinene dek gizli
- Firewall kuralı portu sabit 47800
- Anahtar bellekten silinmiyor (zeroize yok)
- ~~Export yazıcının bellekteki son ≤ 60 s'sini içermiyor~~ → M4 flush (döngü ≤ 1 s içinde, 3 s zaman aşımı); QueryRange hâlâ son ≤ 60 s'siz (her kullanıcı tetikleyebileceği için flush yok)
- Tray ikonu sabit 16 px (DPI); menüden autostart kayıt hatası sessiz
- `install.ps1`: farklı admin hesabıyla yükseltilirse HKCU/`%APPDATA%` (autostart, UiExe temizliği, deck.toml portu) o hesabınki
- VPN/vEthernet sayılmıyor; ≤ 64 çekirdek; testler %TEMP%'te `lowmon-test-*` bırakıyor

### Fikirler
- [ ] Rafta (2026-11-15, LowDeck'ten): `lowmon-ui` Süreçler'de öncelik / EcoQoS / affinity
- [ ] `lowmon-gpu` (NVML) tasarımı
- [ ] MQTT köprüsü: `lowmon-net` modülü mü, ayrı exe mi?
- [ ] `wss://` gerekli mi?
- [~] `opt-level = "s"` vs `3`: `lowmon-ui` → `release-ui` ("s", [ölçüm](docs/olcumler/2026-11-16_lowmon-ui-opt.md)); svc/tray soak sonrası
- [ ] > 64 çekirdek (processor group)
- [ ] Kod imzalama

## Sıradaki adımlar
Bkz. en üstteki "Devir (2026-12-14)" > Sıradaki 3 adım. Ayrıca: v1.6.0 PawnIO CPU °C kurulum doğrulaması + 24 saat soak / bellek ölçümü.

## Not (kullanıcı)
- UAC / güvenlik duvarı penceresi açabilecek her adımdan önce chatte haber ver (deck testleri LAN'a bağlanır → firewall istemi). Bu pencerelere asla kendin tıklama.

## Dokunma
- `docs/spesifikasyon.md` — tek doğruluk kaynağı; spekten sapma önce ADR
- `target/`, `graphify-out/`, `lowmonitor_full.txt` — üretilmiş/büyük dosyalar, okuma dışı
- Eski oturum worktree'leri temizlendi (2026-11-29). Korunan dallar: `test/soak-24h` (soak.ps1 devam modu), `claude/inspiring-galileo-8b6d07` (v1.2.2 widget düzeltmesi + minimal ajan düzeni; içerik büyük olasılıkla main'de, silmeden önce `git log origin/main` ile karşılaştır)
- main'e doğrudan push yok (pre-push hook); kurulu `Program Files` exe'leri elle değiştirme

## Kritik dosyalar
- `CLAUDE.md` — kurallar · "Yapılacaklar" (bu dosya) — milestone durumu · `docs/spesifikasyon.md` — spek
- `docs/devlog/2026-12.md` — gelişim günlüğü · `docs/kararlar/ADR-*.md` — kararlar (son: ADR-0068)
- `crates/lowmon-ai/src/antigravity.rs` — Gemini kotası (yerel RPC + `agy usage` yedeği) · `crates/lowmon-tray/src/ai.rs` — taskbar AI işçisi/blokları · `crates/lowmon-ui/src/aitab.rs` — AI sekmesi
- `crates/lowmon-proto/src/proto.rs` — pipe protokolü (`PROTO` sürümü) · `lowdeck-proto` (LowDeck repo, git `rev`) — telefon protokolü
- `crates/lowmon-tray/src/main.rs` (menü, IP izleme), `crates/lowmon-tray/src/sys.rs` (sensörler, sıcaklık alarmı), `crates/lowmon-deck/src/lib.rs` (hub, dinleyiciler, keşif)

## Doğrulama
- `cargo fmt --check` · `cargo clippy --workspace -- -D warnings` · `cargo test --workspace`
- Kurulum: `cargo build --release --workspace` + `cargo build --profile release-ui -p lowmon-ui` → `& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" /DMyVersion=<sürüm> installer\lowmonitor.iss` → `target\setup\LowMonitor-Setup-<sürüm>.exe`'yi `explorer.exe` ile başlat (Claude araç sürecinden değil; UAC kullanıcıda)

## Kısıtlar / kararlar
- Yasak: tokio/async runtime, PDH, WMI, .NET, WebView (spek §1; istisna ADR-0033 ACPI PDH)
- Rust 1.100.0-msvc, `crt-static`; her `unsafe` üstünde `// SAFETY:`
- Bütçe: CPU < %0,05 toplam, Private WS/Bytes < 3 MB (24 saat)
- Bilinen borçlar (Yapılacaklar > "Kısayollar"): firewall portu sabit 47800, ≤ 64 çekirdek

---
## Geri dönüş (Claude Code'a döndüğünde)
> HANDOFF.md'yi oku. Aşağıdaki çıktı <Gemini/OpenCode>'den geldi. Uygulamadan önce mevcut kodla çelişkileri kontrol et, sonra uygula, devlog'a ekle, HANDOFF.md'yi güncelle.
