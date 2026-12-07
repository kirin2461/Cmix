use cmix_lite::{bwt, cm, e8};
fn main() {
    let data = std::fs::read("tests/corpus/exe.bin").unwrap();
    let cfg = cmix_lite::config::Config::default();
    for len in [32 << 10, 64 << 10, 128 << 10, 256 << 10, data.len()] {
        let d = &data[..len.min(data.len())];
        let pat = e8::count_patterns(d);
        let mut f = d.to_vec();
        e8::encode(&mut f);
        let body = |x: &[u8]| -> usize {
            let b = bwt::encode_blocks(x);
            1 + cm::compress(&bwt::rle2_encode(&bwt::mtf_encode(&b)), cfg).len()
        };
        let a = body(d);
        let b = body(&f);
        let raw = cm::compress(d, cfg).len();
        let rawf = cm::compress(&f, cfg).len();
        let pick = cmix_lite::format::probe_choice(d, cfg);
        println!("len {len:>7}: шаблонов {pat:>5} | bwt {a:>7} bwt+e8 {b:>7} ({:+.2}%) | raw {raw:>7} raw+e8 {rawf:>7} ({:+.2}%) | проба {:?}",
            100.0*(b as f64/a as f64-1.0), 100.0*(rawf as f64/raw as f64-1.0), pick);
    }
}
