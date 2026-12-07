//! Кандидаты 2+3 разом: BPE поверх BWT-потока (словарь = токены BWT-потока),
//! и BPE на raw для source.py. Существующий preprocess::learn/encode.
use cmix_lite::{bwt, cm, preprocess};
fn main() {
    let cfg = cmix_lite::config::Config::default();
    for f in ["source.py", "source.rs", "source.rs", "app.log", "data.json", "text1m.txt"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let d = &data[..(192 << 10).min(data.len())];
        // 1) BPE на сырых данных
        let m = preprocess::learn(d);
        let bpe_raw = 8 + cm::compress(&preprocess::serialize(&m), cfg).len() + cm::compress(&preprocess::encode(&m, d), cfg).len();
        // 2) BPE на BWT-потоке
        let b = bwt::encode_blocks(d);
        let mb = preprocess::learn(&b);
        let bpe_bwt = 8 + cm::compress(&preprocess::serialize(&mb), cfg).len() + cm::compress(&preprocess::encode(&mb, &b), cfg).len();
        // 3) обычный BWT+MTF+RLE2
        let plain = 1 + cm::compress(&bwt::rle2_encode(&bwt::mtf_encode(&b)), cfg).len();
        let raw = cm::compress(d, cfg).len();
        println!("{f:<12} raw {raw:>7} | BWT+MTF+RLE2 {plain:>7} | BPE(raw) {bpe_raw:>7} ({:+.1}%) | BPE(BWT) {bpe_bwt:>7} ({:+.1}%) | правил {}",
            100.0 * (bpe_raw as f64 / raw as f64 - 1.0), 100.0 * (bpe_bwt as f64 / plain as f64 - 1.0), m.rules.len());
    }
}
