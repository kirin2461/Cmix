//! Кандидат 6-остаток: модель ПРОГНОЗИРУЕТ выигрыш BWT, а не пересчитывает?
//! Для каждого файла: признаки на голове 64 КиБ (дёшево) и фактический лучший
//! размер на 192 КиБ с настоящей моделью (дорого). Смотрим, есть ли корреляция.
use cmix_lite::{bwt, cm};
fn ent(counts: &[u64]) -> f64 {
    let t: u64 = counts.iter().sum();
    if t == 0 { return 0.0; }
    counts.iter().filter(|&&c| c > 0).map(|&c| { let p = c as f64 / t as f64; -p * p.log2() }).sum()
}
fn h1(data: &[u8]) -> f64 {
    let mut joint = vec![0u64; 65536];
    let mut marg = vec![0u64; 256];
    for w in data.windows(2) { joint[(w[0] as usize) << 8 | w[1] as usize] += 1; marg[w[0] as usize] += 1; }
    let t: u64 = marg.iter().sum();
    (0..256).filter(|&b| marg[b] > 0).map(|b| (marg[b] as f64 / t as f64) * ent(&joint[b*256..b*256+256])).sum()
}
fn main() {
    let cfg = cmix_lite::config::Config::default();
    println!("{:>12} {:>9} {:>9} {:>9} {:>9} {:>9}  признаки(голова 64К): H1байт BWT-потока, H0, доля нулей", "файл", "raw", "bwt+mtf", "bwt", "факт", "вывод");
    for f in ["app.log", "data.json", "source.py", "source.rs", "text.txt", "text1m.txt", "random.bin"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let big = &data[..(192 << 10).min(data.len())];
        let head = &data[..(64 << 10).min(data.len())];
        let raw = cm::compress(big, cfg).len();
        let b = bwt::encode_blocks(big);
        let m1 = 1 + cm::compress(&bwt::rle2_encode(&bwt::mtf_encode(&b)), cfg).len();
        let m2 = 1 + cm::compress(&bwt::rle2_encode(&b), cfg).len();
        let best = raw.min(m1).min(m2);
        let hb = bwt::encode_blocks(head);
        let hh1 = h1(&hb);
        let mut c = vec![0u64; 256];
        for &x in &hb { c[x as usize] += 1; }
        let hh0 = ent(&c);
        println!("{:>12} {raw:>9} {m1:>9} {m2:>9} {best:>9} {:>8}", f,
            if best < raw { format!("bwt −{:.0}%", 100.0 * (1.0 - best as f64 / raw as f64)) } else { "raw".into() });
        println!("{:>12} {:>9.3} {:>9.3} {:>9.1}%", "  признаки", hh1, hh0, 100.0 * c[0] as f64 / hb.len() as f64);
    }
}
