# LowMonitor
Windows için çok düşük tüketimli kaynak izleme, loglama ve müdahale aracı (Rust, `x86_64-pc-windows-msvc`); masaüstü arayüzü, taskbar göstergeleri, Claude kullanım takibi ve telefon eşlikçisi ([LowDeck](https://github.com/kalkanozgur/lowdeck)) ile.
Spek: [docs/spesifikasyon.md](docs/spesifikasyon.md) (tek doğruluk kaynağı)

English: [README.md](README.md)

| Alan | Değer |
|---|---|
| Durum | Yayında: **v1.7.0** (2026-12-23), günlük kullanımda |
| Modüller | yazılım (Rust workspace) + Inno Setup kurucusu |
| Başlangıç | 2026-11-14 |
| Bütçe | CPU < %0,05 toplam, Private WS / Bytes < 3 MB (24 saat) |

## Kurulum
1. [GitHub Releases](https://github.com/kalkanozgur/lowmonitor/releases/latest)'tan `LowMonitor-Setup-<sürüm>.exe` indir.
2. Profil seç (Temel, Claude kullanıcısı, Telefonlu, Tam) ve birkaç sade soruyu yanıtla; bileşen listesi Gelişmiş altında. Seçilmeyen bölümler uygulamada gri görünür.
3. Sonraki güncellemeler tray'den: Güncelleme ▸ GitHub'dan güncelle (SHA-256 doğrulanır, onayınla kurulum başlar).

Dev build: [`dev` ön sürümü](https://github.com/kalkanozgur/lowmonitor/releases/tag/dev) her merge'den sonra `main`den yeniden derlenir; tray onu güncelleme olarak önermez. Her PR'ın kendi kurulum dosyası vardır: `dev` çalışmasının Artifacts bölümünde `lowmonitor-pr<no>-<geliştirici>`.

Kullanıcı ayarları: `%APPDATA%\LowMonitor\` (`deck.toml`, `taskbar.toml`, `ai.toml`, `net.toml`); servis ayarları: `%ProgramData%\LowMonitor\config.toml`. Çoğu uygulamanın Ayarlar sayfasında da var.

## Özellikler
### Masaüstü arayüzü
- Windows 11 tarzı (sistem teması ve vurgu rengi); sekmeler: Canlı, Geçmiş, Süreçler, AI, Ayarlar; olaylar sağ üstteki zilde. AI sekmesi Claude, Codex, Antigravity ve OpenCode için tek pano: kota kartları, zaman içinde harcama, projeler, modeller, gün × saat ısı haritası ve en pahalı oturumlar; grafik sütununa, projeye ya da modele tıklayınca süzülür, oturuma tıklayınca ayrıntısı açılır, kota çubuğundaki işaret pencerenin neresinde olduğunu gösterir (yalnız yerel dosyalardan okunur)
- Süreçler: CPU ve belleğin yanında süreç başına G/Ç ve GPU, süreç başına anlık ağ hızı ve toplam yazılan, her uygulamanın son 24 saatteki ağ kullanımı, üstte sistem toplamları (diske taşan bellek, pil ve işlemci gücü dahil); Canlı ve Geçmiş ayrık ve tümleşik GPU'yu ayrı çizer
- Tepsi simgesine sol tık Süreçler'i açar (ya da arayüzü, AI panosunu, menüyü, hiçbirini: Ayarlar > Genel); taskbar'daki sistem göstergesine tık Canlı'yı açar
- Tepsi simgesi ilk açılışta saatin yanında görünür (siz gizlemediyseniz), sağ tık menüsü koyu / açık temayı izler (belgelenmemiş Windows davranışı)
- Tepsi simgesi: CPU (solda) ve RAM (sağda, ortadan yarık) için dörder bölme; beyaz, %60’tan sarı, %75’ten turuncu, %90’dan kesintisiz kırmızı blok; AI ajanı çalışırken ortada mor çizgi; servise ulaşılamazsa boş çerçeveler ve kırmızı çarpı
- `Ctrl+1…6` sekme, `Ctrl+F` arama, `Esc` geri; pencere boyutu ve son sekme hatırlanır
- Canlı ve geçmiş grafikler (CPU, RAM, disk, ağ, GPU, sıcaklıklar); Canlı kartına tık Geçmiş'te büyük açar
- Süreçler: gruplu tablo, ayrıntı, iki aşamalı sonlandırma
- Sağ tık menüsü kısa ve düz: arayüzü aç, Süreçler, AI panosu, iki taskbar göstergesi, alarm susturma / kapatma, varsa güncelleme, Ayarlar, çıkış. Diğer tüm ayarlar Ayarlar sayfasında

### Taskbar
- Sistem ızgarası (CPU / GPU / MEM / ↑, °C / disk kullanım % / ↓; disk sıcaklığı sürükleyip geri alınabilir); hücreler ve boyut özelleştirilebilir (tray ▸ Göstergeler, `taskbar.toml` `[sys]`)
- Beş tonlu gösterge ve çekirdek başına yük çubukları; hibrit dizüstünde GPU sütunu çalışan kartı izler
- AI kullanım göstergesi (sağlayıcı başına iki kısa satır; isteğe bağlı Claude Code, Antigravity ve Codex etkinlik hook'ları; gösterilen sağlayıcılar için kendiliğinden kurulur; OpenCode çalışırken geçici simge): Claude, Codex (yerel oturum dosyasından, belirteçsiz ve ağsız) ve Antigravity açıkken yerel loopback RPC'den, Antigravity CLI (`agy`) açıkken (ve Antigravity `Stop` hook'undan sonra bir kez) `agy usage`'dan model havuzları; ikisi de kapalıyken son değer kalır, eskidikçe soluklaşır (ADR-0064, ADR-0065, ADR-0066, ADR-0077; Gemini CLI okunmaz); `S` = oturum penceresi (≤ 12 sa), `W` = hafta (≥ 1 gün); yan yana ya da dönüşümlü görünüm (`taskbar.toml` `[ai]`, havuz anahtarları `antigravity_gemini` / `antigravity_claude_gpt`)
- Her gösterge tray menüsünden açılıp kapanır; monitörler arasında taskbar'ı izler
- Taskbar üzerinde fare tekerleği sistem sesini değiştirir ([lowvolume](https://github.com/kalkanozgur/lowvolume), ADR-0039; kapatılabilir)

### Claude
- Kullanım: 5 saatlik oturum ve haftalık limit, tempoya göre renk (turuncu uyarı, kırmızı kritik, gri eski)
- **Birden çok hesap:** gösterge son yazdığın oturumun hesabını izler. İkinci hesaba bir kez giriş: `$env:CLAUDE_CONFIG_DIR = "$env:USERPROFILE\.claude-work"; claude` → `/login`
- **Tüm hesaplar aynı anda** (isteğe bağlı, Ayarlar ▸ AI kullanımı ▸ "Tüm Claude hesaplarını göster"): taskbar'da hesap başına blok ve harf rozeti; balon ve çalışma rengi, çalışan hesabın bloğunda; balonun köşesinde de aynı harf durur
- **AI panosu:** sağlayıcı ve aralık (24 sa / 7 g / 30 g) süzgeci; Claude süzgecinde hesaba göre süzme, kalem düğmesiyle hesabı yeniden adlandırma (`ai.toml` `[account_names]`; rozet yeni adı izler)
- **Canlı sekmesi:** token tüketimi (token/dk), bugünkü toplam ve oturum / hafta limitine kalan süre tahmini
- Göstergenin üstünde etkinlik balonu (Claude Code ve Antigravity hook'ları Ayarlar'dan kurulur, ek Claude girişlerine de): proje, güvenli özet (Bash/`run_command` özeti, dosya adı), Claude girdi bekleyince `Claude.Input` alarmı
- Logoda durum renkleri: Claude çalışıyor sarı/beyaz yanıp söner, Antigravity çalışıyor 4-renk logo dalgası (4 çizim/sn), bekliyor turuncu, hata kırmızı, bitti yeşil; bitti/hata balonu tıklanana dek kalır
- Her AI simgesinin üstünde oturum sayaçları: süren (sarı), seni bekleyen (turuncu), bitip henüz tıklanmamış (yeşil)
- Sistem göstergesi yerleşimi: Ayarlar ▸ Taskbar göstergeleri'nde hücreleri sürükleyip bırakın (ya da ikisine tıklayın)
- Bekliyor / bitti / hata balonuna (ya da balon görünürken göstergeye) tık o oturumu öne getirir (Claude masaüstü: `claude://code/continue`); çalışan oturumun balonu ayrıdır ve tıkı alttaki pencereye geçirir
- Tam ekran uygulama (oyun, sunum) açıkken balon gizlenir
- **Ayrıntılı balon** (isteğe bağlı, Ayarlar ▸ Taskbar göstergeleri ▸ "Ayrıntılı balon"): Claude düşünürken de plan adımı (`Adım 2/5 · …`) ve son araç görünür; adım yazılarak açılır, uzunsa iki tur kayıp durur
- PC başında 5 dakika kimse yoksa animasyonlar durur (ADR-0075)
- **Balon şeffaflığı** (Ayarlar ▸ Taskbar göstergeleri): ayarlanabilir zemin; çalışırken balonun üzerine gelince balon saydamlaşır, altındaki yazı okunur. Bekliyor, hata ve bitti balonları saydamlaşmaz

### Alarmlar ve olaylar
- Alarm kuralları → olaylar, tray balonları, telefonda alarm bandı
- İsteğe bağlı UAC / güvenlik duvarı istemi alarmları (`[events] uac = true`, ETW, yalnız bildirim)
- `taskbar.toml` eşiklerinden sıcaklık alarmları (`Temp.CPU/GPU/Disk`)

### Telefon (LowDeck)
- Keşif, PC IP'si değişince (DHCP) otomatik yeniden bağlanma, alarmda açılan siyah perde
- Ses, medya, kilit; PC'yi uyutma / kapatma / yeniden başlatma (10 sn iptal edilebilir geri sayım, UAC yok; `deck.toml` `power = false` kapatır)

### Güncelleme ve gizlilik
- Tray açılışta ve 24 saatte bir GitHub'ı denetler; yalnız yeni MAJOR.MINOR sürümleri duyurur, yama sürümleri "Güncellemeyi denetle" ile görünür; kapatılabilir
- Ayarlar sayfasında gizlilik / ağ anahtarları (alarm balonları, yerel ağda telefon sunucusu, güncelleme denetimi); bildirim ve güncelleme denetimi varsayılan kapalı
- Tanılama raporu: Not Defteri'nde açılır, yalnız onaylarsanız geliştiriciye gider; GitHub hesabı gerekmez, raporlar herkese açık değildir; token satırları çıkarılır, kullanıcı adı, IP adresleri ve Claude hesap kimliği maskelenir (ADR-0076)
- İngilizce / Türkçe arayüz (`ai.toml` `language`)

## Bileşenler
| Süreç / crate | Görev |
|---|---|
| `lowmon-svc` | Windows servisi (LocalService): CPU / RAM / disk / ağ / Top-N toplayıcı, şifreli + zincirli log, saklama, alarmlar, `\\.\pipe\LowMonitor` |
| `lowmon-tray` | Kullanıcı oturumu: tray ikonu, taskbar göstergeleri, Claude kullanımı, telefon sunucusu (`lowmon-deck`), sensör iş parçacığı |
| `lowmon-ui` | Masaüstü arayüzü (Slint, grafikler tiny-skia ile); veri tray'den loopback ile |
| `lowmon-net` | İsteğe bağlı LAN HTTP / WebSocket API (`/v1/info`, canlı JSON), token ile |
| `lowmon-deck` | Tray içindeki telefon / arayüz sunucusu: TCP 47810 + UDP 47811 keşif, ses / medya / kilit / güç, süreçler, geçmiş, AI raporu |
| `lowmon-taskbar` | Taskbar'a gömülü gösterge blokları (sistem ızgarası + AI sağlayıcı / hesap başına blok), monitör başına |
| `lowmon-ai` | Claude kullanımı (OAuth / sessionKey, birden çok hesap), Codex kullanımı, Antigravity kotası, CSV geçmişi, token raporu, Claude Code ve Antigravity etkinliği |
| `lowmon-sensors` | GPU % / °C (D3DKMT), disk °C, CPU °C (ACPI termal bölge; kartta yoksa servisin isteğe bağlı PawnIO sürücüsüyle okuduğu AMD Tctl, o da yoksa HWiNFO paylaşılan belleği). Tctl bazı Ryzen'lerde gerçek çekirdek sıcaklığından yüksektir: Zen 1 X modellerinde (ör. 1700X, 1800X) +20 °C, 2700X'te +10 °C |
| `lowmon-core`, `lowmon-proto` | Kayıt biçimi, kripto, ayar; pipe protokolü ve metrik tipleri |
| `tools/lwm-dump`, `tools/lowmon-hook` | Log dışa aktarma / inceleme; Claude Code ve Antigravity hook komutu |
| `tools/lowmon-launch` | `LowMonitor.exe` Başlat menüsü başlatıcısı: tray çalışmıyorsa (ya da askıdaysa) tray'i, çalışıyorsa arayüzü açar |

## Klasör yapısı
```
lowmonitor/
├─ Cargo.toml              # workspace, ortak bağımlılık sürümleri
├─ crates/                 # lowmon-core, -proto, -svc, -tray, -ui, -net, -deck, -taskbar, -ai, -sensors
├─ tools/                  # lwm-dump, lowmon-hook, lowmon-launch
├─ installer/              # Inno Setup betiği (lowmonitor.iss)
├─ infra/diag-worker/      # tanılama raporlarını alan sunucu (Cloudflare Worker)
├─ assets/                 # uygulama simgesi
├─ scripts/                # install.ps1 (geliştirici kurulumu), soak.ps1, make-icon.ps1
├─ .githooks/pre-push      # lokal kalite kapısı
├─ .github/workflows/      # ci (her PR), audit (haftalık), release
└─ docs/
   ├─ spesifikasyon.md     # tek doğruluk kaynağı
   ├─ gereksinimler.md
   ├─ devlog/YYYY-MM.md
   ├─ kararlar/ADR-*.md    # kararlar (özet: spek §14)
   ├─ olcumler/            # performans ölçümleri
   ├─ rules/               # modül kuralları (Rust, PowerShell, Ar-Ge)
   ├─ destek/              # uzak PC için salt okunur tanılama betiği
   └─ referans/
```

## Kaynaktan derleme
```powershell
cargo build --release --workspace
cargo build --profile release-ui -p lowmon-ui
```
Geliştirici kurulumu / güncelleme **yönetici PowerShell**'inden (`C:\Program Files\LowMonitor`'a kopyalar; servis, firewall kuralları, tray autostart; `%ProgramData%\LowMonitor` verisi korunur):
```powershell
pwsh -File scripts\install.ps1 -Src target\release -UiSrc target\release-ui
```

## Geliştirme akışı
| Aşama | Nerede | Ne |
|---|---|---|
| Build + test | Lokal | `cargo build`, `cargo test --workspace` |
| Push öncesi | Lokal hook | `fmt --check` + `clippy -D warnings` + `test` |
| Değişiklik | GitHub | dal → PR → squash merge (ADR-0021); main'e doğrudan push yok |
| PR denetimi | GitHub Actions | `fmt`, `clippy`, `test`, `cargo-deny` (ADR-0063); geçmeden merge yok |
| Release | GitHub Actions | main'de sürümü girip "Run workflow" ya da `vX.Y.Z` tag'i (ADR-0062) → release build, setup ve exe'ler SHA-256 ile GitHub Release'e |

Klon sonrası hook'u bir kez etkinleştir:
```powershell
git config core.hooksPath .githooks
```

## Yapay zeka ajanı devri
`AGENTS.md` ile başla: neyin okunacağını sıralar (kurallar `CLAUDE.md`, son durum ve sıradaki adımlar `HANDOFF.md`).

## Lisans
MIT ya da Apache-2.0, seçim sizin ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)).

`lowmon-ui` [Slint](https://slint.dev) ile yapıldı ([Royalty-free 2.0](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md) lisansı; atıf şartı):

<a href="https://slint.dev"><img alt="Made with Slint" src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg" height="60"></a>
