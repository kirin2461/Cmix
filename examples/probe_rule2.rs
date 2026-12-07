//! Правило по H1(BWT) с добавкой: MTF или без — по наличию длинных серий в BWT-потоке
//! (тоже без модели). Проверка на 25 точках; печатаем ошибочные точки.
use cmix_lite::{bwt, cm};
fn ent(c: &[u64]) -> f64 {
    let t: u64 = c.iter().sum();
    if t == 0 { return 0.0; }
    c.iter().filter(|&&x| x > 0).map(|&x| { let p = x as f64 / t as f64; -p * p.log2() }).sum()
}
fn h1(d: &[u8]) -> f64 {
    let mut j = vec![0u64; 65536];
    let mut m = vec![0u64; 256];
    for w in d.windows(2) { j[(w[0] as usize) << 8 | w[1] as usize] += 1; m[w[0] as usize] += 1; }
    let t: u64 = m.iter().sum();
    (0..256).filter(|&b| m[b] > 0).map(|b| (m[b] as f64 / t as f64) * ent(&j[b*256..b*256+256])).sum()
}
fn runs(d: &[u8]) -> (f64, f64) {
    let mut covered = 0usize;
    let mut i = 0;
    let mut longest = 0;
    while i < d.len() {
        let mut j = i + 1;
        while j < d.len() && d[j] == d[i] { j += 1; }
        let l = j - i;
        if l >= 2 { covered += l; }
        longest = longest.max(l);
        i = j;
    }
    (100.0 * covered as f64 / d.len() as f64, longest as f64)
}
fn main() {
    let cfg = cmix_lite::config::Config::default();
    let mut errs = 0;
    let mut total_cost = 0.0;
    let mut n = 0;
    for f in ["app.log", "data.json", "source.py", "source.rs", "text1m.txt", "text.txt"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let len = data.len();
        for k in 0..5 {
            let a = len * k / 5;
            let b = ((len * (k + 1)) / 5).min(a + (128 << 10));
            if b <= a + 4096 { continue; }
            let d = &data[a..b];
            let head = &d[..(64 << 10).min(d.len())];
            let hb = bwt::encode_blocks(head);
            let hv = h1(&hb);
            let (cov, longest) = runs(&hb);
            // правило
            let pick = if hv >= 2.1 { "raw" } else if cov >= 50.0 || longest >= 256.0 { "mtf" } else { "plain" };
            // факт
            let raw = cm::compress(d, cfg).len();
            let bl = bwt::encode_blocks(d);
            let m1 = 1 + cm::compress(&bwt::rle2_encode(&bwt::mtf_encode(&bl)), cfg).len();
            let m2 = 1 + cm::compress(&bwt::rle2_encode(&bl), cfg).len();
            let (fact, fact_size) = if raw <= m1 && raw <= m2 { ("raw", raw) } else if m1 <= m2 { ("mtf", m1) } else { ("plain", m2) };
            let pick_size = match pick { "raw" => raw, "mtf" => m1, _ => m2 };
            let cost = (pick_size as f64 / fact_size as f64 - 1.0) * 100.0;
            total_cost += cost;
            n += 1;
            if pick != fact { errs += 1; }
            println!("{f:<10} блок {k}: H1 {hv:5.3} серии {cov:5.1}% longest {longest:6.0} → правило {pick:5} факт {fact:5} цена {cost:5.2}%");
        }
    }
    println!("\nошибок {errs}/{n}, суммарная цена {total_cost:.1}%, в среднем на точку {:.2}%", total_cost / n as f64);
}
