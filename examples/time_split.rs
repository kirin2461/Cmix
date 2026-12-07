//! Сколько времени уходит на выбор режима (пробу) и сколько на само тело.
use cmix_lite::config::Config;
use std::time::Instant;
const FILES: &[&str] = &["app.log","data.json","random.bin","source.py","source.rs","text.txt","text1m.txt"];
fn main() {
    let cfg = Config::default();
    let (mut t_probe, mut t_all, mut total) = (0.0f64, 0.0f64, 0usize);
    for f in FILES {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        total += data.len();
        let t0 = Instant::now();
        let pick = cmix_lite::format::probe_choice(&data, cfg);
        let tp = t0.elapsed().as_secs_f64();
        let t1 = Instant::now();
        let out = cmix_lite::format::encode_one(&data, cfg).unwrap();
        let ta = t1.elapsed().as_secs_f64();
        t_probe += tp; t_all += ta;
        println!("{f:<14} {:>8} Б  проба {:>6.3} с  всё {:>6.3} с  доля {:>5.1}%  выбор {:?}  → {} Б",
            data.len(), tp, ta, 100.0 * tp / ta, pick, out.len());
    }
    println!("ИТОГО проба {t_probe:.3} с из {t_all:.3} с = {:.1}%; скорость {:.0} КиБ/с",
        100.0 * t_probe / t_all, total as f64 / 1024.0 / t_all);
}
