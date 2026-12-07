//! Проверка находки: BPE поверх BWT-потока на app.log разных размеров + обратимость.
use cmix_lite::{bwt, cm, preprocess};
fn main() {
    let cfg = cmix_lite::config::Config::default();
    let data = std::fs::read("tests/corpus/app.log").unwrap();
    for cut in [64usize << 10, 128 << 10, 192 << 10, 285 << 10] {
        let d = &data[..cut.min(data.len())];
        let b = bwt::encode_blocks(d);
        let cur = 1 + cm::compress(&bwt::rle2_encode(&bwt::mtf_encode(&b)), cfg).len();
        let cur2 = 1 + cm::compress(&bwt::rle2_encode(&b), cfg).len();
        let best_cur = cur.min(cur2);
        let m = preprocess::learn(&b);
        let coded = preprocess::encode(&m, &b);
        let bpe = 8 + cm::compress(&preprocess::serialize(&m), cfg).len() + cm::compress(&coded, cfg).len();
        // обратимость: BPE decode -> BWT decode
        let back = preprocess::decode(&m, &coded).expect("bpe decode");
        let ok = back == b;
        println!("{cut:>7} Б: текущий лучший {best_cur:>7} | BPE(BWT) {bpe:>7} ({:+.2}%) | BWT-поток восстанавливается: {ok}",
            100.0 * (bpe as f64 / best_cur as f64 - 1.0));
    }
    // и для source.py — там BWT+MTF лучше
    let py = std::fs::read("tests/corpus/source.py").unwrap();
    let d = &py[..192 << 10];
    let b = bwt::encode_blocks(d);
    let cur = 1 + cm::compress(&bwt::rle2_encode(&bwt::mtf_encode(&b)), cfg).len();
    let m = preprocess::learn(&b);
    let bpe = 8 + cm::compress(&preprocess::serialize(&m), cfg).len() + cm::compress(&preprocess::encode(&m, &b), cfg).len();
    println!("source.py 192К: текущий {cur} | BPE(BWT) {bpe} ({:+.2}%)", 100.0 * (bpe as f64 / cur as f64 - 1.0));
}
