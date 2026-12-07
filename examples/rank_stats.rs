//! Кандидат 5: как распределены ранги MTF и какова условная энтропия ранга
//! при известном предыдущем ранге. Три ключевых файла + остальные для контекста.
use cmix_lite::bwt;

fn entropy(counts: &[u64]) -> f64 {
    let total: u64 = counts.iter().sum();
    if total == 0 { return 0.0; }
    let t = total as f64;
    counts.iter().filter(|&&c| c > 0).map(|&c| {
        let p = c as f64 / t;
        -p * p.log2()
    }).sum()
}

fn cond_entropy(prev_bucket: usize, buckets: usize, pairs: &[u32]) -> f64 {
    // H(rank | prev_rank_bucket): совместные счётчики
    let mut joint = vec![0u64; buckets * 257];
    let mut marg = vec![0u64; buckets];
    for &p in pairs {
        let b = (p >> 8) as usize % buckets;   // старшие 8 бит пары: (prev<<8)|rank
        let r = (p & 0xFF) as usize;
        joint[b * 257 + r] += 1;
        marg[b] += 1;
    }
    let total: u64 = marg.iter().sum();
    let mut h = 0.0;
    for b in 0..buckets {
        if marg[b] == 0 { continue; }
        let w = marg[b] as f64 / total as f64;
        h += w * entropy(&joint[b * 257..b * 257 + 257]);
    }
    h
}

fn main() {
    println!("{:<14} {:>7} {:>8} {:>8} {:>8} {:>8} {:>9} {:>9}  вывод", "файл", "байт", "ранг0%", "ранг1%", "ранг≥2%", "H(ранг)", "H(р|р-1)", "выигрыш");
    for f in ["source.rs", "source.py", "text1m.txt", "app.log", "data.json", "text.txt"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let d = &data[..(256 << 10).min(data.len())];
        let blocks = bwt::encode_blocks(d);
        let mtf = bwt::mtf_encode(&blocks);
        let mut counts = vec![0u64; 256];
        for &r in &mtf { counts[r as usize] += 1; }
        let n = mtf.len() as f64;
        let h = entropy(&counts);
        // пары (prev_rank, rank) -> 257 бакетов по старшему байту
        let pairs: Vec<u32> = mtf.windows(2).map(|w| ((w[0] as u32) << 8) | w[1] as u32).collect();
        let hc = cond_entropy(0, 256, &pairs);
        println!("{:<14} {:>7} {:>7.1}% {:>7.1}% {:>7.1}% {:>8.3} {:>8.3} {:>8.3}  {}",
            f, d.len(), 100.0 * counts[0] as f64 / n, 100.0 * counts[1] as f64 / n,
            100.0 * (n - counts[0] as f64 - counts[1] as f64) / n, h, hc, h - hc,
            if h - hc > 0.25 { "есть резерв" } else { "резерва нет" });
    }
    println!("\nб/б — биты на символ ранга; «выигрыш» — сколько снимет условная модель по предыдущему рангу");
}
