fn main() {
    for (n, blk) in [(1usize << 20, 1usize << 20), (4 << 20, 1 << 20), (4 << 20, 4 << 20)] {
        let d = std::fs::read("tests/corpus/text4m.txt").unwrap();
        let s = &d[..n.min(d.len())];
        let t = std::time::Instant::now();
        let mut acc = 0usize;
        for c in s.chunks(blk) {
            let (b, _) = cmix_lite::bwt::encode(c);
            acc += b.len();
        }
        let dt = t.elapsed().as_secs_f64();
        println!("{n:>9} Б, блок {blk:>9}: {:>6.2} с ({:.0} КиБ/с)", dt, n as f64 / 1024.0 / dt);
        let _ = acc;
    }
}
