//! Süreç başına GPU maliyet ölçümü (elle):
//! `cargo test -p lowmon-sensors --release --test proc_gpu -- --ignored --nocapture`
#![cfg(windows)]

#[test]
#[ignore = "ölçüm: GPU'lu gerçek makine ister"]
fn cost_and_values() {
    let mut buf = Vec::new();
    assert!(lowmon_core::procs::snapshot(&mut buf));
    let mut procs = Vec::new();
    let mut names = std::collections::HashMap::new();
    lowmon_core::procs::each(&buf, |p| {
        procs.push((p.pid, p.ctime));
        names.insert(p.pid, String::from_utf16_lossy(p.name));
    });
    let mut gpu = lowmon_sensors::ProcGpu::open().expect("GPU adaptörü");
    for round in 0..4 {
        let t = std::time::Instant::now();
        let got = gpu.sample(procs.iter().copied(), None);
        println!("tur {round}: adaptörler {:?} %", got.totals);
        let got: std::collections::HashMap<_, _> = got
            .procs
            .into_iter()
            .filter_map(|(k, v)| Some((k, v?)))
            .collect();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let mut top: Vec<_> = got.iter().filter(|(_, v)| **v > 0).collect();
        top.sort_by(|a, b| b.1.cmp(a.1));
        println!(
            "tur {round}: {ms:.1} ms · {} süreç, {} erişilebilir, {} GPU kullanan",
            procs.len(),
            got.len(),
            top.len()
        );
        for (k, v) in top.iter().take(5) {
            println!("   {:>6.2} %  {}", f64::from(**v) / 100.0, names[&k.0]);
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}
