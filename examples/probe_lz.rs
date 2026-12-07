//! PR-037: какие варианты тела выбирает проба после добавления LZ.
use cmix_lite::config::Config;
use cmix_lite::format;

fn main() {
    let cfg = Config::new(0, 192).unwrap();
    for f in ["text.txt", "source.rs", "data.json", "app.log", "source.py"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let (mode, with_mtf) = format::probe_choice(&data, cfg);
        let lz = cmix_lite::lz::encode(&data);
        println!(
            "{f:<12} {} Б  режим {mode} (mtf={with_mtf})  LZ-поток {} Б ({:.1}%)",
            data.len(),
            lz.len(),
            100.0 * lz.len() as f64 / data.len() as f64
        );
    }
}
