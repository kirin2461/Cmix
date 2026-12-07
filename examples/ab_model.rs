//! Только модель: 300 КиБ текста, 7 прогонов, медиана. Поток и размер печатаются
//! как контроль неизменности.
use cmix_lite::cm;
use std::time::Instant;
fn main() {
    let cfg = cmix_lite::config::Config::default();
    let data = std::fs::read("tests/corpus/text1m.txt").unwrap();
    let d = &data[..300 << 10];
    let mut v = Vec::new();
    let mut sz = 0;
    for _ in 0..7 {
        let t = Instant::now();
        sz = cm::compress(d, cfg).len();
        v.push(t.elapsed().as_secs_f64());
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("300 КиБ: поток {sz} Б, мин {:.3} медиана {:.3} макс {:.3} → {:5.0} КиБ/с (медиана)",
        v[0], v[v.len()/2], v[v.len()-1], 300.0 / v[v.len()/2]);
}
