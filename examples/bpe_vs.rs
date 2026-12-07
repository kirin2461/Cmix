//! Выигрывает ли BPE где-нибудь на корпусе, если сравнивать с победителем?
use cmix_lite::{bwt, cm, preprocess};
use cmix_lite::config::Config;
fn main() {
    let cfg = Config::default();
    for f in ["app.log","data.json","random.bin","source.py","source.rs","text.txt","text1m.txt"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let h = if data.len() > 128 << 10 { &data[..128 << 10] } else { &data[..] };
        let raw = cm::compress(h, cfg).len();
        let b = bwt::encode_blocks(h);
        let m1 = 1 + cm::compress(&bwt::rle2_encode(&bwt::mtf_encode(&b)), cfg).len();
        let m2 = 1 + cm::compress(&bwt::rle2_encode(&b), cfg).len();
        let model = preprocess::learn(h);
        let tc = cm::compress(&preprocess::serialize(&model), cfg).len();
        let bc = cm::compress(&preprocess::encode(&model, h), cfg).len();
        let bpe = 8 + tc + bc;
        let best = raw.min(m1).min(m2);
        println!("{f:<14} raw {raw:>7}  bwt+mtf {m1:>7}  bwt {m2:>7}  bpe {bpe:>7} (правил {})  BPE {} победителя на {:.1}%",
            model.rules.len(), if bpe < best {"лучше"} else {"хуже"}, (bpe as f64 / best as f64 - 1.0) * 100.0);
    }
}
