// Uygulama simgesini (assets/lowmonitor.ico) exe kaynağına gömer (ADR-0050); build.rs'lere include! ile girer.
// Yeni bağımlılık yok: Windows SDK'nın rc.exe'si .res üretir, MSVC link.exe onu girdi olarak alır.
fn embed_icon() {
    use std::path::PathBuf;
    let ico = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../../assets/lowmonitor.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    println!("cargo:rerun-if-env-changed=RC");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let (script, res) = (out.join("icon.rc"), out.join("icon.res"));
    let line = format!(
        "1 ICON \"{}\"\n",
        ico.display().to_string().replace('\\', "\\\\")
    );
    std::fs::write(&script, line).unwrap();
    let ok = find_rc().is_some_and(|rc| {
        std::process::Command::new(rc)
            .arg("/nologo")
            .arg("/fo")
            .arg(&res)
            .arg(&script)
            .status()
            .is_ok_and(|s| s.success())
    });
    if ok {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else if std::env::var_os("CI").is_some() {
        // Sürüm build'i simgesiz çıkmasın
        panic!("rc.exe bulunamadı veya başarısız (RC ortam değişkeniyle verilebilir)");
    } else {
        println!(
            "cargo:warning=rc.exe bulunamadı veya başarısız; exe simgesiz derleniyor (RC ile verilebilir)"
        );
    }
}

// RC ortam değişkeni, yoksa Windows Kits\10\bin\<sürüm>\x64\rc.exe içinden en yenisi.
// shortcut: sürüm klasörleri metin olarak sıralanır (10.0.xxxxx.0, hepsi 5 hane); hane sayısı değişirse sayısal sırala.
fn find_rc() -> Option<std::path::PathBuf> {
    if let Some(rc) = std::env::var_os("RC") {
        return Some(rc.into());
    }
    let bin = std::path::PathBuf::from(std::env::var_os("ProgramFiles(x86)")?)
        .join("Windows Kits/10/bin");
    let mut found: Vec<_> = std::fs::read_dir(bin)
        .ok()?
        .flatten()
        .map(|e| e.path().join("x64/rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    found.pop()
}
