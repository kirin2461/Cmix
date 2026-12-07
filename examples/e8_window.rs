//! Какое окно нужно, чтобы решение «E8E9 помогает» было верным, и сколько это стоит.
use cmix_lite::{bwt, cm, e8};
use std::time::Instant;
fn main() {
    let cfg = cmix_lite::config::Config::default();
    let files = [
        ("exe.bin", "tests/corpus/exe.bin".to_string()),
        ("bash", "/bin/bash".to_string()),
        ("python3.13", "/usr/bin/python3.13".to_string()),
    ];
    for (name, path) in files {
        let data = std::fs::read(&path).unwrap();
        print!("{name:<11}");
        for win in [64usize << 10, 192 << 10, 256 << 10] {
            let d = &data[..win.min(data.len())];
            let pat = e8::count_patterns(d);
            let mut f = d.to_vec();
            e8::encode(&mut f);
            let t = Instant::now();
            let raw = cm::compress(d, cfg).len();
            let rawf = cm::compress(&f, cfg).len();
            let t_raw = t.elapsed().as_secs_f64();
            let err = (rawf as f64 / raw as f64 - 1.0) * 100.0;
            print!("  {win:>3}К: пат/КБ {:>4.1} raw{:+6.2}% ({:.1} с)", pat as f64 * 1024.0 / d.len() as f64, err, t_raw);
        }
        println!();
    }
}
