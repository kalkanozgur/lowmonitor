# LowMonitor — Proje Spesifikasyonu

> Windows için çok düşük tüketimli kaynak izleme, loglama ve müdahale aracı.
> Dil: **Rust** · Hedef: `x86_64-pc-windows-msvc` · Durum: v1.8.0 yayında, geliştirme aktif
> Tarih: 2026-12-28 (ilk tasarım: 2026-11-14) · Sahip: Ahmet Özgür Kalkan

---

## 1. Hedefler ve bütçe

> **ADR-0017:** Aşağıdaki sayılar kesin kabul sınırı değil, yön gösteren hedeftir; her milestone'da ölçülüp raporlanır.

| Metrik | Hedef (lowmon-svc) | Ölçüm yöntemi |
|---|---|---|
| CPU (ortalama, 24 saat) | < %0.05 **toplam CPU** (CPU süresi ÷ (süre × mantıksal çekirdek); ms/s da raporlanır — ADR-0026) | `scripts/soak.ps1` raporu (`cpu_ms` farkı), WPR/WPA |
| Private WS + Private Bytes | < 3 MB (her biri; toplam WS paylaşılan DLL sayfası içerir, hedef değil — ADR-0015) | `Get-Counter "\Process(lowmon-svc)\Working Set - Private"`, Process Explorer → Private Bytes |
| Disk yazma | Dakikada 1 `WriteFile` (~1.5 KB) | Resource Monitor → Disk |
| Wake-up | 1/s (timer coalescing açık) | `powercfg /energy` |
| Exe boyutu | < 500 KB | Release build |

### Tüketim dökümü

| Bileşen | CPU | RAM (WS) | Ne zaman |
|---|---|---|---|
| `lowmon-svc` | 1,40 ms/s (%0,009 toplam; v1.4.5 ölçümü) | 2,6–2,7 MB private | Sürekli |
| `lowmon-tray` (deck + AI + taskbar + sistem ızgarası, ADR-0031/0032/0033) | ~3 ms/s (canlı, devlog 2026-12-23); uzun plan adımı kayarken ~7,5 ms/s | ~13,4 MB private (v1.4.5 ölçümü) | Sürekli |
| `lowmon-net` | ~20 µs/s (istemci varken) | 1.5–2.5 MB | İsteğe bağlı, sürekli |
| `lowmon-ui` (ADR-0031, ADR-0054) | ~2,3 ms/s Canlı, ~0,4 ms/s Ayarlar (ölçüm `2026-12-13_lowmon-ui-yeniden-yapim`) | ~7 MB private yeni açılmış, ~12 MB uzun süre açık (v1.4.5); yön hedefi ~5 MB | Sadece açıkken |

> **Ölçüm notu (v1.4.5, 2026-12-13):** `docs/olcumler/2026-12-13_v1.4.5-sistem-yuku.md` kaydında toplam yük 12 ms/s (%0,075) ve ~28 MB ölçüldü. Tray yükü sonra ADR-0072 ve ADR-0075 ile düştü; v1.7.0 ve sonrası için ayrı ölçüm dosyası henüz yok; v1.8.0 soak'ı kurulumdan sonra başlar.

