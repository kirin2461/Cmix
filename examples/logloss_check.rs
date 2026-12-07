//! Разложение результата: сколько бит предсказывает САМА модель против того,
//! сколько реально кодирует арифметический кодер. Разница = накладные кодера.
use cmix_lite::cm::compress;
use cmix_lite::config::Config;
use cmix_lite::model::Model;

fn main() {
    let data = std::fs::read("/tmp/big/py16m.bin").expect("вход");
    let slice = &data[..4 << 20];
    // 1. кодек
    let t0 = std::time::Instant::now();
    let coded = compress(slice, Config::default());
    let dt = t0.elapsed().as_secs_f64();
    // 2. лог-лосс самой модели (её собственная оценка длины)
    let mut m = Model::from_config(Config::default());
    let mut bits = 0f64;
    for &b in slice {
        for i in (0..8).rev() {
            let p = m.predict() as f64 / (1u64 << 22) as f64;
            let bit = (b >> i) & 1;
            bits += -((if bit == 1 { p } else { 1.0 - p }).max(1e-12)).log2();
            m.update(bit);
        }
    }
    let n = slice.len() as f64;
    println!("вход {} Б", slice.len());
    println!("модель предсказывает:  {:.4} бит/байт (лог-лосс)", bits / n);
    println!("кодер выдаёт:          {:.4} бит/байт ({} Б)", coded.len() as f64 * 8.0 / n, coded.len());
    println!("накладные кодера:      {:+.4} бит/байт ({:+.3}%)",
             (coded.len() as f64 * 8.0 - bits) / n,
             (coded.len() as f64 * 8.0 / bits - 1.0) * 100.0);
    println!("скорость:              {:.0} КиБ/с", n / 1024.0 / dt);
}
