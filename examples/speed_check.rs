//! Скорость на text1m (база для сравнения после оптимизации B7-классификатора).
use cmix_lite::cm::compress;
use cmix_lite::config::Config;
fn main() {
    let data = std::fs::read("tests/corpus/text1m.txt").expect("корпус");
    let mut best = f64::MAX;
    let mut out = 0;
    for _ in 0..3 {
        let t0 = std::time::Instant::now();
        out = compress(&data, Config::default()).len();
        best = best.min(t0.elapsed().as_secs_f64());
    }
    println!("text1m: {out} Б, лучший из 3: {:.2} с = {:.0} КиБ/с", best, data.len() as f64 / 1024.0 / best);
}
