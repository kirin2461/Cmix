//! P3' (docs/PHYSICS.md §5.2): проверка предсказания о конечности состояния модели.
//!
//! Теория: для надёжности «одна ошибка на N байт» нужно ≈50 бит состояния на байт
//! (§5.2), ёмкость модели ≈2^29 бит ⇒ деградация на байт должна начаться около
//! 10^7 байт. Альтернативная (скептическая) гипотеза: порядковые таблицы
//! насыщаются гораздо раньше (порядок 6 — 2^21 слотов), и деградация начнётся на
//! 1–2 МиБ, а дальше сжатие на байт выйдет на плато.
//!
//! Критерий (объявлен заранее):
//!   деградация := bits_per_byte(16 МиБ) / bits_per_byte(8 МиБ) − 1.
//!   деградация > +2%  → P3' подтверждена;
//!   −1%…+2%           → плато (скептическая гипотеза), P3' не подтверждена;
//!   < −1%             → сжатие на байт улучшается (память далеко от насыщения).
use cmix_lite::cm::compress;
use cmix_lite::config::Config;

fn main() {
    let data = std::fs::read("/tmp/big/py16m.bin").expect("нужен /tmp/big/mixed16m.bin");
    println!("вход {} байт", data.len());
    let mut prev_bpb = None;
    for &mb in &[1usize, 2, 4, 8, 16] {
        let slice = &data[..mb * (1 << 20)];
        let t0 = std::time::Instant::now();
        let c = compress(slice, Config::default());
        let dt = t0.elapsed().as_secs_f64();
        let bpb = c.len() as f64 * 8.0 / slice.len() as f64;
        let delta = prev_bpb.map(|p: f64| (bpb / p - 1.0) * 100.0);
        println!(
            "{mb:2} МиБ: {:>9} Б  {bpb:.4} бит/байт  {:>6} КиБ/с  {}{}",
            c.len(),
            slice.len() as f64 / 1024.0 / dt,
            delta.map(|d| format!("Δ к предыдущему {d:+.2}%")).unwrap_or_default(),
            if c.len() == slice.len() { "  [stored]" } else { "" }
        );
        prev_bpb = Some(bpb);
    }
}
