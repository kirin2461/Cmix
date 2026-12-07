//! Кандидат 5/«прямое кодирование BWT»: реальная цена адаптивной модели порядка N
//! на потоке после BWT (с оплатой параметров: сглаживание по всему алфавиту 257),
//! против того, что мы платим на своей цепочке BWT+MTF+RLE2.
use cmix_lite::{bwt, cm};
use std::collections::HashMap;

/// Стоимость адаптивной модели порядка `k` на данных (биты): для каждого контекста
/// вероятность (c+1)/(n+257) — это то, что заплатит кодек с нулевым prior.
fn adaptive_cost(data: &[u8], k: usize) -> f64 {
    let mut tab: HashMap<u64, (u32, [u16; 257])> = HashMap::new();
    let mut bits = 0.0;
    let mut h: u64 = 0;
    let mask = if k == 0 { 0 } else { u64::MAX >> (64 - 8 * k) };
    for &b in data {
        let ctx = h & mask;
        let e = tab.entry(ctx).or_insert((0, [0u16; 257]));
        let total = e.0 as f64;
        let c = e.1[b as usize] as f64;
        bits += -((c + 1.0) / (total + 258.0)).log2();
        e.0 += 1;
        e.1[b as usize] += 1;
        h = (h << 8) | b as u64;
    }
    bits
}

fn main() {
    let cfg = cmix_lite::config::Config::default();
    println!("{:<12} {:>8} {:>9} {:>9} {:>9} {:>9} {:>10} {:>8}", "файл", "байт", "мы,б/б", "BWT o1", "BWT o2", "BWT o3", "BWT o4", "лучше нас");
    for f in ["source.rs", "app.log", "data.json", "source.py", "text1m.txt", "text.txt"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let d = &data[..(256 << 10).min(data.len())];
        let body = cm::compress(d, cfg).len();
        let ours = body as f64 * 8.0 / d.len() as f64;
        let b = bwt::encode_blocks(d);
        let costs: Vec<f64> = (1..=4).map(|k| adaptive_cost(&b, k) / d.len() as f64).collect();
        let best = costs.iter().cloned().fold(f64::INFINITY, f64::min);
        println!("{f:<12} {:>8} {ours:>9.3} {:>9.3} {:>9.3} {:>9.3} {:>9.3} {:>9.1}%",
            d.len(), costs[0], costs[1], costs[2], costs[3], (ours / best - 1.0) * 100.0);
    }
    println!("\n«мы,б/б» — наш реальный поток raw-моделью на тех же данных (не архив), «BWT o1..o4» — адаптивная");
    println!("модель порядка k НА ПОТОКЕ ПОСЛЕ BWT со сглаживанием 258. «лучше нас» — насколько лучший вариант меньше нашего.");
}
