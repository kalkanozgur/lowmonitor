# Modül: Rust

- `cargo fmt` + `cargo clippy -- -D warnings` temiz olmadan push yok; `unsafe` minimum, her blokta `// SAFETY:`; `unwrap()` yalnız başlatmada.
- Ortak yazılım: hook/callback içinde I/O, alloc, log, kilit yok; performans bütçesini aşan değişiklik ölçümle gelir; derleme/test raporunda uyarı sayısı + geçen/toplam test.
