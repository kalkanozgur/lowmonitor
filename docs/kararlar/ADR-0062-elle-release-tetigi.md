# ADR-0062: Release iş akışına elle tetik (workflow_dispatch)
- Tarih: 2026-12-13
- Durum: Kabul (uygulandı; v1.7.0 bu yolla çıktı)
- İlgili: ADR-0021 (dal → PR → squash merge), ADR-0038 (Inno Setup), ADR-0014 (sabit toolchain)

## Bağlam
Release yalnız `v*` tag push'uyla tetikleniyordu. Tag PC'den atılabiliyor. Telefondan ise ne git push ne de ajan oturumu (proxy / auto mode) tag gönderebiliyor; release PC'ye bağlı kalıyordu.

## Karar
1. `release.yml` ikinci tetik alır: `workflow_dispatch`, girdi `version` (ör. `1.6.0`). Kullanıcı GitHub mobil ▸ Actions ▸ release ▸ Run workflow ile başlatır; tetik bir insan eylemi olarak kalır.
2. Elle tetikte denetimler: dal `main`, sürüm `X.Y.Z` biçiminde, `vX.Y.Z` tag'i yok, `Cargo.toml` workspace sürümü girdiyle aynı. Biri tutmazsa iş derlemeden durur.
3. Tag'i `gh release create vX.Y.Z --target <commit>` oluşturur. `GITHUB_TOKEN` ile oluşan tag başka iş tetiklemez, çift derleme olmaz.
4. Tag push'u eskisi gibi çalışır; iki yol aynı derleme adımlarını kullanır.

## Sonuç
- (+) Release telefondan çıkarılabilir; sürüm uyuşmazlığı derlemeden önce yakalanır.
- (−) Tag açıklamasız (lightweight) olur; eski tag'ler de öyle.
