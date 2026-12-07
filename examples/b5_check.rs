//! Замер B5: препроцессор + наш кодек против чистого кодека.
use cmix_lite::config::Config;
use cmix_lite::cm::compress;

fn main() {
    let names = ["text.txt", "app.log", "data.json", "source.rs", "source.py", "random.bin", "text1m.txt"];
    let mut base_sum = 0usize;
    let mut bpe_sum = 0usize;
    let mut table_sum = 0usize;
    for n in names {
        let raw = std::fs::read(format!("tests/corpus/{n}")).expect("корпус");
        let cfg = Config::default();
        let base = compress(&raw, cfg).len();
        let train = &raw[..raw.len().min(262_144)];
        let m = cmix_lite::preprocess::learn(train);
        let enc = cmix_lite::preprocess::encode(&m, &raw);
        let table = cmix_lite::preprocess::serialize(&m);
        let table_c = compress(&table, cfg).len();
        let body = compress(&enc, cfg).len();
        let total = body + table_c + 4;
        println!("{n:12} base {base:>7}  bpe {total:>7}  ({:+.2}%)  правил {}", fmt(total, base), m.rules.len());
        base_sum += base;
        bpe_sum += total;
        table_sum += table_c;
    }
    println!("ИТОГО base {base_sum}  bpe {bpe_sum}  ({:+.2}%)  таблицы {table_sum}", fmt(bpe_sum, base_sum));
}

fn fmt(a: usize, b: usize) -> f64 { (a as f64 - b as f64) * 100.0 / b as f64 }
