//! Архивный путь с E8E9: размер и roundtrip для ELF и текстов.
use cmix_lite::config::Config;
use cmix_lite::format;
fn main() {
    let mut files = vec![
        ("exe.bin".to_string(), std::fs::read("tests/corpus/exe.bin").unwrap()),
    ];
    for f in ["text.txt", "source.rs", "app.log", "data.json"] {
        files.push((f.to_string(), std::fs::read(format!("tests/corpus/{f}")).unwrap()));
    }
    let raw: usize = files.iter().map(|(_, d)| d.len()).sum();
    let t = std::time::Instant::now();
    let arch = format::build(&files, Config::default()).unwrap().arch;
    let dt = t.elapsed().as_secs_f64();
    let ar = format::Archive::open(&arch).unwrap();
    for e in ar.entries.iter().filter(|e| !e.is_dir) {
        println!("{:12} {:>8} Б  режим {}", e.path, e.size, e.mode);
    }
    let out = ar.extract_all().unwrap();
    let ok = out.iter().all(|(e, d)| files.iter().any(|(p, o)| p == &e.path && o == d));
    println!("ИТОГО {} Б из {} ({:.2}%), {:?}, roundtrip {ok}", arch.len(), raw,
             arch.len() as f64 * 100.0 / raw as f64, dt);
}
