# Repo haritası
**Güncelleme:** 2026-12-26 (`main`, v1.7.0 sonrası). Ne nerede, kim kiminle konuşuyor, neyi değiştirmek için nereye bakılır.
Davranışın kaynağı [spesifikasyon.md](../spesifikasyon.md), gerekçelerin kaynağı `docs/kararlar/`. Satır numarası bilerek yok (çabuk eskir): işlev adını aratın.

## 1. Bir bakışta
```mermaid
flowchart LR
  subgraph servis ["Windows servisi, session 0"]
    svc[lowmon-svc]
  end
  subgraph kullanici ["Kullanıcı oturumu"]
    tray["lowmon-tray<br/>(deck, ai, taskbar, sensors içinde)"]
    ui[lowmon-ui]
    hook[lowmon-hook]
    net["lowmon-net, isteğe bağlı"]
    launch[LowMonitor.exe]
  end
  svc -->|"pipe LowMonitor"| tray
  svc -->|pipe| net
  svc -.->|"pipe: süreç başı ağ, ayar yükleme"| ui
  svc --> log[("log dosyaları, .lwm")]
  tray -->|"TCP 127.0.0.1:47810"| ui
  tray -->|"TCP 47810 + UDP 47811"| tel["telefon, LowDeck"]
  net -->|"HTTP / WS 47800"| lan[LAN istemcisi]
  hook -->|WM_COPYDATA| tray
  ui -->|"WM_APP+13 / +14"| tray
  launch -->|başlatır| tray
  launch -->|başlatır| ui
  ai["Claude, Codex, Antigravity, OpenCode"] -->|hook olayı| hook
```

| Crate / araç | Tür | Satır | İçinden kullandığı (repo içi) |
|---|---|---|---|
| `lowmon-proto` | kitaplık | 0,3 bin | — |
| `lowmon-core` | kitaplık | 2,1 bin | proto |
| `lowmon-sensors` | kitaplık | 1,8 bin | core |
| `lowmon-taskbar` | kitaplık | 2,9 bin | — |
| `lowmon-ai` | kitaplık | 8,2 bin | core |
| `lowmon-deck` | kitaplık | 4,4 bin | proto, core, ai, sensors |
| `lowmon-svc` | exe (servis) | 5,8 bin | core |
| `lowmon-tray` | exe | 6,7 bin | core, deck, ai, taskbar, sensors |
| `lowmon-ui` | exe | 9,9 bin | core, deck, ai, taskbar, sensors |
| `lowmon-net` | exe | 1,5 bin | proto, core |
| `tools/lowmon-hook` | exe | 1,3 bin | — |
| `tools/lowmon-launch` | exe (`LowMonitor.exe`) | 0,2 bin | — |
| `tools/lwm-dump` | exe | 0,2 bin | core |

Satırlar testleri de sayar. Dış repolar (sürümü sabit): `lowdeck` (`lowdeck-proto`, `lowdeck-client`), `lowvolume` (ses tekerleği).

## 2. Kim kiminle konuşuyor
| Kanal | Sunucu → istemci | Kod |
|---|---|---|
| Pipe `\\.\pipe\LowMonitor` (≤ 8 bağlantı; `u32` uzunluk + postcard) | svc → tray, deck, net, ui, lwm-dump | tipler `lowmon-proto/src/proto.rs`, sunucu `lowmon-svc/src/pipe.rs`. `Export` ve `Control` yalnız yönetici |
| TCP 47810 (loopback, açıksa LAN), token | tray içindeki deck → ui, telefon | `lowmon-deck/src/server.rs`, `hub.rs`; mesaj tipleri dış `lowdeck-proto` |
| UDP 47811 | deck → telefon (keşif, yalnız LAN açıkken) | `lowmon-deck/src/server.rs` |
| HTTP / WebSocket 47800, token | net → LAN istemcisi (`/v1/pair`, `/v1/info`, `/v1/live`) | `lowmon-net/src/server.rs`, `http.rs`, `auth.rs` |
| `WM_COPYDATA` → `LowMonitorTray` penceresi | hook → tray | `tools/lowmon-hook/src/main.rs`, `lowmon-tray/src/ai.rs` |
| `WM_APP+13` komut, `+14` durum isteği | ui → tray; yanıt `tray-status.txt` | `lowmon-core/src/tray.rs` (komut kimlikleri menüyle ortak) |
| `Local\LowMonitorUi.Show…` olayları | yeni açılan ui → açık ui: sekmeye geç | `lowmon-ui/src/win.rs` (`PAGES`) |
| `WM_APP+6` | ui, deck → tray: ayarı yeniden yükle | `WM_RELOAD`, `lowmon-tray/src/main.rs` |
| `Global\LowMonitorCpuTemp` belleği + `…Req` olayı | svc → tray (AMD Tctl, PawnIO kuruluysa) | `lowmon-svc/src/cputemp.rs`, `lowmon-sensors/src/win.rs` |
| HTTPS | tray → Anthropic (Claude kotası), GitHub (güncelleme), tanılama sunucusu | `lowmon-ai/src/fetch.rs`, `lowmon-tray/src/update.rs`, `diag.rs` |
| Yerel HTTP, `agy usage` süreci | Antigravity → tray (kota) | `lowmon-ai/src/antigravity.rs` |

