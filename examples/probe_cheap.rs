//! Насколько решает «дешёвый признак» вместо трёх прогонов CM:
//! H1 BWT-потока против H1 raw. Если порядок отношений устойчив — проба не нужна.
use std::collections::HashMap;
fn h1(d: &[u8]) -> f64 {
    let mut m: HashMap<(u8, u8), u32> = HashMap::new();
    for w in d.windows(2) { *m.entry((w[0], w[1])).or_insert(0) += 1; }
    let mut bits = 0f64;
    let mut tot = 0u32;
    for (&(_, _), &c) in m.iter() {
        bits -= c as f64 * (c as f64 / (d.len() - 1) as f64).log2();
        tot += c;
    }
    let _ = tot;
    bits / (d.len() - 1) as f64
}
fn main() {
    let cfg = cmix_lite::config::Config::default();
    println!("{:12} {:>8} {:>9} {:>9} {:>10} {:>10}", "файл", "rawH1", "bwtH1", "отнош.", "выбор H1", "факт");
    for n in ["app.log", "data.json", "source.rs", "source.py", "text.txt", "text1m.txt", "random.bin"] {
        let d = std::fs::read(format!("tests/corpus/{n}")).unwrap();
        let h = &d[..d.len().min(128 << 10)];
        let b = cmix_lite::bwt::encode_blocks(h);
        let m = cmix_lite::bwt::mtf_encode(&b);
        let mut best_bwt = f64::MAX;
        for s in [cmix_lite::bwt::rle2_encode(&m), cmix_lite::bwt::rle2_encode(&b)] {
            best_bwt = best_bwt.min(h1(&s));
        }
        let r = h1(h);
        let pick = if best_bwt < r { "bwt" } else { "raw" };
        let raw_c = cmix_lite::cm::compress(h, cfg).len();
        let bwt_c = cmix_lite::cm::compress(&cmix_lite::bwt::rle2_encode(&m), cfg).len();
        let fact = if bwt_c < raw_c { "bwt" } else { "raw" };
        println!("{n:12} {r:>8.3} {best_bwt:>9.3} {:>9.3} {pick:>10} {fact:>10}", best_bwt / r);
    }
}
