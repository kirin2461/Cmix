//! Скорость архива на корпусе: путь build (реальный), та же конфигурация.
use cmix_lite::config::Config;
use cmix_lite::format;
use std::time::Instant;
fn main() {
    let names = ["text.txt","app.log","data.json","source.rs","source.py","random.bin","text1m.txt"];
    let files: Vec<(String, Vec<u8>)> = names.iter()
        .map(|n| (n.to_string(), std::fs::read(format!("tests/corpus/{n}")).unwrap())).collect();
    let raw: usize = files.iter().map(|(_, d)| d.len()).sum();
    for i in 0..3 {
        let t = Instant::now();
        let arch = format::build(&files, Config::default()).unwrap().arch;
        let dt = t.elapsed().as_secs_f64();
        println!("прогон {}: {} Б ({:.2}%), {:5.2} с, {:5.0} КиБ/с", i + 1, arch.len(),
                 arch.len() as f64 * 100.0 / raw as f64, dt, raw as f64 / 1024.0 / dt);
    }
    // декомпрессия
    let arch = format::build(&files, Config::default()).unwrap().arch;
    let t = Instant::now();
    let out = format::Archive::open(&arch).unwrap().extract_all().unwrap();
    let dt = t.elapsed().as_secs_f64();
    let ok = out.iter().all(|(e, d)| files.iter().any(|(p, o)| p == &e.path && o == d));
    println!("распаковка {:5.2} с, {:5.0} КиБ/с, совпало: {ok}", dt, raw as f64 / 1024.0 / dt);
}
