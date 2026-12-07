//! Таблица «как было / как стало» для BWT-режима на одном и том же корпусе и
//! одном и том же кодеке. Четыре колонки — те же, что в замере PR-022:
//! raw, BWT, +MTF, +MTF+RLE; плюс проверка обратимости каждой цепочки.
use cmix_lite::config::Config;

fn chain_len(d: &[u8], cfg: Config, with_mtf: bool, use_rle: bool) -> usize {
    let blocks = cmix_lite::bwt::encode_blocks(d);
    let x = if with_mtf { cmix_lite::bwt::mtf_encode(&blocks) } else { blocks };
    let y = if use_rle { cmix_lite::bwt::rle_encode(&x) } else { x };
    9 + cmix_lite::cm::compress(&y, cfg).len()
}

fn main() {
    let cfg = Config::new(0, 192).unwrap();
    println!("{:12} {:>8} {:>10} {:>10} {:>10} {:>10}", "файл", "raw", "BWT", "+MTF", "+MTF+RLE", "выбор");
    for n in ["app.log", "data.json", "source.rs", "source.py", "text1m.txt", "text.txt"] {
        let d = match std::fs::read(format!("tests/corpus/{n}")) {
            Ok(x) => x,
            Err(_) => continue,
        };
        let raw = cmix_lite::cm::compress(&d, cfg).len() + 9;
        let a = chain_len(&d, cfg, false, false);
        let b = chain_len(&d, cfg, true, false);
        let c = chain_len(&d, cfg, true, true);
        let best = *[a, b, c].iter().min().unwrap();
        let pct = |v: usize| (v as f64 / raw as f64 - 1.0) * 100.0;
        println!(
            "{n:12} {raw:>8} {a:>9} {pa:+.1} {b:>7} {pb:+.1} {c:>7} {pc:+.1} {best:>8} {pbest:+.1}",
            pa = pct(a), pb = pct(b), pc = pct(c), pbest = pct(best)
        );
        // обратимость
        for (mtf, rle) in [(false, false), (true, false), (true, true)] {
            let blocks = cmix_lite::bwt::encode_blocks(&d);
            let x = if mtf { cmix_lite::bwt::mtf_encode(&blocks) } else { blocks };
            let y = if rle { cmix_lite::bwt::rle_encode(&x) } else { x };
            let z = if rle { cmix_lite::bwt::rle_decode(&y).unwrap() } else { y };
            let z = if mtf { cmix_lite::bwt::mtf_decode(&z).unwrap() } else { z };
            assert_eq!(cmix_lite::bwt::decode_blocks(&z).unwrap(), d, "{n} mtf={mtf} rle={rle}");
        }
    }
}
