//! Качество выбора режима от длины головы пробы: 32/64/128 КиБ.
use cmix_lite::{bwt, cm};
use cmix_lite::config::Config;
fn pick(h: &[u8], cfg: Config) -> (u8, usize, usize, usize) {
    let raw = cm::compress(h, cfg).len();
    let b = bwt::encode_blocks(h);
    let m1 = 1 + cm::compress(&bwt::rle2_encode(&bwt::mtf_encode(&b)), cfg).len();
    let m2 = 1 + cm::compress(&bwt::rle2_encode(&b), cfg).len();
    let mut best = (raw, 0u8);
    if m1 < best.0 { best = (m1, 2); }
    if m2 < best.0 { best = (m2, 3); }
    (best.1, raw, m1, m2)
}
fn main() {
    let cfg = Config::default();
    for f in ["app.log","data.json","random.bin","source.py","source.rs","text.txt","text1m.txt"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        // факт: лучший режим на 128 КиБ голове (эталон)
        let full = if data.len() > 128 << 10 { &data[..128 << 10] } else { &data[..] };
        let truth = pick(full, cfg).0;
        let mut line = format!("{f:<14} эталон(128К)={truth}");
        for len in [16usize << 10, 32 << 10, 64 << 10] {
            let h = &data[..len.min(data.len())];
            let p = pick(h, cfg);
            line += &format!("  {len:>3}:{}{}", p.0, if p.0 == truth { "" } else { "✗" });
        }
        println!("{line}");
    }
}
