//! Замер P1: RSMI-классы против ручных (базовая линия — тот же код с таблицей).
use cmix_lite::config::Config;
use cmix_lite::format::{self, Archive};
use cmix_lite::model;

fn main() {
    let names = ["text.txt", "app.log", "data.json", "source.rs", "source.py", "random.bin", "text1m.txt"];
    let files: Vec<(String, Vec<u8>)> = names
        .iter()
        .map(|n| (n.to_string(), std::fs::read(format!("tests/corpus/{n}")).expect("корпус")))
        .collect();
    let raw: usize = files.iter().map(|(_, d)| d.len()).sum();

    // контроль: таблица действительно RSMI, а не ручная
    let mut diff = 0;
    for b in 0..=255u8 {
        if model::byte_class(b) != model::byte_class_manual(b) {
            diff += 1;
        }
    }
    println!("байтов, сменивших класс: {diff} из 256");

    let arch = format::build(&files, Config::default()).expect("build").arch;
    let ar = Archive::open(&arch).expect("open");
    let mut p = format::HEADER_LEN;
    for e in ar.entries.iter().filter(|e| !e.is_dir) {
        let len = u32::from_le_bytes(arch[p..p + 4].try_into().expect("len")) as usize;
        println!("{:12} {:>7} Б", e.path, len);
        p += 4 + len;
    }
    println!("ИТОГО {} Б из {} ({:.2}%)", arch.len(), raw, arch.len() as f64 * 100.0 / raw as f64);
    for (e, d) in ar.extract_all().expect("extract") {
        if e.is_dir { continue; }
        let orig = files.iter().find(|(p, _)| p == &e.path).expect("файл").1.clone();
        assert_eq!(d, orig, "{}: roundtrip", e.path);
    }
    println!("roundtrip: ок");
}
