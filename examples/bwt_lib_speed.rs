//! Скорость библиотечного пути bwt::encode (1 МиБ) и указатель на decode.
use std::time::Instant;
fn main() {
    let data = std::fs::read("tests/corpus/text4m.txt").expect("корпус");
    let chunk = &data[..1 << 20];
    let t = Instant::now();
    let (enc, prim) = cmix_lite::bwt::encode(chunk);
    let te = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let back = cmix_lite::bwt::decode(&enc, prim).unwrap();
    let td = t.elapsed().as_secs_f64();
    println!("BWT 1 МиБ: encode {:5.0} КиБ/с, decode {:5.0} КиБ/с, roundtrip {}", 1024.0/te, 1024.0/td, back == chunk);
}
