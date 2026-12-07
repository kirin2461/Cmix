//! Можно ли выбирать MTF/без-MTF по длине цепочки RLE2, не гоняя модель?
use cmix_lite::bwt;
use cmix_lite::cm;
use cmix_lite::config::Config;
fn main() {
    let cfg = Config::default();
    println!("{:<14} {:>10} {:>10} {:>10} {:>10}  выбор", "файл", "цепь+MTF", "цепь", "мод+MTF", "мод");
    let mut ok = 0;
    let mut tot = 0;
    for f in ["app.log","data.json","random.bin","source.py","source.rs","text.txt","text1m.txt"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let h = if data.len() > 128 << 10 { &data[..128 << 10] } else { &data[..] };
        let b = bwt::encode_blocks(h);
        let c_mtf = bwt::rle2_encode(&bwt::mtf_encode(&b));
        let c_pl = bwt::rle2_encode(&b);
        let m_mtf = cm::compress(&c_mtf, cfg).len();
        let m_pl = cm::compress(&c_pl, cfg).len();
        let pick_stat = if c_mtf.len() < c_pl.len() { "mtf" } else { "plain" };
        let pick_real = if m_mtf < m_pl { "mtf" } else { "plain" };
        tot += 1;
        if pick_stat == pick_real { ok += 1; }
        println!("{f:<14} {:>10} {:>10} {:>10} {:>10}  {} / {}", c_mtf.len(), c_pl.len(), m_mtf, m_pl, pick_stat, pick_real);
    }
    println!("совпадение выбора: {ok}/{tot}");
}
