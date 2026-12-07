//! Разложение: сколько бит даёт САМА модель против фактического потока.
//! Разница — накладные кодера + микшера; остаток до энтропии BWT — резерв модели.
use cmix_lite::config::Config;
use cmix_lite::model::Model;

fn model_bits(d: &[u8], cfg: Config) -> f64 {
    let mut m = Model::from_config(cfg);
    let mut bits = 0f64;
    for &b in d {
        for i in (0..8).rev() {
            let p = m.predict() as f64 / (1u64 << 22) as f64;
            let bit = (b >> i) & 1;
            bits += -((if bit == 1 { p } else { 1.0 - p }).clamp(1e-12, 1.0)).log2();
            m.update(bit);
        }
    }
    bits
}

fn main() {
    let cfg = Config::default();
    for n in ["app.log", "data.json", "source.rs"] {
        let d = std::fs::read(format!("tests/corpus/{n}")).unwrap();
        let blocks = cmix_lite::bwt::encode_blocks(&d);
        let with_mtf = matches!(n, "data.json" | "source.rs");
        let stream = if with_mtf {
            cmix_lite::bwt::rle_encode(&cmix_lite::bwt::mtf_encode(&blocks))
        } else {
            cmix_lite::bwt::rle_encode(&blocks)
        };
        let coded = cmix_lite::cm::compress(&stream, cfg).len();
        let bits = model_bits(&stream, cfg);
        let ideal = bits / 8.0;
        println!(
            "{n:10} поток {:>7} Б | кодек {:>7} Б | модель {:>8.0} Б | накладные {:+.1}% | накладные на байт {:.3}",
            stream.len(), coded, ideal,
            (coded as f64 - ideal) / ideal * 100.0,
            coded as f64 - ideal
        );
    }
}
