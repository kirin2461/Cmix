//! Диагностика: какой режим выбирает проба и сколько стоит тело.
use cmix_lite::config::Config;
use cmix_lite::format;

fn main() {
    let cfg = Config::new(0, 192).unwrap();
    for f in ["data.json", "app.log", "text.txt"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let (mode, mtf) = format::probe_choice(&data, cfg);
        let one = [(f.to_string(), data.clone())];
        let arch = format::build(&one, cfg).unwrap();
        println!("{f:<12} байт {} режим {mode} mtf={mtf} архив {}", data.len(), arch.arch.len());
    }
}