## 3. Dosyalar
| Yer | İçerik | Yazan |
|---|---|---|
| `%ProgramData%\LowMonitor\` | `config.toml`, `key.bin` (DPAPI), `logs\YYYY-MM-DD.lwm`, `state\state.bin` (zincir başı) | svc (`config.toml`: yükseltilmiş ui) |
| `%APPDATA%\LowMonitor\` | `tray.toml`, `taskbar.toml`, `ai.toml`, `deck.toml` (token içerir), `lowvolume.toml`, `net.toml`; net'in `pair.bin` / `tokens.bin`'i; `deck.log` | ui, tray, net |
| `%LOCALAPPDATA%\LowMonitor\` | `sensors.bin` (7 günlük GPU / sıcaklık halkası), `ui-state.txt`, `tray-status.txt` | tray, ui |
| `%LOCALAPPDATA%\LowMonitor\ai\` | kota geçmişi `usage-*.csv`, `antigravity-last.tsv`, token önbellekleri (`breakdown-cache.jsonl`, `ledger-cache-v1.json`), hesap eşlemeleri, `session.bin`, `hooks.tsv` | tray, ui |
| AI araçlarının klasörleri (yalnız okunur) | `~/.claude*/projects`, `~/.codex/sessions`, `~/.gemini/antigravity*/conversations`, `~/.local/share/opencode/opencode.db` | — |
| AI araçlarının ayarları | hook kurulumu: `~/.claude*/settings.json`, `~/.codex/hooks.json`, `~/.gemini/config/hooks.json`, `~/.config/opencode/plugins/lowmon.js`; süresi dolan Claude girişi yenilenince `.credentials.json` | tray |

## 4. Crate'ler
### lowmon-svc: ölçer, kaydeder, yayınlar
Ana iş parçacığı `collect_loop` (`main.rs`): ölçüm → alarm → kayıt → yayın, sırayla. Pipe bağlantı başına iki iş parçacığı (`pipe-client`, `pipe-write`); saklama ayrı ve boşta önceliğinde (açılıştan 5 dk sonra, gece 03'te).

| Dosya | Görev |
|---|---|
| `main.rs` | servis kurulumu, komut satırı, `collect_loop` |
| `collect/` | CPU, bellek, disk, ağ, en çok CPU kullanan süreçler |
| `writer.rs`, `retention.rs`, `query.rs`, `export.rs` | `.lwm` yazma + kurtarma, dakikaya indirme + silme, aralık sorgusu, CSV |
| `pipe.rs`, `security.rs`, `keystore.rs` | abonelik + yetki, DACL, ana anahtar |
| `alarm.rs` | histerezisli alarm motoru |
| `etw.rs`, `uac.rs`, `netmon.rs` | ETW oturumu: UAC istemi, süreç başına ağ (yalnız izleyen varken) |
| `cputemp.rs`, `firewall.rs`, `ticker.rs` | PawnIO sıcaklığı, `netsh` kuralı, zamanlayıcı |

### lowmon-core ve lowmon-proto: ortak tipler
`crypto.rs` + `codec.rs` kayıt biçimi (XChaCha20-Poly1305, hash zinciri); `config.rs` servis ayarı ve `DEFAULT_TOML`; `procs.rs` süreç listesi (süreç açmadan); `tray.rs` arayüz ↔ tray komutları; `fs.rs` atomik yazma; `csv.rs`, `fmt.rs`, `dpapi.rs`, `time.rs`. Proto: `proto.rs` mesajlar, `metrics.rs` ölçüm tipleri. İkisi de iş parçacığı açmaz.

### lowmon-tray: kullanıcı oturumunun merkezi
Ana iş parçacığı pencere mesaj döngüsüdür (`main.rs`, `LowMonitorTray`); diğerleri sonucu ona mesajla bildirir: `pipe`, `sensors`, `lowmon-ai`, `widget-uia`, `update-*`, deck'in iş parçacıkları (`lowdeck-*`).

| Dosya | Görev |
|---|---|
| `main.rs`, `single.rs` | açılış, mesaj döngüsü; tek örnek (askıdaki tray'i sonlandırıp devralır) |
| `menu.rs`, `status.rs`, `prefs.rs` | sağ tık menüsü, arayüze durum, `tray.toml` |
| `sys.rs`, `sys/smart.rs` | sensör okuma, sistem ızgarasının içeriği, renk kademeleri |
| `ai.rs`, `ai/` | AI göstergesi: `grid` hücreler, `bubble` balon + animasyon, `focus` tıkta oturumu öne getirme, `hooks` kur / kaldır, `gemini` Antigravity havuzları, `key` sessionKey |
| `icon.rs`, `shell.rs` | simge çizimi; simgeyi saatin yanına alma, menü teması |
| `update.rs`, `update_ui.rs`, `diag.rs`, `volume.rs`, `autostart.rs`, `pipe.rs` | güncelleme, tanılama raporu, ses tekerleği, otomatik başlatma, servis verisi |

### lowmon-taskbar: göstergeyi çizer
İçeriği bilmez, tray verir (`Grid`, `Icon`, `Line`). `lib.rs` model + `taskbar.toml`; `bar.rs` pencereler ve olaylar; `bar/draw.rs` GDI+; `bar/balloon.rs` AI balonu; `bar/find.rs` taskbar'ı bulma; `widget.rs` Pencere Öğeleri düğmesinin yeri.

### lowmon-ai: kota, token, etkinlik
`worker::start` (`lib.rs`) tek işçi iş parçacığı açar.

| Dosya | Görev |
|---|---|
| `lib.rs`, `usage.rs`, `text.rs` | `ai.toml`, hesaplar, işçi döngüsü; renk seviyesi + kota CSV'si; metinler |
| `fetch.rs`, `api.rs`, `creds.rs` | Claude: OAuth / sessionKey, yanıt ve kimlik dosyası |
| `codex.rs`, `antigravity.rs` | Codex kotası (yerel dosya), Antigravity kotası (yerel RPC ya da `agy`) |
| `ledger.rs`, `breakdown.rs`, `report.rs` | tüm sağlayıcıların token defteri, Claude dökümü, rapor |
| `activity.rs`, `hooks.rs`, `opencode-plugin.js` | oturum durum makinesi, hook kurulumu |
| `win.rs`, `json.rs` | WinHTTP, DPAPI, süreç arama; hafif JSON okuma |

### lowmon-deck: arayüz ve telefon sunucusu
Tray içinde çalışır. `server.rs` dinleyici + oturum; `hub.rs` son durum + abonelik; `lowmon.rs` servis pipe'ı köprüsü (abone yokken uyur); `win.rs` ses, medya, tuş; `procs.rs` süreç tarama + sonlandırma (arayüzle ortak); `power.rs`; `report.rs`; `config.rs` (`deck.toml`), `aicfg.rs`, `tomlw.rs` (TOML'da yalnız değişen anahtarı yazar); `log.rs`.

### lowmon-sensors
`win.rs` GPU (D3DKMT), disk, CPU sıcaklığı; `power.rs` işlemci gücü (EMI); `log.rs` `sensors.bin`; `lib.rs` seçim ve dönüştürme. Uyuyan ayrık GPU sorgulanmaz (ADR-0091).

### lowmon-ui: masaüstü arayüzü (Slint)
`ui/*.slint` görünüm (`main`, `theme`, `components/`, `pages/`), `src/*_ui.rs` sayfanın Slint bağı, diğerleri hesap. Olay döngüsü ana iş parçacığında; dosya, ağ ve süreç işleri arka planda.

| Sayfa | Slint | Rust |
|---|---|---|
| Canlı | `pages/live.slint` | `live_ui.rs`, `history.rs` (5 dk tampon) |
| Geçmiş | `pages/history.slint` | `hist_ui.rs`, `histview.rs` (aralık) |
| Süreçler | `pages/processes.slint` | `procs_ui.rs`, `procs.rs`, `netuse.rs` (ağ) |
| AI | `pages/ai.slint` | `aitab.rs` |
| Ayarlar | `pages/settings.slint` | `settings_ui.rs`, `settings.rs` |
| Olaylar (zil) | `pages/events.slint` | `events_ui.rs`, `events.rs` |
| Ortak | `components/` | `main.rs` (bağlantı, kısayol), `win.rs` (tek örnek, servis), `chart.rs` + `charts_ui.rs`, `uistate.rs` |

### lowmon-net ve araçlar
- `lowmon-net`: tek `WSAPoll` döngüsü (`server.rs` `serve`) + pipe iş parçacığı; istemci yokken pipe kapalı. `live.rs` JSON şeması.
- `lowmon-hook`: stdin'deki olaydan yalnız gerekli alanları çıkarır, tray'e yollar, çıkar.
- `lowmon-launch`: tray yanıt veriyorsa arayüzü, yoksa tray'i açar.
- `lwm-dump`: `.lwm` çözer, CSV'ye döker.

### Kod dışı
`installer/` kurucu · `scripts/` geliştirici kurulumu, soak, simge, widget-sync · `infra/diag-worker/` tanılama sunucusu · `.github/workflows/` `ci`, `dev`, `release`, `audit` · `docs/kararlar/` ADR'ler · `docs/olcumler/` ölçümler.

## 5. Şunu değiştirmek istiyorum
| İş | Dosyalar |
|---|---|
| Servise yeni ölçüm | `lowmon-proto/src/metrics.rs` → `lowmon-core/src/codec.rs` (`SCHEMA`) + `csv.rs` → `lowmon-svc/src/collect/` → `lowmon-deck/src/lowmon.rs` → `lowmon-net/src/live.rs` |
| Yeni pipe mesajı | `lowmon-proto/src/proto.rs` (enum'un **sonuna**) → `lowmon-svc/src/pipe.rs`; spek §6.3 |
| Servis ayarı | `lowmon-core/src/config.rs` + `DEFAULT_TOML`, `lowmon-svc/src/main.rs` (`ReloadConfig`), `lowmon-ui/src/settings.rs` |
| Tray komutu / menü satırı | `lowmon-core/src/tray.rs` (`cmd`), `lowmon-tray/src/menu.rs`, gerekiyorsa `status.rs` + `settings.slint` |
| Taskbar hücresi | `lowmon-taskbar/src/lib.rs` (`SysCell`), `lowmon-tray/src/sys.rs`, Ayarlar'daki ızgara (`settings_ui.rs`) |
| Yeni sensör | `lowmon-sensors/src/lib.rs` (`Reading`) + `win.rs`; geçmişi de istenirse `log.rs` (kayıt boyu sabit) |
| Yeni AI sağlayıcısı | kota: `lowmon-ai/src/` yeni modül + `lib.rs`; token: `ledger.rs`; etkinlik: `hooks.rs`, `activity.rs`, `lowmon-hook`; simge: `lowmon-taskbar` (`Provider`); gösterge: `lowmon-tray/src/ai/` |
| Süreçler sütunu | `lowmon-ui/src/procs_ui.rs`, `procs.rs`, `pages/processes.slint`; ham veri `lowmon-core/src/procs.rs`, `lowmon-deck/src/procs.rs` |
| Telefon komutu | önce dış `lowdeck-proto`, sonra `lowmon-deck/src/server.rs` + `win.rs` |
| Port / güvenlik duvarı | deck: `installer/lowmonitor.iss` + `scripts/install.ps1`; net: `lowmon-svc/src/firewall.rs` |

## 6. Dikkat isteyen yerler
- `lowmon-svc/src/writer.rs`, `retention.rs`: gün dönümü, saat değişimi, çökme ve dolu disk iç içe; hata geçmiş kaybettirir. Disk doluyken bekleyen tampon sınırsız büyür (kodda `shortcut:` notlu).
- `lowmon-core/src/procs.rs`, `lowmon-ai/src/ledger.rs`, `codex.rs`: belgelenmemiş Windows alanları ve sağlayıcı dosya biçimleri; güncellemede sessizce bozulabilir.
- `lowmon-ai/src/fetch.rs`: Claude yenileme belirteci tek kullanımlık; aynı girişi iki süreç yenilerse oturum düşer.
- `lowmon-ai/src/antigravity.rs`: `agy` alt süreç bırakabildiği için iş nesnesiyle (Job) ve 20 s sınırıyla sonlandırılır.
- `lowmon-tray/src/main.rs` + `lowmon-taskbar/src/bar.rs`: explorer beklenirken de mesaj gelir; göstergeye yalnız kuyruktan dokunulur (`WM_DEFER`, ADR-0053).
- `lowmon-ui/src/settings.rs` `svc_save`: `config.toml` izinleri korumak için yerinde yazılır (geçici dosya + ad değiştirme yok); yazarken elektrik kesilirse dosya yarım kalabilir.
- `lowmon-deck/src/hub.rs`: istemciye yazma `Hub` kilidi altında (istemci başına ≤ 2 s).
- `lowmon-deck/src/server.rs`: LAN açıkken bağlantı şifresiz TCP; token süreç sonlandırma ve güç yetkisi verir.

## 7. Spek ile kodun ayrıştığı yerler
Kodda doğrulandı, spek düzeltilmedi:

| Spek | Kod |
|---|---|
| §2, §9: arayüz veriye yalnız deck üzerinden erişir | Süreç başına ağ (ADR-0095) ve ayar yükleme için pipe'a doğrudan da bağlanır (`win.rs` `open_service`) |
| §2: `lowmon-ai` "JSON span tabanlı" | yalnız Claude tarafı; `codex.rs`, `hooks.rs`, `ledger.rs` `serde_json` kullanır |
| §4: RAM için `GlobalMemoryStatusEx`; disk tutamaçları açık kalır; tampon ×1,5; zamanlayıcı elle sıfırlanır | yalnız `GetPerformanceInfo`; her okumada açılıp kapanır ("Güvenle kaldır" için); ×1,25; otomatik sıfırlanır |
| §4, §5: 60 s'de bir disk / arayüz keşfi, çökmede en çok 60 s kayıp | 60 örnekte bir: yalnız `interval_ms = 1000` iken 60 s |
| §6.3: `ProducerPush`, `Export { format }` var; `QueryNet` / `Net` yok | tersi |
| §9: AI sayfası sağlayıcı alt sekmeleriyle anlatılır | tek pano (ADR-0084; aynı bölümün başında notu var) |
| §9: Canlı'da çekirdek başına CPU ve commit var; imleç metni `Hover.text`'ten gelir | kartta toplam % + çekirdek sayısı, kullanılan / toplam GB; Canlı ve Geçmiş `MetricData.tip` kullanır |
| §11: `install` anahtarı da üretir | ilk açılışta servis üretir (aynı bölümün 6. maddesi de böyle) |

## Nasıl çıkarıldı
2026-12-26 konseyi, her üye ayrı crate: OpenCode ×2 (core + proto; sensors + net), ChatGPT `gpt-6-luna` (tray, taskbar, araçlar), Claude Opus (svc, deck), Gemini `hydrogen` (ai), Gemini `helium` (ui). Birleştirme ve kodla karşılaştırma: Claude Code, `claude-opus-5-6`. Crate eklenince, taşınınca ya da bir kanal değişince güncelleyin.
