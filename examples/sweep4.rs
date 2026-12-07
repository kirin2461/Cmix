//! Финальный замер корпуса через настоящий путь архива (B7 + B5-выбор варианта).
use cmix_lite::config::Config;
use cmix_lite::format::{self, Archive};

fn main() {
    let names = ["text.txt", "app.log", "data.json", "source.rs", "source.py", "random.bin", "text1m.txt"];
    let mut files = Vec::new();
    for n in names {
        files.push((n.to_string(), std::fs::read(format!("tests/corpus/{n}")).expect("корпус")));
    }
    let raw: usize = files.iter().map(|(_, d)| d.len()).sum();
    let t0 = std::time::Instant::now();
    let arch = format::build(&files, Config::default()).expect("build").arch;
    let dt = t0.elapsed();
    let ar = Archive::open(&arch).expect("open");
    // размеры тел по файлам
    let mut p = format::HEADER_LEN;
    for e in ar.entries.iter().filter(|e| !e.is_dir) {
        let len = u32::from_le_bytes(arch[p..p + 4].try_into().expect("len")) as usize;
        let mode = match e.mode {
            1 => "bpe",
            2 => "bwt+mtf",
            3 => "bwt",
            11 => "word",
            _ => "raw",
        };
        println!("{:12} {:>7} Б  {:4}  ({:.3} б/б)", e.path, len, mode, len as f64 / e.size as f64);
        p += 4 + len;
    }
    println!("ИТОГО {} Б из {} ({:.2}%), время {:?}, {:.0} КиБ/с", arch.len(), raw,
             arch.len() as f64 * 100.0 / raw as f64, dt, raw as f64 / 1024.0 / dt.as_secs_f64());
    for (e, d) in ar.extract_all().expect("extract") {
        if e.is_dir { continue; }
        let orig = files.iter().find(|(p, _)| p == &e.path).expect("файл").1.clone();
        assert_eq!(d, orig, "{}", e.path);
    }
    println!("roundtrip: все {} файлов совпали", files.len());
}