- **svc CPU (tasarım tahmini ~0,4 ms/s; ölçülenle fark açık):** okuma ~50 µs + kodlama ~10 µs + Top-N ortalaması ~400 µs/s (maliyetin ~%85'i). Şifreleme ~1 µs/dk.
- **svc RAM:** runtime + exe ~1 MB, `SystemProcessInformation` buffer'ı 0.5–1 MB, diğer < 100 KB.
- **İlk ayar düğmesi:** `topn_every` 5 → 10 s yapılırsa svc CPU'su yarıya iner.
- **Referans:** Görev Yöneticisi ~%1 / 30–50 MB, HWiNFO ~%0.5–1 / 30–60 MB.

**Prensipler**
- PDH, WMI, .NET, WebView yok. Doğrudan Win32/NT API. Tek istisna (ADR-0033): tray'de ACPI termal bölge sayacı PDH ile okunur (CPU °C; başka sürücüsüz yol yok). Servise PDH girmez. Termal bölge değer vermezse CPU °C (AMD Zen), PawnIO kuruluysa servisin SMN okumasından `Global\LowMonitorCpuTemp` paylaşılan belleğiyle, yalnız tray istediğinde alınır (ADR-0061; tek izinli çekirdek sürücüsü PawnIO, isteğe bağlı, yalnız serviste); o da yoksa, açıksa HWiNFO'nun paylaşılan belleğinden salt okunur alınır (ADR-0048).
- Async runtime (tokio) yok; tek toplayıcı thread + olay tabanlı pipe thread.
- Kimse dinlemiyorsa canlı akış **üretilmez**.
- En az yetki: servis LocalService, müdahale kullanıcı token'ı / UAC ile.

---

## 2. Bileşenler

| Exe / crate | Rol | Çalışma hesabı | Not |
|---|---|---|---|
| `lowmon-proto` (lib) | Metrik tipleri + pipe protokolü; yalnız serde + postcard | — | Dış istemciler bağımlanır (ADR-0022); `lowmon-deck` yol bağımlılığı |
| `lowmon-core` (lib) | Kayıt formatı, kripto, config; `lowmon-proto`'yu yeniden dışa verir | — | Tüm exe'ler paylaşır |
| `lowmon-svc` | Toplayıcı, log yazıcı, alarm motoru, pipe sunucu | LocalService + servis SID'i | Windows servisi |
| `lowmon-deck` (lib) | Telefon/arayüz sunucusu: hub, TCP dinleyici (LAN + loopback), UDP keşif, Core Audio/SMTC/kilit, pipe köprüsü (ADR-0031) | — | `windows` crate (COM/WinRT); `lowdeck-proto` LowDeck'ten git rev |
| `lowmon-ai` (lib) | Claude abonelik kullanımı (5 sa oturum + hafta): Claude Code OAuth (+ yenileme) / sessionKey, WinHTTP, tempo seviyesi, limit CSV'si; Codex yerel JSONL (`~/.codex/sessions`); Antigravity (Gemini) yerel loopback RPC (`~/.gemini/antigravity/daemon/hub_*.json`, ADR-0064), yedek `agy usage` alt süreci (`agy` açıkken ya da Antigravity `Stop` hook'undan sonra bir kez, `refresh_sec` başına en çok 1, ADR-0065, ADR-0077); kaynak kapalıyken son değer (`ai\antigravity-last.tsv`); sorgu yalnız ilgili istemci açıkken (ADR-0032, ADR-0047) | — | `windows-sys` (WinHTTP, DPAPI, ToolHelp); Claude yanıtları ve kimlik dosyası JSON span tabanlı okunur (kimlik bayt-korumalı yamalanır); Codex, hook dosyaları ve token defteri `serde_json` |
| `lowmon-taskbar` (lib) | Taskbar'a gömülü renkli metin blokları (2 satır × N sütun hücre ızgarası; bloklar yan yana) (`Shell_TrayWnd` alt penceresi, GDI+); AI kullanımı, ileride trafik vb. (ADR-0032) | — | `windows-sys` (GDI+, WinEvent); katmanlı alt pencere için exe manifesti (supportedOS Win10) |
| `lowmon-tray` | Tray ikon, tooltip, alarm bildirimi; `lowmon-deck`'i ve AI işçisini süreç içinde çalıştırır | Kullanıcı | GUI framework yok |
| `lowmon-hook` | Claude Code (`~/.claude/settings.json`, snake_case) ve Antigravity (`~/.gemini/config/hooks.json`, camelCase; `PreToolUse` yalnız `ask_question` → `{"decision":"allow"}`, diğer `PreToolUse` araçlarında savunma `{"decision":"ask"}`, diğer olaylarda `{}`) hook komutu: stdin'den (ilk 8 KB + son 64 KB) olay adı, oturum kimliği, araç adı, proje adı, güvenli özet (`Bash`/`run_command` özeti, dosya adı, `Role`); bekleme (`AskUserQuestion`, `ask_question`, `Notification`) ve tur başı / sonu olaylarında pencere tutamacı (`hwnd`, ADR-0048, ADR-0051, ADR-0066); Claude `StopFailure` hata türü (`[a-z_]`) ve masaüstü oturum kimliği (`host`) → tray'e `WM_COPYDATA`, çıkar (ADR-0034) | Kullanıcı (Claude Code / Antigravity başlatır) | Yalnız `kernel32` + `user32`; sessiz, çıkış 0 |
| `lowmon-launch` (`LowMonitor.exe`) | Başlat menüsü başlatıcısı (ADR-0049, ADR-0053): tray yok / askıdaysa yalnız tray'i, tray sağlıklıysa arayüzü açar; LAN açıksa `lowmon-net`; servis durmuşsa uyarır; çıkar. Kurucu `{autoprograms}\LowMonitor` kısayolunu koyar. Uygulama simgesi `assets/lowmonitor.ico` exe kaynağında (ADR-0050) | Kullanıcı (Başlat menüsü) | Yalnız `windows-sys` |
| `lowmon-ui` | Grafikler, olaylar, geçmiş, süreçler (ADR-0031; eski LowDeck masaüstü) | Kullanıcı (asInvoker), tray'deki deck'e loopback | Slint (Royalty-free 2.0, README atfı) |
| `lowmon-sensors` (lib) | Servisin ölçmediği sensörler, tray içinde (ADR-0033): GPU % + °C (D3DKMT, ayrık GPU; uyurken sorgulanmaz: %0, °C yok, ADR-0091), disk aktif % (`IOCTL_DISK_PERFORMANCE`, ADR-0085), disk °C (`StorageDeviceTemperatureProperty`), CPU °C (ACPI termal bölge, PDH; yoksa servisin PawnIO Tctl okuması, ADR-0061; o da yoksa HWiNFO paylaşılan belleği, ADR-0048). Yalnız taskbar sistem bloğu açıkken okunur; geçmişe yazılmaz | — | `windows-sys` (D3DKMT, PDH, Ioctl, Memory) |
| `lowmon-gpu` | GPU / sıcaklık üreticisi (geçmiş + telefon; `lowmon-sensors`'ı kullanır) | Kullanıcı | **Sonra tasarlanacak** (ADR-0033 Faz 4) |
| `lowmon-net` | LAN veri yayıncısı (WebSocket), Mi Note 10 Lite vb. istemciler için | Kullanıcı | Bkz. §16 |

```
┌──────────────┐  named pipe (postcard)  ┌──────────────┐
│ lowmon-tray  │◄──────────────────────►│              │
│ + lowmon-deck│                         │  lowmon-svc  │──► %ProgramData%\LowMonitor\logs\*.lwm
│ (arayüz, tel)│                         │  (session 0) │      (XChaCha20-Poly1305 + zincir)
├──────────────┤                         │              │
│ lowmon-gpu   │───── producer ─────────►│              │
├──────────────┤                         │              │
│ lowmon-net   │◄──── subscriber ────────│              │──► WS (LAN) ──► telefon / diğer istemciler
└──────┬───────┘                         └──────────────┘
       │ ShellExecuteExW("runas")
       ▼
┌──────────────┐
│ lowmon-ui    │  yükseltilmiş kopya: --kill, --service-settings (ADR-0030)
└──────────────┘
```

---

## 3. Repo yapısı

```
LowMonitor/
├─ Cargo.toml                # workspace (10 crate + 3 araç)
├─ rust-toolchain.toml       # stable, msvc
├─ .cargo/config.toml        # target-feature=+crt-static
├─ crates/
│  ├─ lowmon-ai/             # Claude / Antigravity / Codex kullanımı, etkinlik, hook (ADR-0032/0034/0064–0067)
│  ├─ lowmon-core/           # crypto, codec, record, ipc, config, metrics
│  ├─ lowmon-deck/           # LowDeck hub, dinleyiciler, UDP keşif, Core Audio/SMTC (ADR-0031)
│  ├─ lowmon-net/            # LAN WebSocket/JSON API (ADR-0011/0012)
│  ├─ lowmon-proto/          # pipe protokolü ve metrik tipleri
│  ├─ lowmon-sensors/        # GPU (D3DKMT), disk °C, ACPI / PawnIO / HWiNFO CPU °C (ADR-0033/0048/0061)
│  ├─ lowmon-svc/            # Windows servisi, toplayıcılar, writer, retention, alarm, pipe
│  ├─ lowmon-taskbar/        # taskbar gömülü göstergeler ve etkinlik balonu (ADR-0032/0033/0066/0067)
│  ├─ lowmon-tray/           # tray ikonu, menü, AI/sistem işçisi, güncelleme, tanılama
│  └─ lowmon-ui/             # PC arayüzü (Slint + tiny-skia, ADR-0031/0054/0055)
├─ infra/diag-worker/        # tanılama raporunu alan Cloudflare Worker (ADR-0076)
├─ docs/
│  ├─ kararlar/              # mimari karar kayıtları (özet: §14)
│  ├─ devlog/                # günlük gelişim kaydı (YYYY-MM-DD.md; eskiler aylık)
│  ├─ olcumler/              # performans/soak ölçümleri
│  ├─ referans/              # araştırma ve inceleme notları
│  ├─ destek/                # uzak PC için salt okunur tanılama betiği
│  ├─ rules/                 # modül kuralları
│  └─ spesifikasyon.md       # bu dosya
├─ installer/                # Inno Setup kurucusu (ADR-0038/0058)
├─ scripts/                  # kurulum, ikon, soak betikleri
└─ tools/
   ├─ lowmon-hook/           # Claude Code / Antigravity hook ileticisi (ADR-0034/0066/0067)
   ├─ lowmon-launch/         # Başlat menüsü başlatıcısı: LowMonitor.exe (ADR-0049)
   └─ lwm-dump/              # debug: log segmentini çözüp CSV'ye döken CLI (admin)
```

### Derleme profilleri

Bağımlılık sürümleri ve profiller tek yerde: kökteki `Cargo.toml` (`[workspace.dependencies]`, `[profile.*]`).

| Profil | Kullanım | Ayar |
|---|---|---|
| `release` | servis, tray, araçlar | `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip` |
| `release-ui` | `lowmon-ui` | `release` + `opt-level = "s"` (ölçüm 2026-11-16: 10,52 → 8,90 MB) |

---

## 4. lowmon-svc — Veri toplama

| Metrik | API | Periyot | Tahmini maliyet |
|---|---|---|---|
| CPU toplam + çekirdek | `NtQuerySystemInformation(SystemProcessorPerformanceInformation)` | 1 s | ~5 µs |
| RAM, commit, cache | `GetPerformanceInfo` | 1 s | ~5 µs |
| Disk okuma/yazma | `DeviceIoControl(IOCTL_DISK_PERFORMANCE)` → `\\.\PhysicalDriveN` | 1 s | ~10 µs/disk |
| Ağ rx/tx | `GetIfEntry2` (aktif arayüz indeksleri cache) | 1 s | ~10 µs/arayüz |
| Top-N süreç | `NtQuerySystemInformation(SystemProcessInformation)` | 5 s | ~1–3 ms |

**Uygulama kuralları**
- Disk ve arayüz listesi başlangıçta çıkarılır; `WM_DEVICECHANGE` yerine 60 örnekte bir yeniden keşif (servis penceresiz; `interval_ms = 1000` iken 60 s). Disk handle'ı saklanmaz, her okumada açılıp kapanır: açık kalırsa Windows "Güvenle kaldır"ı reddeder.
- `SystemProcessInformation` buffer'ı gereken boyuta göre ayrılır: `STATUS_INFO_LENGTH_MISMATCH` gelirse bildirilen boyutun ×1.25'i, küçültülmez.
- Top-N: CPU delta'sı için `pid + CreateTime` anahtarlı küçük hash map; ölen süreçler her taramada temizlenir.
- Tüm hesaplar delta tabanlı; ilk örnek atılır.

**Zamanlama ve güç**
```rust
// Kavramsal akış
let timer = CreateWaitableTimerExW(None, None, 0 /*auto-reset*/, TIMER_ALL_ACCESS)?;
SetWaitableTimerEx(timer, &due, interval_ms, None, None, None, 100 /*TolerableDelay ms*/)?;
// EcoQoS
let state = PROCESS_POWER_THROTTLING_STATE {
    Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    StateMask:   PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
};
SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &state, size_of_val(&state))?;
SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS)?;
// Döngü: WaitForMultipleObjects([timer, stop_event]) → collect → encode → (60 örnekte bir) flush
```

---

## 5. Log formatı (`.lwm`)

### 5.1 Genel
- Günlük segment: `%ProgramData%\LowMonitor\logs\YYYY-MM-DD.lwm`, append-only.
- 60 örnek = 1 blok → dakikada 1 yazma.
- Her blok **XChaCha20-Poly1305** ile şifreli (192-bit rastgele nonce → nonce çakışma riski pratikte yok).
- **Hash zinciri:** her bloğun AAD'si = önceki bloğun tag'i + blok indeksi. Blok silme, sıra değişimi, araya ekleme, bit flip → doğrulamada yakalanır.

### 5.2 Anahtar yönetimi
> **Güncel (ADR-0016):** anahtarı kurulum değil, servis ilk açılışta LocalService DPAPI'siyle üretir; Administrators'ın key.bin'e erişimi yok, yalnızca silebilir (`--purge`).

- Servis ilk açılışında 32 B master key (`getrandom`) → `CryptProtectData` (LocalService DPAPI) → `%ProgramData%\LowMonitor\key.bin`.
- `key.bin` ACL: sadece `NT SERVICE\LowMonitor` okuma; Administrators **yok** (log okumak için servis üzerinden geçilir).
- Segment anahtarı: `HKDF-SHA256(master, salt = header.salt, info = "lwm-seg-v1")`.

### 5.3 Dosya düzeni
```
Header (64 B, düz metin, ilk bloğun AAD'sine dahil)
  magic        [u8;4]  = "LWMN"
  version      u16     = 1
  flags        u16
  segment_id   u64     (monoton, state dosyasında tutulur)
  created_unix u64
  interval_ms  u32     (segment açılışındaki aralık, bilgi; çalışırken değişebilir — ADR-0027)
  schema_hash  u32     (kayıt şeması değişince değişir)
  salt         [u8;16]
  reserved     [u8;16]  (alanlar 48 B; 64 B için 16 — 2026-11-14 düzeltme)

Block (tekrarlanır)
  len          u32     (nonce + ciphertext + tag)
  nonce        [u8;24]
  ciphertext   [u8;len-40]
  tag          [u8;16]

Seal block (segment kapanırken, kayıt tipi 0xFF)
  block_count, sample_count, son zincir tag'i
```

### 5.4 Blok içi kayıt tipleri (şifre çözülmüş)
| Tip | Kod | İçerik | Kodlama |
|---|---|---|---|
| Sample | 0x01 | ts, cpu_total, cpu_core[n], ram_used, commit, cache, disk[i].r/w, net[i].rx/tx | ts delta + zigzag varint delta |
| TopN | 0x02 | (dict_id, pid, cpu ‱, ws_kb) × N | varint |
| Event | 0x03 | kind (AlarmRaise/AlarmClear/System), name (ProcDict id), değer (zigzag) — ADR-0028, SCHEMA 2 | varint |
| ProcDict | 0x04 | dict_id → exe adı (segment başına bir kez) | UTF-8 |
| Gap | 0x05 | servis duraklatıldı / uyku / boot | ts aralığı |
| Seal | 0xFF | bkz. 5.3 | — |

**Çözünürlükler:** CPU `u16` (0.01 %), çekirdek `u8` (0.5 %), bellek KB, disk/ağ byte/s.

### 5.5 Boyut ve saklama
| Yaş | Çözünürlük | Boyut |
|---|---|---|
| 0–7 gün | 1 s ham | ~2.5 MB/gün → ~18 MB |
| 8–30 gün | 1 dk (min/avg/max) | ~100 KB/gün → ~2.5 MB |
| > 30 gün | Silinir | — |
| **Toplam** | | **~20 MB** |

- Downsample her gün 03:00, `THREAD_PRIORITY_IDLE` thread'de; çıktı yeni zincirli segment, eski ham segment doğrulandıktan sonra silinir.
- Silme ve özetleme yapılmaz (ADR-0073): `config.toml` okunamıyor / hatalı / boşken.
- Saat ileri kaçmış olabilir: kayıtlar arasında saklama süresinden (en az 30 gün, ADR-0074) büyük boşluk varsa ve sonrasında 7 günlük kayıt yoksa yaş, boşluktan önceki son güne göre ölçülür (ADR-0102).

### 5.6 Dayanıklılık ve bilinen sınırlar
- `SERVICE_CONTROL_PRESHUTDOWN` ve `STOP`'ta tampon flush + Seal → kayıp yok.
- Çökmede en fazla 60 örnek kayıp (`interval_ms = 1000` iken 60 s); açılışta mühürsüz segment doğrulanır, `Gap` kaydıyla devam edilir.
- **Sınır:** Açık (mühürsüz) segmentin *son* blokları silinirse tek başına tespit edilemez.
  - Önlem: zincir başı (son tag + blok sayısı) `state.bin`'e yazılır (ACL kök klasörden kalıtılır: yalnız servis ve SYSTEM yazar); tutarsızlık açılışta `Event` olarak loglanır.
- `state.bin` segmentte bulunandan çok blok doğrulamışsa dosya kırpılmaz, `.lwm.bad-N` olarak karantinaya alınır (ADR-0102).
- Blok `state.bin`'den önce diske zorlanır. Saat 1 saatten fazla geri alınırsa doğru günün segmentine dönülür (ADR-0073).

---

## 6. IPC — `\\.\pipe\LowMonitor`

### 6.1 Güvenlik
- `CreateNamedPipeW` + `PIPE_REJECT_REMOTE_CLIENTS`.
- SDDL: `D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;0x12019b;;;IU)` → SYSTEM/Admin/sunucu tam, interaktif kullanıcı okuma + FILE_WRITE_DATA (instance açamaz); ağ yok. İlk instance `FILE_FLAG_FIRST_PIPE_INSTANCE` (ADR-0018).
- Yetki kontrolü komut bazında: `ImpersonateNamedPipeClient` → `CheckTokenMembership(BUILTIN\Administrators)` → `RevertToSelf`.

### 6.2 Çerçeve
- `u32 LE uzunluk | postcard payload`, maks. 1 MB çerçeve; aşan bağlantı kapatılır.
- İlk mesaj `Hello { proto_version, role }` değilse bağlantı kapatılır.

### 6.3 Mesajlar
| Yön | Mesaj | Yetki |
|---|---|---|
| C→S | `Hello { proto, role: Viewer \| Tray \| Producer }` | Herkes |
| C→S | `Subscribe { channels, rate_ms }` / `Unsubscribe` | Herkes |
| C→S | `QueryRange { from, to, resolution: Raw \| Minute }` (Top-N dönmez, ADR-0020) | Herkes |
| C→S | `QueryEvents { from, to }`: yalnız `RangeItem::Event` (`Range` + `Ack`), PC arayüzü Olaylar ekranı (LowDeck ADR-0003) | Herkes |
| C→S | `Control(Pause \| Resume \| ReloadConfig)` — ayar değişikliği = Admin `config.toml` yazar + `ReloadConfig`; `interval_ms` dahil çalışırken uygulanır (ADR-0027) | Admin |
| C→S | `Export { from, to }` (yalnız CSV) | Admin |
| C→S | `QueryNet`: süreç başına ağ baytı; ilk istek ETW dinlemesini açar, bağlantı kapanınca durur (ADR-0095) | Herkes |
| S→C | `Sample`, `TopN`, `Event`, `Alarms` (CH_EVENT = 4 aboneliğinde aktif liste, `Ack`'tan önce), `RangeChunk` (Export), `Range` (QueryRange, Event dahil), `Net` (QueryNet), `Ack`, `Error { code }` — ADR-0028 | — |

- Abone yoksa canlı mesaj serileştirilmez bile.
- `Producer` rolü ayrılmıştır ama veri gönderme mesajı yoktur; `lowmon-gpu` ile tasarlanacak (§15).
- `QueryRange` sonucu ≤ 64 KB'lık `Range(Vec<RangeItem>)` çerçeveleriyle akıtılır, `Ack` ile biter (ADR-0020). Export CSV'si `RangeChunk` ile.

---

## 7. Alarmlar

```toml
# %ProgramData%\LowMonitor\config.toml
[sampling]
interval_ms = 1000
topn_every  = 5
topn_count  = 5

[retention]
raw_days    = 7
total_days  = 30

[events]
uac = false   # güvenlik istemleri: UAC → "uac", güvenlik duvarı izni → "firewall" alarmı (ETW, ADR-0037)

[[alarm]]
id       = "cpu_high"
metric   = "cpu.total"
raise    = { above = 90.0, for_s = 30 }
clear    = { below = 80.0, for_s = 10 }

[[alarm]]
id       = "ram_high"
metric   = "mem.used_pct"
raise    = { above = 90.0, for_s = 60 }
clear    = { below = 85.0, for_s = 30 }
```

- Değerlendirme her tick'te, histerezis + süre sayacı (durum makinesi: `Normal → Pending → Raised → Clearing → Normal`); süre örnek ts'iyle ölçülür, tick sayılmaz; ölçümsüz geçen süre eklenmez.
- Metrikler, `device` seçimi (disk no / arayüz takma adı), gap/pause ve ReloadConfig davranışı, Event kapsamı (alarm + sistem olayları): [ADR-0028](kararlar/ADR-0028-alarm-ve-event.md).
- Raise/Clear → `Event` kaydı + pipe üzerinden tray'e push.
- `[events] uac = true`: `consent.exe` açıkken `uac`, `PickerHost.exe` (güvenlik duvarı izni penceresi) açıkken `firewall` alarmı (Raise/Clear, aktif listede); ETW Kernel-Process, polling yok, kapalıyken oturum açılmaz; `ReloadConfig` ile açılıp kapanır, `lowmon-ui` servis ayarlarında onay kutusu; açık istem süreçleri her tick'te denetlenir, ölen süreç kapanış sayılır (ETW bitiş olayı kaybolsa da; ADR-0056); açılamazsa `uac_unavailable` sistem olayı ([ADR-0037](kararlar/ADR-0037-uac-istemi-etw.md)). Yalnız bildirim, telefondan onay yok.
- Servis session 0'da → bildirimi **tray** gösterir: `Shell_NotifyIconW(NIM_MODIFY, NIF_INFO)` (Win10/11'de toast olarak görünür, WinRT gerekmez).

---

## 8. lowmon-tray

- `windows-sys` + gizli üst düzey pencere + `Shell_NotifyIconW` (ADR-0018).
- 16×16 ikon: CPU/RAM çift çubuk (uygulama paleti: tema rengi, ≥%75 amber, ≥%90 kırmızı), `CreateDIBSection` + `CreateIconIndirect`, 2 s'de bir güncelleme.
- Tooltip: `CPU 12% · RAM 58% · ↓1.2 MB/s · 📱 telefon · ⚠ alarmlar · AI %33/%68` (telefon yalnız bağlıyken, AI yalnız veri varken).
- "Arayüzü aç" → tray ile aynı klasördeki `lowmon-ui.exe` (ADR-0031; `UiExe` kaydı kullanılmaz). Exe yoksa pasif, etiket nedeni söyler.
- Sağ tık menü (ADR-0088, alt menü yok): Arayüzü aç (kalın), Süreçler, AI panosu | Taskbar: sistem göstergesi, Taskbar: AI göstergesi, Alarmları 1 saat sustur, Aktif alarmları kapat (yalnız alarm varken) | AI hata satırı + şimdi yenile (yalnız hata varken) | Güncelle: vX.Y.Z (yalnız yeni sürüm varken), Ayarlar…, Çıkış. Diğer tüm ayarlar arayüzün Ayarlar sayfasında. `lowmon-ui.exe` yoksa pencere satırları yerine ayar klasörü, tanılama raporu, ayarları yeniden yükle, Windows ile başlat, (AI) Claude hook'ları ve sessionKey, GitHub'dan güncelle. Kalın satır sol tık ayarını izler.
- Sol tık (ADR-0087, ADR-0100): Ayarlar > Genel'den seçilir: arayüzü aç, Süreçler (varsayılan), AI panosu, menüyü aç, hiçbir şey (`tray.toml` `left_click`). Arayüz yoksa menü açılır.
- Süreçler ölçüleri ve iki GPU (ADR-0089): tabloda G/Ç ve GPU sütunları, üstte sabit genişlikli hücrelerde sistem toplamları (CPU, GPU, bellek, diske taşan bellek, disk, ağ, pil; pil doluyken işlemci gücü W; dar pencerede diske taşan ve pil gizlenir, ADR-0100); ayrıntıda dosya konumunu açma; Geçmiş ▸ GPU ve Canlı ▸ GPU hibrit sistemde ayrık + tümleşik (Canlı'da tümleşiği arayüz okur, ADR-0099). Uygulama başına son 24 saatin ağ toplamı Windows kaydından okunur, yalnız sekme açıkken (ADR-0094). Süreç başına anlık ağ hızı servisten `QueryNet` ile (ETW Kernel-Network, yalnız sorulurken), G/Ç sütununda hızın altında başlangıçtan beri yazılan toplam (ADR-0095).
- Dil (ADR-0032 "Dil kapsamı"): `ai.toml` `language = "en"` / `"tr"` tray menüsünü, bildirimleri, taskbar metnini ve `lowmon-ui`'ı birlikte seçer; varsayılan `tr`.
- Sistem ızgarası (`lowmon-sensors` + `lowmon-taskbar`, ADR-0033): taskbar'da bildirim alanının hemen solunda 2 × 4 hücre (en solda çekirdek çubukları, ADR-0097, 0098, 0099): `CPU: 15 %  GPU: 0 %  MEM: 88 %  ↑: 0.67 KB/s` / `CPU: 63 °C  GPU: 44 °C  DISK: 12 %  ↓: 22.6 KB/s`. CPU %, MEM, ağ servisten (pipe `Sample`; CPU % taskbar, simge ve ipucunda tray'e gelen son 3 örneğin, ≈ 5 sn, ortalaması, ADR-0096); GPU, disk aktif % (en meşgul disk) ve sıcaklıklar tray'de `lowmon-sensors` ile (2 s; disk °C 30 s). Renk beş ton, gri / beyaz / sarı / turuncu / kırmızı (ADR-0097): % 15 / 60 / 75 / 90 (MEM 60 / 70 / 75 / 90); CPU-GPU °C 60 / 70 / 80 / 90; disk °C 45 / 50 / 55 / 65; ağ ≥ 100 KB/s beyaz, ≥ 10 MB/s sarı; eşiğin 3 altına inmeden ton düşmez; veri yok `—` gri. Çekirdek çubukları en çok 16, yükten büyüğe, 3 örnek ortalaması (`[sys] cores`). Hibritte GPU sütunu çalışan kartı gösterir (tümleşik `GPU`, ayrık `dG` %; ayrığa hemen, tümleşiğe ≈ 6 s sonra), alt satır `GPU`: ayrık kartın °C'si ya da `uyku` (ADR-0098, 0099). Sol tık `lowmon-ui`, sağ tık tray menüsü. Ayar `taskbar.toml` `[sys]` (`enabled`, `cpu_temp`, eşikler, görünen hücreler `show_*`: sütun çiftleri CPU %/°C, GPU %/°C, MEM/HDD, ↑/↓, ADR-0053); kök `font_pt` (tray Göstergeler ▸ Boyut: 8 / 9 / 10,5 / 12); kapalıyken sensör okunmaz. Uyku ve ekran değişiminde bloklar taskbar'dan sökülür, uyanıştan 5 s / son değişimden 3 s sonra geri kurulur (ADR-0053). Monitör: varsayılan `[sys] monitor = "other"` → ikinci monitör takılıysa (ve taskbar'ı varsa) ızgara oradadır, yoksa AI bloğunun sağında; `[sys]` / `[ai]` `monitor` = `primary` / `left` / `right` / `other`. AI bloğu ortak `monitor` ayarındaki taskbar'da (`[ai] enabled`).
- AI kullanımı (`lowmon-ai` + `lowmon-taskbar`, ADR-0032, ADR-0064, ADR-0065, ADR-0066): taskbar'da bildirim alanının solunda `%33 · 4s` / `%68 · 3g` (üst kısa, alt uzun pencere; ADR-0079; Codex etkinliği `~/.codex/hooks.json` hook'undan, simge Claude gibi sarı yanıp söner; `[ai] long_lines` ile `S %33 · 4s16dk`; hook'lar yeni exe'nin ilk açılışında seçili sağlayıcılara kendiliğinden yazılır, ADR-0080; OpenCode çalışırken en dış uçta geçici simge, `~/.config/opencode/plugins/lowmon.js`, ADR-0081); renk tempo/eşik seviyesi (turuncu uyarı, kırmızı kritik, gri eski). Veri hiç yoksa gri `S —` / `W —` (ADR-0045); yalnız `[ai] enabled = false` gizler. Codex kotası (ADR-0101): en yeni 7 gün klasöründeki oturum dosyalarından satır `timestamp`'i en yeni olan kayıt (dosya zamanı yalnız yedek: açık dosyanınki donar), yalnız `limit_id` yok ya da `codex`; süresi dolan pencere `↻` (ölçüm değil, renk / telefon / AI sekmesinde yok sayılır); blok yalnız kayıt 60 dk'dan eski ve kısa pencere yenilenmişse solar. Sol tık raporu açar (`lowmon-ui` AI sekmesi), sağ tık tray menüsü. Ayar `ai.toml` + `taskbar.toml` (`monitor`, `antigravity_gemini`, `antigravity_claude_gpt`, `rotate_sec`, boşluk, yazı tipi); log `deck.log` (`ai:` öneki). Claude hesabı (ADR-0052): gösterge son `UserPromptSubmit`'in org'unu (`CLAUDE_CODE_ORGANIZATION_UUID`, hook `org` alanı) izler; kimlik dosyaları varsayılan + `%USERPROFILE%\.claude-<ad>\.credentials.json`, her token'ın org'u `oauth/profile`'dan; değişken yoksa (terminal) `CLAUDE_CONFIG_DIR` klasör adı `ai\accounts.txt`'te aranır (ADR-0075); uyan giriş yoksa gri `—`; aktif hesap `ai\account.txt`'de kalıcı; ek girişlerin CSV'si `usage-YYYY-MM-<org8>.csv`.
- Simge sayaçları (ADR-0082): her AI simgesinin üstünde süren / soru bekleyen / tıklanmamış biten oturum sayısı; 0 gizli.
- Sistem göstergesi hücre sırası (ADR-0083): `[sys] order`; Ayarlar'da sürükle-bırakla yer değiştirilir, hücreye tıklayınca açılır / kapanır (ADR-0092). 9. yuva yedektir (çizilmez); varsayılanı disk °C (ADR-0085).
- AI etkinlik balonu (ADR-0034, ADR-0051, ADR-0066, ADR-0070): AI bloğunun üstünde `Thinking…` / araç adı / `Waiting for input` (turuncu) / `API error` · `<araç>: failed` (kırmızı) / `Done`. İki ayrı balon (ADR-0070): "çalışıyor" (fareyi geçirir) ve dikkat isteyen (bekliyor > hata > bitti; tıklanır), her biri kendi oturumunun hesap bloğunda; çakışırlarsa dikkat isteyen üstte, alttakini iki yönde izler (imleç üstündeyken inmez). Claude Code'un başlattığı `agy` normal bitince balon bırakmaz (ADR-0078). Başlık gerçek proje adı, çok hesapta sağ üst köşede hesap harfi (ADR-0071). "Çalışıyor" balonu 10 s değişmezse solar; "bekliyor", "bitti", "hata" tıklanana dek kalır (ADR-0060). Simge durumu gösterir: Claude çalışıyor sarı ↔ metin rengi (2 s tur, 5 renk kademesi, ≈ 4 çizim/s), Antigravity çalışıyor logo renklerinden 16 adımlı 4-renk dalgası (2 s tur, 8 faz = 4 çizim/s; 125 ms zamanlayıcı yalnız çalışırken, ADR-0072; 5 dk girdi yoksa animasyon durur, zamanlayıcı 1 s, ADR-0075); bekliyor turuncu, hata kırmızı, bitti yeşil; etkinlik yokken veri durumu rengi. Kaynak Claude Code (`~/.claude/settings.json`) + Antigravity (`~/.gemini/config/hooks.json`) hook'ları → `lowmon-hook.exe` → `WM_COPYDATA` (tray hook iletisi sınırı 4096 bayt, ADR-0067); yoklama yok. Hook'lar menüden veya Ayarlar'dan yazılır (`.lowmon-backup` ile); kuruluysa ve olay listesi eskiyse tray açılışta kendi girdilerini yeniler (ADR-0051, ADR-0066). Yan yana modda balon etkin kaynağın bloğunun üstünde açılır. Kurulumdan sonra 10 s'lik deneme balonu. Balon zemini yarı saydam (`[ai] bubble_transparency`, %0–90, varsayılan 45; ADR-0069); çalışırken üzerine gelince balonun tamamı ~%20 opaklığa ~200 ms'de yumuşakça iner (imlece `TIMER_BLINK` tikinde bakılır), bekliyor / bitti / hata'da saydamlaşmaz ve zemini varsayılandan şeffaf olmaz. Bekliyor / bitti / hata durumunda tıklanabilir, çalışırken fareyi geçirir (ADR-0056). Balona ya da balon görünürken AI bloğuna sol tık o oturumun penceresini öne getirir, Claude masaüstü oturumuysa `claude://code/continue?session=local_…` ile oturumu açar (oturum ek masaüstü profilindeyse, `%APPDATA%\Claude-*` ya da MSIX kurulumunda `%LOCALAPPDATA%\Packages\Claude_*\LocalCache\Roaming\Claude-*`, bağlantı `claude-desktop.exe --user-data-dir` ile o profile; ADR-0060), "bitti" / API hatası kaydını kapatır, araç hatasında oturumu "çalışıyor"a döndürür; gizli balon tıkla kapanmaz (ADR-0048, ADR-0051, ADR-0053, ADR-0101). Balonlar tam ekranda gizlenir: balon varken 1 s'de bir ön plan penceresi ve bloğun ortasını örten pencere bloğun monitörünü tümüyle kaplıyor mu (masaüstü, büyütülmüş, tıklamayı geçiren ve gizli pencereler sayılmaz) ve Windows sunum ayarı açık mı diye bakılır. Arka plan işi (ADR-0101): Claude `Stop`'un `background_tasks` listesinde süren iş varsa satır `Bitti · N arka planda`, altında ilk işin açıklaması (komut gönderilmez); geç gelen araç sonu olayı "bitti" / API hatasını geri çevirmez. `taskbar.toml` `[ai] bubble`, `bubble_pt` (balon yazı boyu; yoksa `font_pt`). Ayrıntılı balon (`[ai] bubble_verbose`, varsayılan kapalı, Ayarlar ▸ Taskbar göstergeleri; ADR-0067): 4 satır proje / durum / `Adım n/m · metin` / araç ayrıntısı ya da düşünürken `son: araç · ayrıntı`. Plan adımı `lowmon-hook`'un yalnız `PreToolUse`'ta okuduğu `mcp__ccd_turn__update_plan` (`items`, `start`, `advance`) ve `TodoWrite` (`todos`) girdisinden gelir (en çok 20 adım, adım ≤ 120 bayt ham); liste ve geçerli adım tray'de oturum başına tutulur, turlar arasında korunur, `SessionEnd` ile düşer. Adım değişince daktilo (4 kare), 32 karakterden uzun adım 1 s durup iki tur kayar, sonra kesik durur (ADR-0075); kare 250 ms, yalnız çalışırken `TIMER_BLINK` tikinde (≤ 4 balon çizimi/s, metin değişmezse çizim yok); bu görünümde "çalışıyor" balonu solmaz, kayarken genişliği daralmaz. Antigravity'nin tanınmayan araçlarının adı ve argüman adları (değerler değil) tray log'una süreç başına bir kez yazılır (Faz 2 verisi). Ayrıntılı balon ayrıca (ADR-0101): süren alt ajanlar (`2 alt ajan · açıklama`; `[ai] bubble_agents = "count"` yalnız sayı), 30 s'yi aşan aracın süresi (dakika), izin beklerken aracın adı; açık aracı olan oturum 10 dk yerine 60 dk'da düşer. Oturum paneli (ADR-0068 Faz 2): fare AI bloğunda 200 ms durunca balonların yerine açılır, bloktan ve panelden çıkınca kapanır; bütün açık oturumlar + en yeni 3 biten, satırda durum, plan adımı, süre, hesap harfi, altında alt ajanlar; satıra tık oturumu açar ve "bitti" / hata kaydını kapatır (fare üstündeyken süre yerine ne yapacağı yazar); zemin opak, durum renk ve şekille ayrılır, en çok 10 oturum; `bubble = false` ya da tam ekranda açılmaz; zamanlayıcı (100 ms imleç, 1 s içerik) yalnız açıkken. AI sorgu hatası tray tooltip'inde `⚠` ile, blok simgesi turuncu; OAuth giriş hatasında menüde "terminalde `claude` çalıştırın" ipucu.
- Telefon sunucusu (`lowmon-deck`, ADR-0031): ayar `%APPDATA%\LowMonitor\deck.toml` (ilk açılışta LowDeck `agent.cfg`'den taşınır), log `deck.log`. Port kullanımdaysa tray çalışır, telefon pasif (menüde neden). PC'nin adresi değişince dinleyici yeni adreste yeniden açılır; durdurma `CancelIoEx` ile, en çok 2 s (ADR-0075). Bir adresten 60 s'de 5 hatalı anahtar gelirse süre dolana dek kabul edilmez (ADR-0102). Medya/ses kontrolü yalnız telefondan (ADR-0031 §6). AI kullanımı `TOPIC_AI` ile telefona ve `lowmon-ui`'a gider (son durum önbellekli, değişince push; ADR-0032). Telefondan güç komutları (uyku / kapat / yeniden başlat, 10 s iptal edilebilir geri sayım; `deck.toml` `power`, varsayılan açık; UAC yok, `SeShutdownPrivilege`; ADR-0044).
- Taskbar tekerleği → ses (`lowvolume` git bağımlılığı, ADR-0039): imleç taskbar üstündeyken tekerlek `VK_VOLUME_UP/DOWN` gönderir (Windows yerel göstergesi, adım %2), olay yutulur. Hook + worker lowvolume'un kendi thread'lerinde. Ayar `%APPDATA%\LowMonitor\lowvolume.toml`. Ayarlar > Ses: durum, etkin, ayar dosyasını aç, yeniden yükle (ADR-0088). Standalone `lowvolume.exe` çalışıyorsa (mutex `Local\LowMonitor.Volume`) tray hook kurmaz, menüde neden; "Yeniden yükle" yeniden dener.
- Servis yoksa ikon gri, 10 s'de bir yeniden bağlanma denemesi.
- Tanılama ▸ (ADR-0043, ADR-0076): rapor oluştur, geliştiriciye gönder (hesap gerekmez; Not Defteri'nde gösterilir, onayla HTTPS `POST`), log klasörü. Rapordan token satırları çıkarılır; kullanıcı adı, IP adresleri ve Claude hesap kimliği maskelenir.
- Otomatik başlatma: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.

---

## 9. Arayüz (`lowmon-ui`)

> **ADR-0019 → ADR-0029 → ADR-0031:** UI Slint ile, bu repoda `lowmon-ui` (eski LowDeck masaüstü). Veriyi tray'deki `lowmon-deck` üzerinden alır (loopback, `lowdeck-proto`); port + token `deck.toml`'dan. Servis pipe'ına doğrudan yalnız iki iş için bağlanır: Süreçler açıkken süreç başına ağ hızı (`QueryNet`, ADR-0095) ve yükseltilmiş kopyada `ReloadConfig` (ADR-0030). Medya/ses kontrolü yok, yalnız izler (ADR-0031 §6).

> **ADR-0054:** Slint kalır; sol gezinme menüsü (Canlı, Olaylar, Geçmiş, Süreçler, AI; altta Ayarlar; pencere ≥ 900 px etiketli 140 px, altında 48 px simge rayı; menü üzerinde tekerlek = önceki / sonraki sekme; `Ctrl+1…6` sekme, `Ctrl+F` arama, `Esc` geri / panel kapat), Fluent renkleri sistem teması + vurgu renginden, Segoe Fluent Icons. Grafikler Rust'ta tiny-skia ile fiziksel piksel boyutunda çizilir. Liste modelleri yerinde güncellenir. Pencere boyutu, konumu ve son sekme kapanışta `%LOCALAPPDATA%\LowMonitor\ui-state.txt`'e yazılır (yönetici kopyası yazmaz).
> **ADR-0084:** menü sırası Canlı, Geçmiş, Süreçler, AI (altta Ayarlar); Olaylar sağ üstteki zilde. AI sayfası alt sekmesiz tek panodur (sağlayıcı ve aralık süzgeci, `lowmon-ai::ledger`). Aşağıdaki numaralar menü sırası değildir.

**Ekranlar.** Menünün altında bağlantı noktası (yeşil / sorunda turuncu / ilk bağlantı sürerken gri). Uyarılar başlık satırında, zilin solunda; sayfayı kaydırmaz, uzun metin kısalır (ADR-0103): bağlantı sorunu (arka plan uygulaması kapalıysa "Başlat") ve aktif alarm (Olaylar hariç tüm sekmelerde; tıklayınca Olaylar, ✕ aktif alarmları listeden kaldırır, ADR-0056). Bağlantı kopukken arayüz 2 s'de bir denetler; arka plan uygulaması açılınca ya da port / anahtar değişince hemen yeniden bağlanır.
1. **Canlı:** CPU toplam (+ çekirdek sayısı) + CPU °C, GPU % + °C, RAM (kullanılan / toplam), disk (+ en sıcak disk °C), ağ (son 5 dk). 5 kart: CPU / GPU / bellek / disk / ağ; sıcaklık ilgili kartta (değer + çizgi), ayrı sıcaklık kartı yok; ortak imleç tüm kartlarda o anın kutucuğunu (değer + sıcaklık) gösterir. Arayüz açılınca ve küçültmeden dönünce son 5 dk servis kaydından doldurulur (tek sorgu; diske henüz yazılmamış ≤ 60 örnek için 65 s sonra bir kez daha; kayıttaki sıcaklık / GPU dakikalık ortalama olduğundan yalnız boşluğa konur); o sırada kartlarda iskelet durur, veri kesilirse son grafik soluk kalır ve son örneğin saati yazar (ADR-0103); karta tık Geçmiş'te aynı metriği büyük açar. Sıcaklık/GPU tray sensörlerinden deck `TOPIC_SENSORS` ile (ADR-0033 Faz 4a). — ilk teslimat. Üstte AI kota kartları (AI sekmesindekiler; tıklayınca AI sekmesi), altında tüketim hızı ve okuma notu (ADR-0093; kota kartı varken yeri hep ayrılır, veri yoksa boş kalır, ADR-0103).
2. **Olaylar:** `CH_EVENT` canlı + `QueryRange` `RangeItem::Event` geçmişi (son 24 sa); aktif alarm kartları, filtre + arama; her olayın altında okunur açıklama (sistem olayları adına göre, alarm metrik önekine göre).
3. **Geçmiş:** zaman aralığı → `QueryRange`, otomatik çözünürlük (aralık > 6 saat → 1 dk; nokta aralığı 1 dk'nın altına inmez), en geniş 30 gün; aralık çipleri, kaydırma, tekerlekle yakınlaştırma, kartlarda ortak imleç (kutucuk: zaman, değerler, sıcaklık), karta tık = büyüt, başlıktan sürükle = sırala (ADR-0093). Sorgu sürerken önceki grafik soluk ve kendi ekseniyle kalır, ilk açılışta iskelet görünür (ADR-0103). CPU °C, GPU % + °C, disk en yüksek °C tray'in dakikalık dosyasından (`%LOCALAPPDATA%\LowMonitor\sensors.bin`, 7 g halka, ort + max; ADR-0035).
4. **Süreçler:** `lowmon-ui` süreçleri kendisi tarar (2 s, yalnız sekme açıkken; Top-N kullanılmaz); ada göre gruplu tablo, satırda bilgi (ayrıntı paneli: yol, komut satırı) ve sonlandır düğmeleri, grup başlığında hepsini sonlandır (§10, ADR-0030, ADR-0057).
5. **AI:** tek pano (ADR-0084). Üstte sağlayıcı (Claude, Codex, Antigravity, OpenCode) ve aralık (24 sa / 7 g / 30 g) süzgeci; Claude seçiliyken hesap süzgeci. Kota kartları, yığılmış harcama sütunları, proje ve model sıralaması, gün × saat ısı haritası, en pahalı oturumlar; sütun, proje ya da modele tık süzer, oturuma tık ayrıntısını açar. Token verisi yerel dosyalardan (`lowmon-ai::ledger`), kotalar sağlayıcıya göre §2'deki kaynaklardan; hepsi arka iş parçacığında okunur, token satırları diskte önbelleklenir, yüklenirken iskelet görünür (ADR-0093). `lowmon-ui --ai` bu sekmeyle açar.
6. **Ayarlar:** kategoriler Genel, Taskbar göstergeleri, AI kullanımı, Telefon, Ses tekerleği, Servis, Güncelleme ve tanılama. Tray'in tuttuğu ayarlar ve eylemler `WM_APP + 13` komutuyla (menüyle aynı ID), durum `WM_APP + 14` ile istenen `%LOCALAPPDATA%\LowMonitor\tray-status.txt`'ten (ADR-0055); tray kapalıysa pasif. Durum sayfa açılınca, komuttan 0,5 s sonra, pencere odak alınca ve güncelleme sürerken 1 s'de bir istenir. Dosya formu: kullanıcı dosyaları `ai.toml` (dil, sorgu aralığı, kimlik, rapor oturumu, CSV, tüm Claude hesapları), `taskbar.toml` (monitör, yazı boyutu, AI / sistem bloğu, monitörleri, balon, `rotate_sec`, `antigravity_gemini`, `antigravity_claude_gpt`, CPU °C, eşikler), `deck.toml` (bind, port). AI kullanımı kategorisinde ayrıca `Antigravity` grubu (canlı durum, havuz anahtarları, hook kur/kaldır) bulunur. Yalnız değişen anahtar yazılır (`toml_edit`, yorum + sıra korunur); sonuç dosyanın ayrıştırıcısından geçmezse yazılmaz; kaydedince tray'e `WM_APP + 6` (bit 0 ai + taskbar, bit 1 deck) → yeniden yükleme. Servis ayarları (`ProgramData\LowMonitor\config.toml`, kullanıcıya kapalı): "Servis ayarlarını düzenle" → UAC → `lowmon-ui.exe --service-settings`; yükseltilmiş kopya `[sampling]` (`interval_ms`, `topn_every`, `topn_count`) ve `[retention]` (`raw_days`, `total_days`) alanlarını ve `[events] uac` onay kutusunu aynı kurallarla (`toml_edit`, `Config::parse` doğrulaması) yerinde yazar (kökte BA dosya oluşturamaz, korumalı DACL korunur), ardından `Control::ReloadConfig` gönderir (ADR-0030 eki). Sonraki parti: alarm kuralları.

**Performans kuralları (Slint)**
- Yeniden çizim yalnız veri değişince, ≤ 1 Hz; sürekli timer/animasyon yok. İstisnalar yalnız ilgili sayfa açıkken: AI iskeletinin yükleme animasyonu (Canlı ve Geçmiş iskeleti durağan, ADR-0103), Süreçler'in 2 s'lik taraması.
- Simge durumu → ölçüm, AI ve sensör aboneliği bırakılır (olaylar sürer: alarm uyarısı güncel kalsın); geri gelince yeniden abone.
- Grafik verisi sabit kapasiteli ring buffer.
- Grafik hover'ı (Canlı + Geçmiş): dikey çizgi + kutucuk (saat / kova aralığı + o andaki seriler). Metin Rust'ta en yakın örnekten (kartlarda `MetricData.tip`, AI grafiğinde `Hover.text`); yeniden çizim yalnız fare hareketinde ve yeni veride.
- Yetki: arayüz ve tray yükseltilmemiş; Admin işleri UAC ile: servis ayarı yazma ve süreç müdahalesi `lowmon-ui`'nın yükseltilmiş kopyası (ADR-0030).

---

## 10. Müdahale (kill / priority / affinity / EcoQoS)

| İşlem | API | Gerekli hak |
|---|---|---|
| Sonlandır | `TerminateProcess` | `PROCESS_TERMINATE` |
| Öncelik | `SetPriorityClass` | `PROCESS_SET_INFORMATION` |
| Affinity | `SetProcessAffinityMask` | `PROCESS_SET_INFORMATION` |
| EcoQoS | `SetProcessInformation(ProcessPowerThrottling)` | `PROCESS_SET_INFORMATION` |

**Akış**
1. UI, kullanıcı token'ıyla `OpenProcess(gerekli_hak | PROCESS_QUERY_LIMITED_INFORMATION)` dener.
2. **PID reuse koruması:** `GetProcessTimes` → `CreationTime` snapshot'takiyle eşleşmezse **iptal**.
3. `ERROR_ACCESS_DENIED` → onay → `ShellExecuteExW(verb="runas", "lowmon-ui.exe --kill 1234 133... [pid ctime …]")` (ADR-0030; LowDeck ADR-0006). Grup başlığından toplu sonlandırma tek UAC ile (ADR-0057).
4. Yükseltilmiş kopya pencere açmadan aynı kontrolleri (CreationTime + yasak liste) tekrar yapar, işlemi uygular, exit code ile sonucu döner, kapanır.
5. Her müdahale servise bildirilir → `Event` olarak loglanır (kim, ne, hangi süreç). **Ertelendi** (ADR-0030 madde 4).

İlk teslimat yalnız Sonlandır; öncelik / affinity / EcoQoS sonra.

**Yasak liste:** `csrss`, `wininit`, `smss`, `lsass`, `services`, `winlogon`, `System`, `Registry`, PID 0/4, arayüzün kendisi → kill butonu yok. `IsProcessCritical` süreçler reddedilir; `svchost.exe` grubu toplu sonlandırılamaz (ADR-0057).

---

## 11. Kurulum
> **Setup exe (ADR-0058):** temiz kurulumda profil (Temel / Claude kullanıcısı / Telefonlu / Tam) ve sade sorular; bileşen listesi "Gelişmiş" altında. Güncellemede mevcut yanıtlar işaretli gelir, değişmeyen ayara dokunulmaz. Kurulmayan telefon / AI bölümü arayüzde gri (menüde satırı yok) (`HKLM\Software\LowMonitor` `Phone` / `Claude`).


```powershell
# Admin PowerShell
.\lowmon-svc.exe install     # servis kaydı + SID + ACL + config (anahtar ilk açılışta)
.\lowmon-svc.exe start
.\lowmon-svc.exe uninstall [--purge]   # --purge: log + anahtar + config silinir
```

`install` adımları:
1. `CreateServiceW` — `SERVICE_AUTO_START` (delayed), hesap `NT AUTHORITY\LocalService`.
2. `ChangeServiceConfig2W(SERVICE_CONFIG_SERVICE_SID_INFO, SERVICE_SID_TYPE_UNRESTRICTED)`.
3. `SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO` → gereksiz privilege'lar düşürülür.
4. `SERVICE_CONFIG_PRESHUTDOWN_INFO` → 5 s.
5. `%ProgramData%\LowMonitor\{logs,state}` oluştur (1. adımdan önce; sahibi SYSTEM / Administrators / LocalService değilse ya da bağlantıysa kurulum durur, ADR-0102), ACL:
   - `NT SERVICE\LowMonitor`: Modify
   - `SYSTEM`: Full
   - `Administrators`: Read (logs), **erişim yok** (`key.bin`)
   - `Users`: erişim yok
6. Master key servis ilk açılışında üretilir → LocalService DPAPI → `key.bin` (ADR-0016).
7. Varsayılan `config.toml` yaz (yoksa).
8. Failure actions: 3 kez yeniden başlat (5 s / 30 s / 5 dk).

Tam kurulum/güncelleme `scripts\install.ps1` (yönetici, repo kökünden, release build sonrası):
1. Exe'leri kilitleyen süreçler durur: `lowmon-tray/ui/net/hook` + eski `lowdeck-agent/desktop`. (`lowmon-hook.exe` de kopyalanır; Claude Code ayarına dokunulmaz. Kaldırma kendi hook girdilerini siler, ADR-0074.)
2. Eski LowDeck PC izleri silinir (ADR-0031): HKCU Run `LowDeckAgent`, `HKCU\Software\LowMonitor` `UiExe`, firewall `LowDeck agent`. `agent.cfg` kalır (deck.toml göçü).
   Eski C++ ai-usage-bar (ADR-0032 Faz 4): `claude-usage-bar` süreci durur, HKCU Run `ClaudeUsageBar` silinir; `%LOCALAPPDATA%\ClaudeUsageBar\usage-*.csv` → `%LOCALAPPDATA%\LowMonitor\ai\` (ts'e göre birleşir), `session.bin` hedefte yoksa kopyalanır, eski klasör silinir (`config.ini` taşınmaz).
3. Servis kaldır → exe'ler `%ProgramFiles%\LowMonitor` → servis kur + başlat.
4. Firewall `LowMonitor deck`: TCP `deck.toml` portu (yoksa 47810) + UDP 47811, private, localsubnet, program = kurulu tray.
5. Tray autostart açılır, explorer üzerinden yükseltilmemiş başlatılır.
   *(Açık iş, ADR-0061: AMD Zen PawnIO CPU °C için `NT SERVICE\LowMonitor` aygıt iznini kurucu / `lowmon-svc install` henüz vermez; şimdilik elle verilir.)*

---

## 12. Test stratejisi

| Alan | Test |
|---|---|
| Codec | Round-trip property test (`proptest`): rastgele örnek → encode → decode eşitliği |
| Kripto/zincir | Bit flip, blok silme, blok yer değiştirme, header değişimi → hepsi hata vermeli |
| Retention | Sahte saatle 40 günlük veri → boyut ve çözünürlük doğrulaması |
| Alarm | Durum makinesi tablo testleri (histerezis sınırları, kısa spike'lar) |
| IPC | Bozuk çerçeve, 1 MB üstü, yetkisiz `Control` → reddedilmeli |
| Performans | 24 saat soak test; CPU/WS/handle sayısı log'lanır, handle sızıntısı = 0 |
| Müdahale | PID reuse simülasyonu, korunan süreç listesi |

---

## 13. Kilometre taşları

| # | Kapsam | Tamam kriteri |
|---|---|---|
| **M0** | Workspace, release profili, CI (`cargo fmt --check`, `clippy -D warnings`), boş servis | `install/start/stop/uninstall` çalışıyor |
| **M1** | CPU/RAM/Disk/Ağ/Top-N toplayıcı | 24 saatte CPU < %0.05 (toplam, ADR-0026), Private WS / Private Bytes < 3 MB |
| **M2** | Şifreli + zincirli log, seal, retention, `lwm-dump` | Kurcalama testlerinin tamamı yakalanıyor |
| **M3** | Pipe protokolü + tray | Abone yokken sıfır akış, tray yeniden bağlanıyor |
| **M4** | Geçmiş sorgusu, müdahale (UI ve müdahale LowDeck'te, ADR-0029/0030) | Yükseltilmiş süreç kill'i UAC ile çalışıyor |
| **M5** | Alarmlar + bildirim | Histerezis testleri geçiyor, toast görünüyor |
| **M6** | `lowmon-net` (WS + eşleştirme + firewall kuralı) | `websocat` ile token'lı bağlantı 1 Hz JSON alıyor; token'sız bağlantı reddediliyor |
| Sonra | `lowmon-gpu` (NVML), MQTT → Home Assistant | Ayrı tasarım |

---

## 14. Karar kaydı (ADR özeti)

| # | Karar | Gerekçe |
|---|---|---|
| ADR-001 | Rust, MSVC target | Bellek güvenliği, native performans, tek exe |
| ADR-002 | Servis / UI / tray ayrı süreçler | UI kapalıyken sıfır GUI maliyeti, yetki ayrımı |
| ADR-003 | PDH/WMI yerine NT API | ~10× düşük maliyet, ek DLL yükü yok |
| ADR-004 | LocalService + servis SID | En az yetki, ACL'lerde izolasyon |
| ADR-005 | Binary + XChaCha20-Poly1305 + hash zinciri | En hafif format + gizlilik + kurcalama tespiti |
| ADR-006 | UI log dosyasına doğrudan erişmez | Anahtar sadece serviste |
| ADR-007 | egui/eframe (glow) *(yerini Slint aldı: ADR-0031, ADR-0054)* | İlk tasarım; güncel arayüz Slint + `tiny-skia` |
| ADR-008 | Müdahale UI'da, gerekirse UAC helper | Servis yetkisi düşük kalır |
| ADR-009 | 1 s / 30 gün, 7 gün sonrası 1 dk downsample | ~20 MB toplam disk |
| ADR-010 | Self-install (`lowmon-svc install`) | Portable, MSI gereksiz |
| ADR-011 | LAN yayını ayrı süreç (`lowmon-net`), servis ağa açılmaz | Ağ saldırı yüzeyi servisten izole, kapatılabilir |
| ADR-012 | WebSocket + JSON, 1 Hz push | Web/PWA istemcide doğrudan tüketilir; ~150 B/s, polling yok |
| ADR-013 | Telefon istemcisi ayrı proje | LowMonitor sadece API sözleşmesini garanti eder |
| ADR-014/021/062/063 | Lokal build ve test; dal → PR → squash merge; elle release tetiği; PR CI ve haftalık `cargo-deny` | Tek geliştiriciye yetecek kadar süreç, dış katkıya açık |
| ADR-015/017/026 | RAM private metrikle, CPU toplam CPU'ya göre; bütçe kesin sınır değil hedef | Ölçülebilir ve karşılaştırılabilir bütçe |
| ADR-016 | Ana anahtarı servis ilk açılışta üretir | Anahtar yalnız LocalService DPAPI'sinde |
| ADR-018/020/022 | Pipe güvenliği ve iş parçacıkları; tipli `Range` yanıtı; ayrı `lowmon-proto` | Dış istemciye kararlı sözleşme |
| ADR-019/029/031 | Arayüz Slint; önce LowDeck'te, sonra bu repoda `lowmon-ui` + tray içinde `lowmon-deck` | PC tarafı tek üründe |
| ADR-023/024/025 | `lowmon-net` ayarı, eşleştirme + token, `/v1/info`, firewall kuralı | LAN yayını kimlik doğrulamalı |
| ADR-027/028 | Çalışırken ayar değiştirme; alarm motoru ve Event kaydı | Servis yeniden başlamadan ayar, histerezisli alarm |
| ADR-030/057 | Süreç müdahalesi arayüzde, yükseltilmiş kopyayla; grup sonlandırma | Servis yetkisi düşük kalır |
| ADR-032/045/046/047 | Taskbar AI göstergesi; hep görünür; sağlayıcı arayüzü; Codex ve Antigravity kaynakları | Limitler tek bakışta |
| ADR-033/035/048 | Sistem ızgarası, sensörler, sıcaklık geçmişi; CPU °C sırası ACPI → PawnIO → HWiNFO | Sürücüsüz başlar, isteğe bağlı genişler |
| ADR-034/051 | Hook'tan beslenen etkinlik balonu ve durum renkleri | Token harcamadan durum |
| ADR-036/044 | LAN'da en çok 4 telefon; telefondan güç komutları | Sınırlı ve iptal edilebilir uzaktan kullanım |
| ADR-037 | UAC / güvenlik duvarı istemi ETW ile algılanır | Yoklama yok |
| ADR-038/041/042 | Inno Setup; gizlilik tercihleri kurulumda; GitHub'dan güncelleme | Tek setup exe, ağ kullanımı kullanıcı kararı |
| ADR-039/040 | `lowvolume` tray içinde; gösterge Win11 Widget düğmesinden kaçınır | Taskbar bütünlüğü |
| ADR-043 | Tanılama raporu *(gönderme yolu ADR-076 ile değişti)* | Uzak PC'de sorun ayıklama |
| ADR-049/050 | `LowMonitor.exe` başlatıcısı; uygulama simgesi | Başlat menüsünden tek giriş |
| ADR-052 | Gösterge aktif Claude hesabını izler | Birden çok hesapta doğru limit |
| ADR-053 | Uyku/ekran değişiminde `Bar::pause` + mesaj kuyruğu | Explorer `AppHangXProcB1` ve `RefCell` çökme düzeltmesi |
| ADR-054/055 | Slint + `tiny-skia` yeni PC arayüzü ve Ayarlar sayfası | Tray menüsündeki tüm ayarlar tek arayüzde |
| ADR-056/058 | Alarm kapatma / tıklanabilir balon, kurulum profilleri | Operasyonel kullanım ve sade kurulum |
| ADR-059/060 | Çoklu Claude hesabı (ayrı blok + rozet), çift profil ve kalıcı bitti balonu | Eş zamanlı hesap izleme |
| ADR-061 | AMD Zen için PawnIO CPU °C (`Global\LowMonitorCpuTemp`) | HWiNFO'suz Tctl okuma (izin şimdilik elle) |
| ADR-064/065 | Antigravity yerel `127.0.0.1` RPC + `agy usage` yedek kotası | Dış ağsız Gemini havuz takibi |
| ADR-066 | Antigravity simgesi (`antigravity.a8`), 4-renk dalga, hook + `PreToolUse` `decision` | Claude ile aynı 4 çizim/s bütçesinde etkinlik |
| ADR-067 | Ayrıntılı AI balonu (`plan`, `step`, `last`, `bubble_verbose`) | Thinking sırasında plan adımı ve son araç görünümü |
| ADR-068 | Etkileşimli AI balonu (alt ajanlar, oturum paneli, dönen nokta) | Faz 0–2 (veri, ayar, oturum paneli); dönen nokta Faz 3 |
| ADR-069 | AI balonu şeffaflık ayarı, üzerine gelince saydamlaşma | Alttaki yazı okunsun; yalnız "çalışıyor" durumunda |
| ADR-070 | "Çalışıyor" ve bekliyor / hata / bitti için ayrı iki balon | Biten oturum, başka oturum çalışırken de tıklanabilsin |
| ADR-071 | Balon başlığında proje adı, köşede hesap harfi | Worktree'nin rastgele adı yerine proje; hesap bir bakışta |
| ADR-072 | Yanıp sönmede yalnız simge güncellenir; 125 ms zamanlayıcı | Claude çalışırken tray CPU'su |
| ADR-073 | Ayar okunamıyor ya da saat kaçmışken silme yok; blok önce diske iner | Geçmiş kaybolmasın |
| ADR-074 | Claude hook'u kabuksuz; `Interrupt`; ek girişler; kaldırınca temizlik | Araç çağrısı başına ~70 ms CPU |
| ADR-075 | Ağ değişince tray donmaz; boşta animasyon durur; izin / soru yalnız isteyenle kapanır | Günlükte 35 adres değişiminin 18'inde dinleyici geri gelmemiş |
| ADR-076 | Tanılama raporu Cloudflare Worker üzerinden gizli depoya | GitHub hesabı olmayan da raporu iletebilsin |
| ADR-077 | Antigravity kotasında son değer; `Stop` hook'u sonrası tek sorgu | `agy` kapalıyken de kota görünsün |
| ADR-078 | Alt ajan `agy` bitişinde balon yok; dikkat balonu alttakini izler | Kapatılacak balon birikmesin |
| ADR-079 | Codex etkinliği + ChatGPT simgesi; taskbar satırı etiketsiz, tek birimli sayım | Bar kısalsın |
| ADR-080 | Hook'lar kendiliğinden kurulur; uzun satır ayarı | Kurulum sonrası elle adım kalmasın |
| ADR-081 | OpenCode geçici etkinlik simgesi (eklenti) | Alt ajan çağrısı görünsün, boşken yer kaplamasın |
| ADR-082 | AI simgesinin üstünde oturum sayaçları (süren, bekleyen, biten) | Kaç oturumun ne durumda olduğu bir bakışta |
| ADR-083/092 | Hücreler sürükle-bırakla sıralanır, tıkla açılır / kapanır | Izgara kullanıcıya göre |
| ADR-084 | Tek AI panosu, sağlayıcılar arası token defteri | Dört sağlayıcı yan yana |
| ADR-085 | Disk kullanımı hücresi, sıcaklığın yerini alır | Disk darboğazı sıcaklıktan daha çok iş görür |
| ADR-086/090 | Tepsi simgesi dörder bölme, saatin yanında; menü temayı izler | Küçük boyutta okunsun |
| ADR-087/088/100 | Sol tık Süreçler, göstergeye tık Canlı; menüde alt menü yok | Sık işler tek tıkta, ayarlar arayüzde |
| ADR-089/094/095 | Süreç başına G/Ç, GPU, 24 sa ağ ve anlık ağ hızı; geçmişte iki GPU | Yükü yapan süreç görünsün |
| ADR-091 | Uyuyan ayrık GPU sorgulanmaz | Sorgu kartı uyandırıyordu (açık %38 → %0,7) |
| ADR-093 | AI sekmesi önbellekli açılır, kart sırası, Canlı'da kota kartları | Açılış ~3,5–7 s → ~0,15 s |
| ADR-096 | Taskbar CPU'su son 3 örneğin ortalaması | Tek saniyelik sıçrama "%100" yazmasın |
| ADR-097/098/099 | Beş tonlu gösterge, çekirdek çubukları, GPU sütunu çalışan kartı izler; akıllı yuva denendi, kalktı | Boşta sakin, yükte belirgin |
| ADR-101 | Balonda arka plan işi, tam ekranda gizleme, Codex sayacı satır zamanından | "Bitti" derken iş sürebiliyordu |
| ADR-102 | Saklama boşluktan önceki güne göre, bozuk segment karantinaya, klasör sahibi denetimi | Geçmiş ve ayar kaybolmasın |
| ADR-103 | Yükleme iskeleti, başlıkta uyarı, loopback'te 4 pencere | Sayfa kaymasın, arayüz sebepsiz kopmasın |

---

## 15. Açık konular

- [ ] `lowmon-gpu`: NVML metrik seti, örnekleme, producer kanal şeması
- [ ] MQTT köprüsü: `lowmon-net` içinde opsiyonel modül mü, ayrı exe mi?
- [ ] `lowmon-net` için TLS (`wss://`) gerekli mi? (LAN + token şu an yeterli kabul edildi)
- [ ] `opt-level = "s"` vs `3` — servis için ölçüm sonrası karar
- [ ] Çekirdek sayısı > 64 (processor group) desteği gerekli mi?
- [ ] Kod imzalama (UAC prompt'ta "Unknown publisher" görünmemesi için)

---

## 16. lowmon-net — LAN veri yayını (Mi Note 10 Lite ve diğer istemciler)

**Kapsam:** LowMonitor, yerel ağa minimum maliyetle canlı veri yayınlar. İstemci (telefondaki PWA/kiosk) **ayrı proje**; burada sadece sunucu ve API sözleşmesi tanımlanır.

### 16.1 Mimari
```
lowmon-svc ──pipe Subscribe(1 Hz)──► lowmon-net ──ws://<pc-ip>:47800/v1/live──► istemci(ler)
```
- Kullanıcı oturumunda çalışır (tray gibi `HKCU\...\Run`); servis ağa **hiç** açılmaz.
- Senkron `tungstenite` + `std::net::TcpListener`, tokio yok. Bağlantı başına thread yok: tek thread, non-blocking soketler + `WSAPoll`.
- Bağlı istemci yoksa pipe bağlantısı kapatılır → svc tarafında sıfır ek maliyet. İki thread: ağ (WSAPoll, boşta 30 s'de bir uyanır) + pipe okuyucu (ADR-0023).
- Maks. 4 eşzamanlı istemci.

### 16.2 Güvenlik
| Önlem | Detay |
|---|---|
| Bağlama | Sadece seçilen arayüzün IP'si (config), `0.0.0.0` değil |
| Firewall | `lowmon-svc install` sırasında sadece **Private** profil, sadece yerel alt ağ için `lowmon-net.exe` inbound kuralı (`netsh advfirewall`, ADR-0025); `uninstall` siler |
| Eşleştirme | `lowmon-net pair` → 6 haneli kod 120 s geçerli, tek kullanımlık (DPAPI `pair.bin` ile sunucuya geçer) → istemci `POST /v1/pair {code}` → 256-bit token döner (ADR-0024) |
| Token saklama | PC tarafında token'ın SHA-256 hash'i, DPAPI (kullanıcı kapsamı) |
| Kimlik doğrulama | WS el sıkışmasında `Authorization: Bearer <token>` veya `?token=` (tarayıcı WS header desteklemediği için) |
| Brute-force | Hatalı denemeden sonra o IP'ye 1 s yeni bağlantı yok, IP başına 10 hata → 10 dk ban |
| İptal | `lowmon-net unpair --all`: tüm token'lar silinir, açık bağlantılar ≤ 30 s'de düşer |
| Yetki | Sadece okuma. Müdahale komutları (kill/priority) LAN'dan **kabul edilmez** |
| Origin | `Origin` header varsa izin listesinde olmalı (config); yoksa yalnız token |

### 16.3 API sözleşmesi (v1)
| Endpoint | Yöntem | Açıklama |
|---|---|---|
| `/v1/pair` | POST | Eşleştirme kodu → token |
| `/v1/info` | GET | Host adı, çekirdek sayısı, toplam RAM, disk/arayüz listesi `[{id, name}]` (token gerekli; id'ler `/v1/live` ile aynı küme, ADR-0025) |
| `/v1/live` | WS | 1 Hz push, sunucu → istemci |

**`/v1/live` mesajı (~150 B, minified JSON):**
```json
{
  "v": 1,
  "ts": 1763128800,
  "cpu": 12.4,
  "cores": [8, 15, 3, 22, 9, 11, 4, 7],
  "ram": { "used_mb": 9300, "total_mb": 16384 },
  "disk": { "r_bps": 120000, "w_bps": 54000 },
  "net":  { "rx_bps": 1250000, "tx_bps": 84000 },
  "gpu":  null,
  "top":  [["chrome.exe", 4.1], ["Code.exe", 2.3], ["Discord.exe", 1.0]],
  "alarms": ["cpu_high"]
}
```
- `gpu` alanı `lowmon-gpu` gelene kadar `null`.
- İstemci → sunucu tek mesaj: `{"rate_ms": 1000 | 2000 | 5000}` (istemci ekranı kapalıyken 5000'e düşebilir).
- Ping/pong 30 s; 2 kayıp pong → bağlantı kapatılır.
- Şema değişince `v` artırılır, eski sürüm bir major boyunca desteklenir.

### 16.4 Tüketim
| Kalem | Değer |
|---|---|
| CPU | JSON serileştirme + `send` ≈ 20 µs/s → ~%0 |
| RAM | 1.5–2.5 MB |
| Ağ | ~150 B/s/istemci (~13 MB/gün) |

### 16.5 Telefon istemcisi için notlar (ayrı projeye girdi)
- Mi Note 10 Lite AMOLED → burn-in: siyah arka plan, 60 s'de bir 2–4 px piksel kaydırma, gece karartma.
- Ekran kapalıyken `rate_ms: 5000` göndermek pil ve ağ yükünü düşürür.
- Ön koşul: telefonun bootloop sorunu çözülmüş olmalı.

### 16.6 Config
`%APPDATA%\LowMonitor\net.toml` (kullanıcı kapsamı; servis config'i kullanıcıya okunamaz, ADR-0023). İlk açılışta varsayılanla oluşur.
```toml
[net]
enabled        = true
bind           = "192.168.1.20"   # PC'nin LAN IP'si
port           = 47800
max_clients    = 4
allowed_origins = ["http://192.168.1.30"]
```
