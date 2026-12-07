//! Кандидат 3: почему source.py не выигрывает от BWT. Разложение по вариантам
//! цепочки, длина совпадений (LZP-потенциал) и энтропии.
use cmix_lite::{bwt, cm};
fn ent(counts: &[u64]) -> f64 {
    let t: u64 = counts.iter().sum();
    if t == 0 { return 0.0; }
    counts.iter().filter(|&&c| c > 0).map(|&c| { let p = c as f64 / t as f64; -p * p.log2() }).sum()
}
fn main() {
    let cfg = cmix_lite::config::Config::default();
    let data = std::fs::read("tests/corpus/source.py").unwrap();
    for cut in [64usize << 10, 128 << 10, 256 << 10, 300 << 10] {
        let d = &data[..cut.min(data.len())];
        let raw = cm::compress(d, cfg).len();
        let b = bwt::encode_blocks(d);
        let var = [
            ("BWT", cm::compress(&b, cfg).len()),
            ("+RLE2", cm::compress(&bwt::rle2_encode(&b), cfg).len()),
            ("+MTF", cm::compress(&bwt::mtf_encode(&b), cfg).len()),
            ("+MTF+RLE2", cm::compress(&bwt::rle2_encode(&bwt::mtf_encode(&b)), cfg).len()),
        ];
        // энтропия потока и доля нулей после MTF
        let mtf = bwt::mtf_encode(&b);
        let mut c = vec![0u64; 256];
        for &x in &mtf { c[x as usize] += 1; }
        let zeros = 100.0 * c[0] as f64 / mtf.len() as f64;
        // сколько байт покрывают повторы длиной >= 8 (LZP-потенциал)
        let mut covered = 0usize;
        let mut i = 0usize;
        while i < d.len() {
            let mut best = 0usize;
            if i >= 4 {
                let key = u32::from_le_bytes([d[i-4], d[i-3], d[i-2], d[i-1]]);
                let mut j = i.saturating_sub(4096);
                while j + 4 <= i {
                    if u32::from_le_bytes([d[j], d[j+1], d[j+2], d[j+3]]) == key {
                        let mut l = 0;
                        while i + l < d.len() && d[j + l] == d[i + l] { l += 1; }
                        best = best.max(l);
                    }
                    j += 1;
                }
            }
            if best >= 8 { covered += best; i += best; } else { i += 1; }
        }
        println!("{cut:>7} Б: raw {raw:>7} | {} | нулей после MTF {zeros:>5.1}% | повторы≥8 покрывают {:>5.1}%",
            var.iter().map(|(n, v)| format!("{n} {v}")).collect::<Vec<_>>().join(" "),
            100.0 * covered as f64 / d.len() as f64);
    }
    let mut c = vec![0u64; 256];
    for &x in &data { c[x as usize] += 1; }
    println!("H0(source.py) = {:.3} б/б", ent(&c));
}
