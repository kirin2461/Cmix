//! Растёт ли польза от порядков 7–10 с размером входа?
use cmix_lite::cm::compress;
use cmix_lite::config::Config;
fn main() {
    let d = std::fs::read("/tmp/big/py16m.bin").expect("вход");
    for mb in [1usize, 4] {
        let s = &d[..mb << 20];
        let t0 = std::time::Instant::now();
        let c = compress(s, Config::default()).len();
        println!("{mb} МиБ: {c} Б  {:.4} бит/байт  {:.0} КиБ/с",
                 c as f64 * 8.0 / s.len() as f64,
                 s.len() as f64 / 1024.0 / t0.elapsed().as_secs_f64());
    }
}
