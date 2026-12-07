//! Единственный критерий скорости модели: время на 256 КиБ, 5 прогонов, минимум.
use cmix_lite::cm;
use std::time::Instant;
fn main() {
    let cfg = cmix_lite::config::Config::default();
    let mut total = 0.0;
    let mut bytes = 0usize;
    let mut out_bits = 0usize;
    for f in ["app.log", "source.py", "text1m.txt", "data.json"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let d = &data[..(256 << 10).min(data.len())];
        let mut best = f64::MAX;
        let mut sz = 0;
        for _ in 0..5 {
            let t = Instant::now();
            sz = cm::compress(d, cfg).len();
            best = best.min(t.elapsed().as_secs_f64());
        }
        total += best;
        bytes += d.len();
        out_bits += sz;
        println!("{f:<12} {sz:>7} Б  {best:5.3} с  {:5.0} КиБ/с", d.len() as f64 / 1024.0 / best);
    }
    println!("ИТОГО {:.3} с, {:.0} КиБ/с, поток {out_bits} Б", total, bytes as f64 / 1024.0 / total);
}
