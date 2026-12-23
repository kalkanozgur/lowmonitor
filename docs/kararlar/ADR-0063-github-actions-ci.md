# ADR-0063: GitHub Actions ile PR denetimi, haftalık tarama, release raporu
- Tarih: 2026-12-13
- Durum: Kabul (uygulandı). CI 2026-12-20'den beri zorunlu: `main-pr-only` kuralı `check` ve `deny` geçmeden birleştirmez
- İlgili: ADR-0021 (dal → PR → squash merge), ADR-0062 (elle release tetiği), ADR-0014 (sabit toolchain)

## Bağlam
"Build ve test lokalde, push/PR'da CI yok" kuralı tek geliştirici için yeterliydi. Artık dış katkı var (#116, fork PR), ajan oturumlarının bir kısmı Windows derlemesi yapamıyor ve bağımlılık açıkları elle izlenmiyor: ilk `cargo deny` taramasında 4 RustSec bulgusu çıktı (serde_json 1.0.154, url 2.5.8).

## Karar
1. **`ci.yml`, her PR'da:** Windows runner'da `cargo fmt --check`, `clippy --workspace --all-targets --locked -D warnings`, `test --workspace --locked`; Linux'ta `cargo deny check`. Token salt okunur; fork PR'ları da çalışır. Lokal pre-push hook kalır, CI ikinci kapıdır.
2. **`audit.yml`, haftalık (Pzt 07:17 TSİ) + elle:** `cargo deny check` (RustSec, lisans, kaynak). Başarısızsa `audit` etiketli issue açar; açık issue varsa yorum ekler.
3. **`deny.toml`:** izinli lisanslar (MIT, Apache-2.0, Unicode-3.0, BSD-2/3, Zlib, BSL-1.0, Unlicense, CC0-1.0, 0BSD, Slint Royalty-free 2.0); git kaynağı yalnız `github.com/kalkanozgur`; iç path bağımlılıklarında wildcard serbest.
4. **Release raporu:** release oluşunca notlara dosya tablosu eklenir: boyut, önceki sürüme göre fark, SHA-256.

## Sonuç
- (+) Dış katkılar ve Windows'suz oturumlar derleme / test sonucu görür; açıklar haftalık yakalanır; release dosyaları doğrulanabilir.
- (−) PR başına ~10–15 dk Windows runner süresi (public repo, ücretsiz).
- (−) CI zorunlu durum denetimi değil; branch protection ayrı karar.
