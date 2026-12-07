//! Проверка правила «BWT нужен, если H1 потока после BWT ниже порога» на 25 точках.
//! Признак считается БЕЗ модели (только BWT + гистограмма), факт — тремя прогонами модели.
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
fn main() {
    let cfg = cmix_lite::config::Config::default();
    let mut pts: Vec<(f64, bool, f64)> = Vec::new(); // (H1 bwt, bwt_лучше, размер-штраф если ошиблись)
    for f in ["app.log", "data.json", "source.py", "source.rs", "text1m.txt"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let n = data.len();
        for k in 0..5 {
            let a = (n * k) / 5;
            let b = ((n * (k + 1)) / 5).min(a + (128 << 10));
            if b <= a + 4096 { continue; }
            let d = &data[a..b];
            // признак: BWT (дешёво, модель не нужна)
            let head = &d[..(64 << 10).min(d.len())];
            let hb = h1(&bwt::encode_blocks(head));
            // факт: модель
            let raw = cm::compress(d, cfg).len();
            let bl = bwt::encode_blocks(d);
            let m1 = 1 + cm::compress(&bwt::rle2_encode(&bwt::mtf_encode(&bl)), cfg).len();
            let m2 = 1 + cm::compress(&bwt::rle2_encode(&bl), cfg).len();
            let best_bwt = m1.min(m2);
            let bwt_wins = best_bwt < raw;
            // цена выбора «не лучшего» варианта: выбранный / лучший − 1
            let best = raw.min(best_bwt);
            pts.push((hb, bwt_wins, ((raw.max(best_bwt) as f64 / best as f64) - 1.0) * 100.0));
        }
    }
    println!("точек: {}", pts.len());
    for &(h, w, p) in &pts { println!("  H1(BWT) {h:5.3}  BWT {}  цена ошибки {p:4.1}%", if w { "лучше" } else { "хуже " }); }
    // какое правило лучше: порог по H1
    for thr in [1.8, 2.0, 2.2, 2.4] {
        let (mut err, mut cost) = (0, 0.0);
        for &(h, w, p) in &pts {
            if (h < thr) != w { err += 1; cost += p; }
        }
        println!("порог {thr}: ошибок {err}/{}, цена ошибок {cost:.1}%, в среднем на точку {:.2}%",
            pts.len(), cost / pts.len() as f64);
    }
}
