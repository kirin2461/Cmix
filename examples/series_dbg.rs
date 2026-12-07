//! Диагностика: покрытие режима серий и распределение стоимостей (SPEC §14).
use cmix_lite::model::{Model, SERIES_MIN};
use cmix_lite::config::Config;

fn main() {
    for name in ["text.txt", "app.log", "data.json"] {
        let raw = std::fs::read(format!("tests/corpus/{name}")).unwrap();
        let mut m = Model::from_config(Config::new(0, 255).unwrap());
        let mut series = 0usize;
        let mut escape = 0usize;
        let mut bit_bytes = 0usize;
        let mut max_run = 0usize;
        let mut run = 0usize;
        for &b in &raw {
            if let Some((pred, ctx)) = m.predicted_byte() {
                let same = b == pred;
                m.update_flag(ctx, same);
                if same {
                    series += 1; run += 1;
                    if run > max_run { max_run = run; }
                    m.skip_byte(b);
                    continue;
                } else { escape += 1; run = 0; }
            } else { run = 0; }
            for i in (0..8).rev() {
                let bit = (b >> i) & 1;
                let _ = m.predict();
                m.update(bit);
            }
            bit_bytes += 1;
        }
        println!("{name}: bytes={} series={} ({}%) escape={} bitpath={} max_run={} SERIES_MIN={}",
            raw.len(), series, series*100/raw.len().max(1), escape, bit_bytes, max_run, SERIES_MIN);
    }
}
