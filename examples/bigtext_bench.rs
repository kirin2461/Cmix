//! B6: замер на большом естественном тексте (масштабирование модели).
//! Сравнение с внешними форматами вынесено в tests/oracle/format_bench.py.
use cmix_lite::cm;
use cmix_lite::config::Config;
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "tests/corpus/text1m.txt".to_string());
    let raw = std::fs::read(&path).expect("файл корпуса");
    let cfg = Config::new(0, 192).expect("cfg");
    let t = Instant::now();
    let c = cm::compress(&raw, cfg);
    let dt = t.elapsed().as_secs_f64();
    let d = cm::decompress(&c, cfg).expect("decompress");
    assert_eq!(d, raw, "roundtrip на {path}");
    let bpb = c.len() as f64 * 8.0 / raw.len() as f64;
    println!("{path}: {} Б -> {} Б ({bpb:.3} бит/байт), {:.0} КиБ/с, {dt:.1} с", raw.len(), c.len(),
        raw.len() as f64 / 1024.0 / dt);
}
