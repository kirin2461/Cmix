//! Скорость BWT: последовательно против параллели по блокам.
use std::time::Instant;
fn main() {
    let data = std::fs::read("tests/corpus/text4m.txt").expect("корпус");
    for block in [1 << 20, 256 << 10] {
        let t0 = Instant::now();
        let mut n = 0usize;
        for c in data.chunks(block) { n += cmix_lite::bwt::encode(c).0.len(); }
        let seq = t0.elapsed().as_secs_f64();
        // тот же объём через параллельный путь (encode_blocks режет по BLOCK=1 МиБ)
        let t1 = Instant::now();
        let out = cmix_lite::bwt::encode_blocks(&data);
        let par = t1.elapsed().as_secs_f64();
        let back = cmix_lite::bwt::decode_blocks(&out).expect("decode");
        assert_eq!(back, data, "roundtrip");
        println!("блок {block:>7} Б: последовательно {seq:5.2} с ({:5.0} КиБ/с) | encode_blocks {par:5.2} с ({:5.0} КиБ/с) ×{:.2} | поток {} Б",
            data.len() as f64 / 1024.0 / seq, data.len() as f64 / 1024.0 / par, seq / par, out.len());
        let _ = n;
    }
    println!("потоков: {}", cmix_lite::bwt::block_threads(usize::MAX / 2));
}
