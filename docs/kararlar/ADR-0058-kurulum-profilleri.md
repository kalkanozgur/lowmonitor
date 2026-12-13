# ADR-0058: Kurulum profilleri ve sade sorular
- Tarih: 2026-12-13
- Durum: Kabul (kullanıcı, 2026-12-13: hazır profiller + sade sorular birlikte; kurulmayan bölüm "pasif görünsün")
- İlgili: ADR-0038 (Inno setup), ADR-0041 (gizlilik tercihleri), ADR-0042 (güncelleme)

## Bağlam
Kurulum, bileşenleri kısaltmalarla listeliyordu. Telefon ya da Claude kullanmayan biri neyi kapatacağını anlamıyor, kullanmadığı bölümler arayüzde de açık duruyordu.

## Karar
1. **Temiz kurulum:** profil (Temel / Claude kullanıcısı / Telefonlu / Tam; varsayılan Temel) → sorular (telefon, Claude Code / Codex, Windows bildirimi, yeni sürüm haberi, Gelişmiş) → özet. Profil yalnız telefon ve Claude yanıtlarını önceden işaretler; bildirim ve sürüm haberi kapalı gelir (ADR-0041).
2. Teknik bileşen listesi yalnız "Gelişmiş" işaretliyse görünür. `lowmon-net` ve `lwm-dump` yalnız Tam profilde seçili gelir.
3. **Güncelleme:** profil sorulmaz; telefon ve Claude yanıtları mevcut durumla gelir. Değişmeyen yanıt hiçbir ayara, kurala ya da bileşene dokunmaz.
4. Yanıtlar `HKLM\Software\LowMonitor` `Phone` / `Claude` (DWORD). Değer yoksa bölüm kurulu sayılır (1.4.4 ve öncesi, geliştirme).
5. **Kurulmayan bölüm pasif:** tray menüsünde gri "(kurulu değil)"; arayüzde Ayarlar ▸ Telefon / AI ve AI sekmesi gri, tıklanamaz, üstünde nasıl ekleneceği yazar. `Claude = 0` iken AI sorgusu ve göstergesi başlamaz.
6. Telefon yanıtı `deck.toml` `bind`'e de işlenir (`--setup lan=on|off`): dosya zaten o durumdaysa dokunulmaz.

## Sonuçlar
- ADR-0041 §1'deki `[Tasks]` sayfası kalktı; §2'deki "var olan `deck.toml`'a dokunmaz" kuralı, kullanıcı açıkça yanıt verdiği için yalnız durum farklıysa yazar oldu.
- Telefon kuralı yalnız yeniden eklenecekse ya da yanıt değişince silinir. Önceden `Lan = 0` iken tray'den eklenen kural güncellemede siliniyordu.
- Sessiz temiz kurulum (`/SILENT`) Temel profili kurar; `/COMPONENTS` telefon ve Claude için geçersizdir.
- Claude sonradan kapatılırsa `lowmon-hook.exe` ve Claude Code hook kaydı silinmez (önce Ayarlar ▸ AI ▸ Kaldır).
