//! Четыре варианта цепочки после BWT: без MTF/RLE, +RLE2, +MTF, +MTF+RLE2.
use cmix_lite::{bwt, cm};
fn main() {
    let cfg = cmix_lite::config::Config::default();
    println!("{:<14} {:>9} {:>9} {:>9} {:>9}  победитель", "файл", "BWT", "+RLE2", "+MTF", "+MTF+RLE2");
    for f in ["app.log","data.json","source.py","source.rs","text.txt","text1m.txt","random.bin"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let h = if data.len() > 256 << 10 { &data[..256 << 10] } else { &data[..] };
        let b = bwt::encode_blocks(h);
        let v = [
            ("BWT", cm::compress(&b, cfg).len()),
            ("+RLE2", cm::compress(&bwt::rle2_encode(&b), cfg).len()),
            ("+MTF", cm::compress(&bwt::mtf_encode(&b), cfg).len()),
            ("+MTF+RLE2", cm::compress(&bwt::rle2_encode(&bwt::mtf_encode(&b)), cfg).len()),
        ];
        let best = v.iter().min_by_key(|x| x.1).unwrap().0;
        println!("{:<14} {:>9} {:>9} {:>9} {:>9}  {best}", f, v[0].1, v[1].1, v[2].1, v[3].1);
    }
}
