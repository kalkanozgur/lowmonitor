# ADR-0074: Claude hook'u kabuksuz çalışır; `Interrupt`, ek girişler, kaldırma
- Tarih: 2026-12-23
- Durum: Kabul (konsey 4/4; kullanıcı, 2026-12-22: "üçü onaylıyosa uygula")
- İlgili: ADR-0034 (hook komutu ve kaldırma maddeleri bu kararla değişir), ADR-0051 (olay listesi), ADR-0059, ADR-0073 (madde 5 ve 6 onun ekidir)

## Bağlam
- Hook komutu kabuk biçimindeydi: Claude Code her olay için iki `bash.exe` açıyordu (2.1.355'te süreç zinciriyle görüldü). Araç çağrısı başına iki olay var.
- Esc ile kesilen turda hiçbir olay gelmiyordu: balon 10 dk "çalışıyor", izin istemindeyse 60 dk "girdi bekliyor" kalıyordu. Claude Code belgesi: araç iptali `PostToolUseFailure` üretmez.
- Hook yalnız `~/.claude`'a kuruluyordu; `~/.claude-<ad>` girişli oturumlar görünmüyordu.
- LowMonitor kaldırılınca girdiler kalıyor, silinmiş exe çağrılmaya devam ediyordu.

## Karar
1. Girdi `"command": "<yol>", "args": []` biçiminde (tırnaksız): exe doğrudan başlar.
2. `Interrupt` olayı kurulur ve `Stop` gibi işlenir.
3. Kurma ve kaldırma ek girişleri de kapsar. Kurma yalnız `.credentials.json` olan klasöre yazar; yenileme ve kaldırma yalnız bizim girdimizin olduğu dosyayı değiştirir. İlk kurulum yine kullanıcının tıklamasıyla.
4. Kaldırma programı `lowmon-tray.exe --hooks off` çalıştırır (Claude Code + Antigravity).
5. Boş `config.toml` hatalı sayılır: silme durur. Dosya yerinde yazılır ve diske zorlanır; atomik yazılamaz, klasör izni yöneticiye dosya oluşturma hakkı vermiyor.
6. Saat koruması eşiği en az 30 gündür: kısa saklama süreli, seyrek açılan PC'de silme durmaz.

## Sonuçlar
- Ölçüm (alt süreçler dahil, boş exe, 2 × 40 deneme): kabuk 52–53 ms CPU / 66 ms; doğrudan 17–18 ms CPU / 24 ms. Olay başına ~35 ms, araç çağrısı başına ~70 ms CPU kazanç.
- `args` Claude Code ≥ 2.1.139 ister: eskisinde boşluklu yol çalışmaz, balon susar. `Interrupt` ≥ 2.1.335 ister: eskisi girdiyi atlar ve oturum açılışında uyarı gösterir.
- Kurulu olanlar tray'in ilk açılışında kendiliğinden yenilenir (`outdated`).
- Kaldırma başka bir yönetici hesabıyla onaylanırsa o hesabın dosyalarına bakar (autostart'taki sınırla aynı).
- Canlı Esc denenmedi.
