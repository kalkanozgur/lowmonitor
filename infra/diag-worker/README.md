# diag-worker
LowMonitor'ın "Raporu geliştiriciye gönder" düğmesinin sunucusu (ADR-0076): raporu gizli depoda issue yapar.

## Kurulum (bir kez)
1. Gizli depo: `gh repo create kalkanozgur/lowmonitor-reports --private`
2. GitHub ▸ Settings ▸ Developer settings ▸ Fine-grained tokens: yalnız `lowmonitor-reports`, **Issues: Read and write**. Bitiş tarihini not et.
3. Bu klasörde (Cloudflare hesabı gerekir; wrangler ≥ 4.36):
   ```
   npx wrangler login
   npx wrangler deploy
   npx wrangler secret put GITHUB_TOKEN
   ```
4. `deploy`'un yazdığı adresi `crates/lowmon-tray/src/diag.rs` içindeki `SEND_HOST`'a yaz (`https://` olmadan).

## Test
`node --test infra/diag-worker/worker.test.mjs`

## Bakım
- Anahtar dolunca: yenisini oluştur, `npx wrangler secret put GITHUB_TOKEN`.
- Kapatmak için: `npx wrangler delete`.
