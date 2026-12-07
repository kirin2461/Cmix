//! Кандидат 5: сколько снимает условная модель ранга при известном ПРЕДЫДУЩЕМ
//! ранге, в зависимости от алфавита контекста. Для сравнения — H0 и H1 по байту.
use cmix_lite::bwt;
fn ent(counts: &[u64]) -> f64 {
    let t: u64 = counts.iter().sum();
    if t == 0 { return 0.0; }
    counts.iter().filter(|&&c| c > 0).map(|&c| { let p = c as f64 / t as f64; -p * p.log2() }).sum()
}
fn cond(mtf: &[u8], ctx_alphabet: usize) -> f64 {
    let mut joint = vec![0u64; ctx_alphabet * 256];
    let mut marg = vec![0u64; ctx_alphabet];
    for w in mtf.windows(2) {
        let c = (w[0] as usize) % ctx_alphabet;
        joint[c * 256 + w[1] as usize] += 1;
        marg[c] += 1;
    }
    let total: u64 = marg.iter().sum();
    let mut h = 0.0;
    for c in 0..ctx_alphabet {
        if marg[c] == 0 { continue; }
        h += (marg[c] as f64 / total as f64) * ent(&joint[c * 256..c * 256 + 256]);
    }
    h
}
fn main() {
    println!("{:<12} {:>7} {:>7} {:>8} {:>8} {:>8} {:>8}  экономия(лучший)", "файл", "H0", "H1байт", "ctx16", "ctx64", "ctx256", "ctx4");
    for f in ["source.rs", "app.log", "data.json", "source.py", "text1m.txt", "text.txt"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let d = &data[..(256 << 10).min(data.len())];
        let mtf = bwt::mtf_encode(&bwt::encode_blocks(d));
        let mut c = vec![0u64; 65536];
        for w in d.windows(2) { c[(w[0] as usize) << 8 | w[1] as usize] += 1; }
        let mut m = vec![0u64; 256];
        for w in d.windows(2) { m[w[0] as usize] += 1; }
        let h1: f64 = (0..256).filter(|&b| m[b] > 0).map(|b| (m[b] as f64 / (d.len() - 1) as f64) * ent(&c[b * 256..b * 256 + 256])).sum();
        let mut c0 = vec![0u64; 256];
        for &b in d { c0[b as usize] += 1; }
        let h0 = ent(&c0);
        let (a4, a16, a64, a256) = (cond(&mtf, 4), cond(&mtf, 16), cond(&mtf, 64), cond(&mtf, 256));
        // экономия относительно того, что даёт модель сейчас: берём минимум из H(ранг|prev) и H1байт
        let now = h1.min(cond(&mtf, 256));
        let best = a256.min(a64).min(a16).min(a4);
        println!("{f:<12} {h0:>7.3} {h1:>7.3} {a16:>8.3} {a64:>8.3} {a256:>8.3} {a4:>8.3}  {:+.3} б/б", best - now);
    }
}
