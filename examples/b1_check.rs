//! B1: накладные расходы на несжимаемых и сжимаемых данных (THEORY §8).
use cmix_lite::cm;
use cmix_lite::config::Config;

fn main() {
    let cfg = Config::new(0, 192).unwrap();
    let mut rnd = vec![0u8; 60000];
    let mut x: u64 = 0x1234_5678_9ABC_DEF0;
    for b in rnd.iter_mut() {
        x ^= x << 13; x ^= x >> 7; x ^= x << 17;
        *b = (x >> 24) as u8;
    }
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("noise 60000", rnd),
        ("zeros 60000", vec![0u8; 60000]),
        ("text1m", std::fs::read("tests/corpus/text1m.txt").unwrap()),
        ("small 40", b"hello, compressed world!".to_vec()),
    ];
    for (name, d) in cases {
        let c = cm::compress(&d, cfg);
        let raw_flag = if d.is_empty() { false } else { c.len() >= d.len() };
        let over = 100.0 * (c.len() as f64 - d.len() as f64) / d.len() as f64;
        assert_eq!(cm::decompress(&c, cfg).unwrap(), d, "{name}: roundtrip");
        println!("{name:>12}: {} -> {} ({over:+.3}%) raw={raw_flag}", d.len(), c.len());
    }
}
