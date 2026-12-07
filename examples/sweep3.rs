//! Сравнение до/после B1+B2 на корпусе (с внешними оракулами).
use cmix_lite::cm;
use cmix_lite::config::Config;
use std::time::Instant;

fn main() {
    let cfg = Config::new(0, 192).unwrap();
    let names = ["text.txt", "app.log", "data.json", "source.rs", "source.py", "random.bin", "text1m.txt"];
    println!("{:>14} {:>9} {:>10} {:>9} {:>10} {:>7}", "файл", "размер", "cmix", "бит/байт", "время,с", "КиБ/с");
    let mut tot = 0usize;
    let mut raw = 0usize;
    for n in names {
        let d = std::fs::read(format!("tests/corpus/{n}")).unwrap();
        let t = Instant::now();
        let c = cm::compress(&d, cfg);
        let dt = t.elapsed().as_secs_f64();
        assert_eq!(cm::decompress(&c, cfg).unwrap(), d, "{n}: roundtrip");
        println!("{:>14} {:>9} {:>10} {:>9.3} {:>10.2} {:>7.0}", n, d.len(), c.len(),
            c.len() as f64 * 8.0 / d.len() as f64, dt, d.len() as f64 / 1024.0 / dt);
        tot += c.len();
        raw += d.len();
    }
    println!("{:>14} {:>9} {:>10} ({:.2}% от исходного)", "ИТОГО", raw, tot, 100.0 * tot as f64 / raw as f64);
}
