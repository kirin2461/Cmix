//! Повторяемость A/B: N прогонов на файл, выводим медиану и разброс (шум машины 2 ядра!).
use cmix_lite::cm;
use std::time::Instant;
fn main() {
    let cfg = cmix_lite::config::Config::default();
    let mut all: Vec<f64> = Vec::new();
    for f in ["app.log", "source.py", "text1m.txt", "data.json"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let d = &data[..(256 << 10).min(data.len())];
        let mut v = Vec::new();
        for _ in 0..7 {
            let t = Instant::now();
            let _ = cm::compress(d, cfg);
            v.push(t.elapsed().as_secs_f64());
        }
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        all.extend(v.iter().cloned());
        println!("{f:<12} мин {:.3}  медиана {:.3}  макс {:.3}", v[0], v[v.len()/2], v[v.len()-1]);
    }
    all.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("СУММА по файлам: медиана {:.3} с", all[all.len()/2] );
}
