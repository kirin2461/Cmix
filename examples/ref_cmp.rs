//! Ориентиры внешних кодеков. bzip2 делает ту же связку (BWT+MTF+RLE) —
//! это прямая проверка «наш CM против классики на том же потоке».
use std::io::Write;
fn ext(cmd: &str, args: &[&str], d: &[u8]) -> Option<usize> {
    let mut c = std::process::Command::new(cmd).args(args)
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().ok()?;
    c.stdin.as_mut()?.write_all(d).ok()?;
    Some(c.wait_with_output().ok()?.stdout.len())
}
fn main() {
    for n in ["app.log", "data.json", "source.rs"] {
        let d = std::fs::read(format!("tests/corpus/{n}")).unwrap();
        let blocks = cmix_lite::bwt::encode_blocks(&d);
        let stream = cmix_lite::bwt::rle_encode(&cmix_lite::bwt::mtf_encode(&blocks));
        let ours = cmix_lite::cm::compress(&stream, cmix_lite::config::Config::default()).len();
        let bz = ext("bzip2", &["-9", "-c"], &d).unwrap_or(0);
        let gz = ext("gzip", &["-9", "-c"], &d).unwrap_or(0);
        println!("{n:10} файл {:>7} | наш(поток) {ours:>6} | bzip2 -9 {bz:>6} | gzip -9 {gz:>7}", d.len());
    }
}
