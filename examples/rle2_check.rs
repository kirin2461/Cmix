fn main() {
    // сами серии
    for n in [1usize, 2, 3, 4, 5, 255, 256, 257, 1000, 70000] {
        let d: Vec<u8> = vec![0u8; n];
        let e = cmix_lite::bwt::rle2_encode(&d);
        let back = cmix_lite::bwt::rle2_decode(&e).unwrap();
        assert_eq!(back, d, "n={n}");
        println!("серия {n:6} -> {} Б", e.len());
    }
    // смешанный поток
    let mixed: Vec<u8> = (0..5000).map(|i| if i % 7 < 4 { 0 } else { (i % 251 + 1) as u8 }).collect();
    assert_eq!(cmix_lite::bwt::rle2_decode(&cmix_lite::bwt::rle2_encode(&mixed)).unwrap(), mixed);
    println!("смешанный поток: обратимо");
    // на реальных данных
    let cfg = cmix_lite::config::Config::default();
    for n in ["app.log", "data.json", "source.rs", "source.py", "text1m.txt"] {
        let d = std::fs::read(format!("tests/corpus/{n}")).unwrap();
        let m = cmix_lite::bwt::mtf_encode(&cmix_lite::bwt::encode_blocks(&d));
        let a = cmix_lite::cm::compress(&cmix_lite::bwt::rle_encode(&m), cfg).len();
        let b = cmix_lite::cm::compress(&cmix_lite::bwt::rle2_encode(&m), cfg).len();
        let ra = cmix_lite::cm::compress(&cmix_lite::bwt::rle_encode(&cmix_lite::bwt::encode_blocks(&d)), cfg).len();
        let rb = cmix_lite::cm::compress(&cmix_lite::bwt::rle2_encode(&cmix_lite::bwt::encode_blocks(&d)), cfg).len();
        println!("{n:11} MTF: RLE0 {a:>6} RLE2 {b:>6} ({:+.1}%) | без MTF: {ra:>6} -> {rb:>6} ({:+.1}%)",
            (b as f64 / a as f64 - 1.0) * 100.0, (rb as f64 / ra as f64 - 1.0) * 100.0);
    }
}
