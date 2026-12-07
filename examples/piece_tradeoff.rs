//! PR-038: размен «скорость ↔ размер» при сжатии кусками параллельно.
//! Каждый кусок — новая модель, то есть потеря контекста на стыках.
use cmix_lite::cm;
use cmix_lite::config::Config;
use std::time::Instant;

fn main() {
    let cfg = Config::new(0, 192).unwrap();
    for f in ["text1m.txt", "source.py", "app.log"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let t0 = Instant::now();
        let base = cm::compress(&data, cfg);
        let t_base = t0.elapsed().as_secs_f64();
        println!(
            "{f:<12} {} Б: один поток {} Б за {:.2} с ({:.0} КиБ/с)",
            data.len(),
            base.len(),
            t_base,
            data.len() as f64 / 1024.0 / t_base
        );
        for piece in [1 << 18, 1 << 19, 1 << 20] {
            let t0 = Instant::now();
            let out = cm::compress_pieces(&data, cfg, piece);
            let dt = t0.elapsed().as_secs_f64();
            // проверка обратимости обязательна: куски — новый путь декодера
            let back = cm::decompress(&out, cfg).expect("decode");
            assert_eq!(back, data, "{f}: roundtrip кусками");
            println!(
                "  кусок {:>4} КиБ: {} Б ({:+.2}%) за {:.2} с, ×{:.2} по скорости, rt ok",
                piece / 1024,
                out.len(),
                100.0 * (out.len() as f64 - base.len() as f64) / base.len() as f64,
                dt,
                t_base / dt
            );
        }
    }
}
