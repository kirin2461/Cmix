//! Масштабирование параллели по блокам. Каждый замер — минимум из 3 прогонов.
use std::time::Instant;
fn main() {
    let base = std::fs::read("tests/corpus/text4m.txt").expect("корпус");
    for mult in [1usize, 2] {
        let mut data = base.clone();
        for _ in 1..mult { data.extend_from_slice(&base); }
        let mut seq = f64::MAX;
        let mut par = f64::MAX;
        for _ in 0..3 {
            let t0 = Instant::now();
            for c in data.chunks(1 << 20) { let _ = cmix_lite::bwt::encode(c); }
            seq = seq.min(t0.elapsed().as_secs_f64());
            let t1 = Instant::now();
            let out = cmix_lite::bwt::encode_blocks(&data);
            par = par.min(t1.elapsed().as_secs_f64());
            assert_eq!(cmix_lite::bwt::decode_blocks(&out).unwrap(), data, "roundtrip");
        }
        println!("{:>2} МиБ, 1 МиБ/блок: посл. {seq:5.2} с ({:5.0} КиБ/с) | паралл. {par:5.2} с ({:5.0} КиБ/с) ×{:.2}",
            data.len() >> 20, data.len() as f64/1024.0/seq, data.len() as f64/1024.0/par, seq/par);
    }
}
