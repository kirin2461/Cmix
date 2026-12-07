//! Скорость модели на трёх файлах: единственный критерий (тот же поток, тот же размер).
use cmix_lite::cm;
use std::time::Instant;
fn main() {
    let cfg = cmix_lite::config::Config::default();
    let mut total = 0.0;
    let mut bytes = 0usize;
    for f in ["app.log", "source.py", "text1m.txt"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let d = &data[..(256 << 10).min(data.len())];
        let mut best = f64::MAX;
        let mut sz = 0;
        for _ in 0..2 {
            let t = Instant::now();
            let out = cm::compress(d, cfg);
            best = best.min(t.elapsed().as_secs_f64());
            sz = out.len();
        }
        total += best;
        bytes += d.len();
        println!("{f:<12} {sz:>7} Б  {best:5.3} с  {:5.0} КиБ/с", d.len() as f64 / 1024.0 / best);
    }
    println!("итого {:.3} с, {:.0} КиБ/с", total, bytes as f64 / 1024.0 / total);
}
