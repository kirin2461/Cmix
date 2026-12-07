//! Замер E8E9-префильтра (подход zpaq/lpaq: только шаблон E8|E9 xx xx xx 00|FF,
//! прибавляем смещение, читая с конца блока). Считаем: сколько совпадений даёт
//! фильтр на реальном x86-коде и на наших текстовых данных (насколько он опасен),
//! и что он делает с потоком BWT+MTF+RLE2.
use cmix_lite::{bwt, cm};

fn e8e9(buf: &mut [u8]) {
    let n = buf.len();
    if n < 5 { return; }
    for i in (0..=n - 5).rev() {
        if (buf[i] & 254) == 0xe8 && ((buf[i + 4].wrapping_add(1)) & 254) == 0 {
            let x = u32::from_le_bytes([buf[i + 1], buf[i + 2], buf[i + 3], 0]);
            let v = (x.wrapping_add(i as u32)) & 0xff_ffff;
            buf[i + 1..i + 4].copy_from_slice(&v.to_le_bytes()[..3]);
        }
    }
}

fn e8e9_undo(buf: &mut [u8]) {
    let n = buf.len();
    if n < 5 { return; }
    for i in 0..=n - 5 {
        if (buf[i] & 254) == 0xe8 && ((buf[i + 4].wrapping_add(1)) & 254) == 0 {
            let x = u32::from_le_bytes([buf[i + 1], buf[i + 2], buf[i + 3], 0]);
            let v = (x.wrapping_sub(i as u32)) & 0xff_ffff;
            buf[i + 1..i + 4].copy_from_slice(&v.to_le_bytes()[..3]);
        }
    }
}

fn count_hits(buf: &[u8]) -> usize {
    let n = buf.len();
    let mut c = 0;
    for i in 0..n.saturating_sub(4) {
        if (buf[i] & 254) == 0xe8 && ((buf[i + 4].wrapping_add(1)) & 254) == 0 { c += 1; }
    }
    c
}

fn main() {
    let cfg = cmix_lite::config::Config::default();
    let mut cases: Vec<(String, Vec<u8>)> = Vec::new();
    for f in ["cmix_elf", "bash_elf", "python_elf"] {
        let p = match f {
            "cmix_elf" => "target/release/cmix".to_string(),
            "bash_elf" => "/bin/bash".to_string(),
            _ => "/usr/bin/python3.13".to_string(),
        };
        if let Ok(d) = std::fs::read(&p) { cases.push((f.into(), d)); }
    }
    for f in ["text.txt", "source.rs", "app.log", "data.json"] {
        cases.push((f.into(), std::fs::read(format!("tests/corpus/{f}")).unwrap()));
    }
    println!("{:<12} {:>9} {:>8} {:>8} {:>11} {:>11} {:>7}", "файл", "байт", "шаблон", "на 1 КБ",
             "raw", "raw+E8E9", "разница");
    for (name, data) in &cases {
        // головы по 256 КиБ, чтобы замер шёл за разумное время
        let d = if data.len() > 256 << 10 { &data[..256 << 10] } else { &data[..] };
        let hits = count_hits(d);
        let raw = cm::compress(d, cfg).len();
        let mut f = d.to_vec();
        e8e9(&mut f);
        // проверка обратимости на копии с обратным проходом
        let mut chk = f.clone();
        e8e9_undo(&mut chk);
        assert_eq!(&chk, d, "E8E9 необратим на {name}");
        let rawf = cm::compress(&f, cfg).len();
        println!("{:<12} {:>9} {:>8} {:>8.1} {:>11} {:>11} {:>6.2}%", name, d.len(), hits,
                 hits as f64 * 1024.0 / d.len() as f64, raw, rawf,
                 (rawf as f64 / raw as f64 - 1.0) * 100.0);
    }
    println!();
    println!("{:<12} {:>11} {:>11} {:>7}   (полный поток BWT+MTF+RLE2)", "файл", "BWT", "BWT+E8E9", "разница");
    for (name, data) in &cases {
        let d = if data.len() > 256 << 10 { &data[..256 << 10] } else { &data[..] };
        let body = |x: &[u8]| -> usize {
            let b = bwt::encode_blocks(x);
            1 + cm::compress(&bwt::rle2_encode(&bwt::mtf_encode(&b)), cfg).len()
        };
        let a = body(d);
        let mut f = d.to_vec();
        e8e9(&mut f);
        let b = body(&f);
        println!("{name:<12} {a:>11} {b:>11} {:>6.2}%", (b as f64 / a as f64 - 1.0) * 100.0);
    }
}
