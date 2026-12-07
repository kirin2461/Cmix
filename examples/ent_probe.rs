//! Насколько мы далеки от простых энтропийных границ на BWT-потоке.
use std::collections::HashMap;
fn hn(d: &[u8], k: usize) -> f64 {
    let mut m: HashMap<&[u8], HashMap<u8, u32>> = HashMap::new();
    for i in k..d.len() {
        let ctx = &d[i - k..i];
        *m.entry(ctx).or_default().entry(d[i]).or_insert(0) += 1;
    }
    let mut bits = 0f64;
    for c in m.values() {
        let t: u32 = c.values().sum();
        for &v in c.values() {
            let p = v as f64 / t as f64;
            bits -= p * p.log2() * t as f64;
        }
    }
    bits / (d.len() - k) as f64
}
fn main() {
    for n in ["app.log", "data.json", "source.rs", "text1m.txt"] {
        let d = std::fs::read(format!("tests/corpus/{n}")).unwrap();
        let blocks = cmix_lite::bwt::encode_blocks(&d);
        let stream = cmix_lite::bwt::rle_encode(&cmix_lite::bwt::mtf_encode(&blocks));
        let coded = cmix_lite::cm::compress(&stream, cmix_lite::config::Config::default()).len();
        let f = |x: f64| x;
        println!("{n:10} наша {:.3} б/б | H0 {:.3} | H1 {:.3} | H2 {:.3} | H3 {:.3}",
            coded as f64 * 8.0 / d.len() as f64, f(hn(&stream, 0)), hn(&stream, 1), hn(&stream, 2), hn(&stream, 3));
    }
}
