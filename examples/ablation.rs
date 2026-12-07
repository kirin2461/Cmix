//! Ablation-стенд: оценщики (KT vs sNML), скорости по порядкам, клип весов.
use cmix_lite::cm;
use cmix_lite::config::{Config, Estimator};

fn total(cfg: Config) -> (usize, Vec<usize>) {
    let names = ["text.txt", "app.log", "data.json", "source.rs", "source.py", "text1m.txt"];
    let mut sizes = Vec::new();
    for n in names {
        let d = std::fs::read(format!("tests/corpus/{n}")).unwrap();
        let c = cm::compress(&d, cfg);
        assert_eq!(cm::decompress(&c, cfg).unwrap(), d, "{n}");
        sizes.push(c.len());
    }
    (sizes.iter().sum(), sizes)
}

fn main() {
    let variants: Vec<(&str, Config)> = vec![
        ("KT  (дефолт)", Config::with_estimator(0, 192, Estimator::Kt).unwrap()),
        ("sNML", Config::with_estimator(0, 192, Estimator::Snml).unwrap()),
        ("KT lr=160", Config::with_estimator(0, 160, Estimator::Kt).unwrap()),
        ("KT lr=224", Config::with_estimator(0, 224, Estimator::Kt).unwrap()),
    ];
    println!("{:<14} {:>8} {:>8} {:>8} {:>8} {:>8} {:>9} {:>9}", "вариант", "text", "app", "data", "src.rs", "src.py", "text1m", "сумма");
    for (name, cfg) in variants {
        let (t, v) = total(cfg);
        println!("{name:<14} {:>8} {:>8} {:>8} {:>8} {:>8} {:>9} {t:>9}", v[0], v[1], v[2], v[3], v[4], v[5]);
    }
}
