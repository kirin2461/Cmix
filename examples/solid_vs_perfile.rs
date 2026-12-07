//! B4 Solid-режим против выбора режима ПО ФАЙЛАМ (per-file).
//!
//! Вопрос: солид сливает все файлы в один поток и сжимает его ОДНИМ режимом.
//! Обычный архив выбирает режим для каждого файла отдельно. Поэтому солид
//! обязан сравниваться не с «без выбора режима», а с per-file выбором —
//! иначе выигрыш солида переоценён ровно настолько, насколько удачен общий режим.
//!
//! Корпус из одного потока: файлы FILES заданного размера подряд из корпуса.

use cmix_lite::config::Config;
use cmix_lite::format;
use std::time::Instant;

const FILES: [(&str, usize); 7] = [
    ("source.rs", 12_487),
    ("text.txt", 64_800),
    ("data.json", 139_583),
    ("app.log", 285_912),
    ("source.py", 300_000),
    ("text1m.txt", 1_048_576),
    ("exe.bin", 706_720),
];

fn cuts(name: &str, size: usize) -> Vec<(String, Vec<u8>)> {
    let data = std::fs::read(format!("tests/corpus/{name}")).expect("corpus");
    let data = &data[..size.min(data.len())];
    // режем на куски по size/8, минимум 4 КиБ — «похожие файлы» одного типа
    let piece = (data.len() / 8).max(4096);
    data.chunks(piece)
        .enumerate()
        .map(|(i, c)| (format!("{name}.{i:02}"), c.to_vec()))
        .collect()
}

fn check(files: &[(String, Vec<u8>)], arch: &[u8]) -> bool {
    let ar = match format::Archive::open(arch) {
        Ok(a) => a,
        Err(_) => return false,
    };
    let all = match ar.extract_all() {
        Ok(v) => v,
        Err(_) => return false,
    };
    for (e, d) in &all {
        if e.is_dir {
            continue;
        }
        match files.iter().find(|(p, _)| p == &e.path) {
            Some((_, orig)) if orig == d => {}
            _ => return false,
        }
    }
    true
}

fn main() {
    let cfg = Config::new(0, 192).unwrap();
    println!(
        "{:<12} {:>8} {:>7} {:>9} {:>9} {:>8} {:>7} {}",
        "поток", "файлов", "сырое", "per-file", "solid", "выигрыш", "время", "rt"
    );
    let (mut sum_raw, mut sum_plain, mut sum_solid) = (0usize, 0usize, 0usize);
    let (mut w_raw, mut w_plain, mut w_solid) = (0usize, 0usize, 0usize);
    for (name, size) in FILES {
        let files = cuts(name, size);
        let raw: usize = files.iter().map(|(_, d)| d.len()).sum();
        let t0 = Instant::now();
        let plain = format::build_with(&files, cfg, false).expect("plain");
        let solid = format::build_with(&files, cfg, true).expect("solid");
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let (ok_p, ok_s) = (check(&files, &plain.arch), check(&files, &solid.arch));
        let gain = 100.0 * (plain.arch.len() as f64 - solid.arch.len() as f64) / plain.arch.len() as f64;
        println!(
            "{:<12} {:>8} {:>7} {:>9} {:>9} {:+8.2}% {:>6.0}мс {}{}",
            name,
            files.len(),
            raw,
            plain.arch.len(),
            solid.arch.len(),
            gain,
            ms,
            if ok_p { "p✔" } else { "p✘" },
            if ok_s { " s✔" } else { " s✘" }
        );
        sum_raw += raw;
        sum_plain += plain.arch.len();
        sum_solid += solid.arch.len();
        // взвешенная по размеру доля (иначе один большой файл = весь вывод)
        w_raw += raw;
        w_plain += plain.arch.len();
        w_solid += solid.arch.len();
    }
    println!(
        "ИТОГО {} -> per-file {} ({:.2}%), solid {} ({:.2}%), выигрыш {:.2}%",
        w_raw,
        w_plain,
        100.0 * w_plain as f64 / w_raw as f64,
        w_solid,
        100.0 * w_solid as f64 / w_raw as f64,
        100.0 * (w_plain as f64 - w_solid as f64) / w_plain as f64
    );
    let _ = (sum_raw, sum_plain, sum_solid);
}
