# Proje kuralları — LowMonitor

Ortak kurallar `CLAUDE-RULES.md`'de (GitHub'dan indirenler ve diğer ajanlar için; Claude aynı kuralları global `CLAUDE.md`'den alır). Bu dosya yalnız sapmaları ve projeye özel kuralları yazar.
Modül kuralları: @docs/rules/research.md @docs/rules/rust.md @docs/rules/powershell.md

## Genel
- Dil: Türkçe doküman, kodda İngilizce tanımlayıcı + Türkçe yorum serbest. README İngilizce (`README.md`) + Türkçe (`README.tr.md`); biri değişince diğeri de güncellenir.
- Tarih formatı ISO: YYYY-MM-DD. Dosya adları küçük harf, kebab-case.
- Tek doğruluk kaynağı: `docs/spesifikasyon.md`. Spekten sapan karar → önce ADR, sonra spek güncellemesi.
- Geri dönüşü pahalı kararlar → `docs/kararlar/ADR-XXXX-<konu>.md`.

## Rust
- Workspace: `crates/*`, `tools/*`; bağımlılık sürümleri `[workspace.dependencies]`'te.
- Yasak: tokio/async runtime, PDH, WMI, .NET, WebView (spek §1 Prensipler). Tek istisna: `lowmon-sensors`'ta ACPI termal bölge için PDH (ADR-0033).
- `cargo fmt` + `cargo clippy -D warnings` temiz olmadan push yok (pre-push hook).
- Performans bütçesi (spek §1) aşan değişiklik ölçümle birlikte gelir.

## Build / test / CI
- Build ve testler **lokalde**: `cargo test --workspace`.
- GitHub Actions: `release` (`v*` tag push'u ya da main'de elle "Run workflow", ADR-0062; notlara SHA-256 + boyut farkı), `ci` (her PR: fmt, clippy, test, cargo-deny), `audit` (haftalık cargo-deny, bulguda issue) (ADR-0063), `dev` (main'e her merge'de tek `dev` ön sürümü yenilenir; PR'da `lowmonitor-pr<no>-<geliştirici>` artifact'ı). Lokal pre-push hook kalır.
- Değişiklik akışı (ADR-0021): dal → push → PR → **squash merge**. main'e doğrudan push yok (pre-push hook reddeder).
  - PR başlığı Conventional Commits formatında; squash commit'in başlığı olur.
  - PR açıklaması: ne değişti, lokal test sonucu (`cargo test --workspace` özeti), açık kalanlar.
  - Otomatik merge (kullanıcı, 2026-12-20): PR açılınca `gh pr merge --auto --squash --delete-branch`; `main-pr-only` ruleset'i `check` + `deny` CI kontrollerini zorunlu tutar, yeşil olunca GitHub merge eder. Kırmızı CI / çakışma → kullanıcıya sor.
- Sürümleme: SemVer, `vMAJOR.MINOR.PATCH` git tag; tag öncesi CHANGELOG güncellenir.
- Sürüm yayınlanıp kurulduktan sonra **ilk iş** 24 saatlik soak (kullanıcı, 2026-12-25): `pwsh -File scripts\soak.ps1 -Install -Name vX.Y.Z` (yeniden başlatmaya dayanıklı; rapor `docs/olcumler/soak/vX.Y.Z/report.md`, bitince commit edilir).

## Ar-Ge / ölçüm
- Performans ölçümleri: `docs/olcumler/YYYY-MM-DD_<konu>.md` (düzenek, araç, süre, sonuç).

## Commit mesajları
Conventional Commits, kapsam = crate: `feat(svc): …`, `fix(core): …`, `docs: …`, `ci: …`, `chore: …`

## Handoff
- Başka bir araçtan (Gemini/OpenCode) gelen çıktıyı uygulamadan önce mevcut kodla ve `docs/spesifikasyon.md` ile çelişkileri kontrol et.
- Değişiklik akışı aynı: dal → PR → squash merge (ADR-0021); HANDOFF.md güncellemesi de bu akışla gider.

## Ajan kullanımı
- Dosya/referans arama ve doküman okuma: yerleşik `Explore` ajanını kullan; ana context'te büyük grep çıktısı biriktirme.
- Kodlama ve test: ana oturum yapar, subagent'a devretme.
- `reviewer`: yalnızca (a) kullanıcı isterse, (b) aynı hata art arda 2 kez çözülemezse, (c) büyük plan/final diff öncesi kullanıcıya önerildikten sonra çağır.
- Dosya düzenlemeden önce değişikliği diff olarak göster.
