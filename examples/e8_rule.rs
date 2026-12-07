//! Проверка правила «решать по плотности шаблонов на 192 КиБ голове»: сравнить
//! плотность на голове с фактическим выигрышем фильтра на 512 КиБ.
use cmix_lite::{cm, e8};
fn main() {
    let cfg = cmix_lite::config::Config::default();
    let files = [("exe.bin", "tests/corpus/exe.bin".to_string()), ("bash", "/bin/bash".to_string()),
                 ("python3.13", "/usr/bin/python3.13".to_string()),
                 ("text4m", "tests/corpus/text4m.txt".to_string())];
    for (name, path) in files {
        let data = std::fs::read(&path).unwrap();
        let head = &data[..(192 << 10).min(data.len())];
        let dens = e8::count_patterns(head) as f64 * 1024.0 / head.len() as f64;
        let d = &data[..(512 << 10).min(data.len())];
        let a = cm::compress(d, cfg).len();
        let mut f = d.to_vec();
        e8::encode(&mut f);
        let b = cm::compress(&f, cfg).len();
        let gain = (b as f64 / a as f64 - 1.0) * 100.0;
        println!("{name:<11} плотность на 192К {:>5.1}/КБ → выигрыш на 512К {:+6.2}%  правило(≥2) {}",
            dens, gain, if dens >= 2.0 { "E8" } else { "без E8" });
    }
}
