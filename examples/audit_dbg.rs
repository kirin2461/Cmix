//! Аудит: лог-лосс модели против фактического размера потока.
//! Проверяет лемму THEORY §2.2: избыточность арифметического кодирования.
use cmix_lite::config::Config;
use cmix_lite::model::Model;
use cmix_lite::rc::Encoder;

fn main() {
    let cfg = Config::new(0, 192).unwrap();
    for name in ["text.txt", "app.log", "data.json", "source.rs"] {
        let raw = std::fs::read(format!("tests/corpus/{name}")).unwrap();
        let mut m = Model::from_config(cfg);
        let mut enc = Encoder::new();
        let mut loss = 0.0f64;
        let mut add = |loss: &mut f64, p1: i32, bit: u8| {
            let ps = (1i32 << 22) as f64;
            let p = if bit == 1 { p1 as f64 } else { ps - p1 as f64 };
            *loss += -(p / ps).log2();
        };
        for &b in &raw {
            if let Some((pred, ctx)) = m.predicted_byte() {
                let same = b == pred;
                let p = m.flag_p(ctx);
                add(&mut loss, p, same as u8);
                enc.encode(p, same as u8);
                m.update_flag(ctx, same);
                if same { m.skip_byte(b); continue; }
            }
            for i in (0..8).rev() {
                let bit = (b >> i) & 1;
                let p = m.predict();
                add(&mut loss, p, bit);
                enc.encode(p, bit);
                m.update(bit);
            }
        }
        let n = enc.finish().len();
        let ideal = loss / 8.0;
        let overhead = 100.0 * (n as f64 - ideal) / ideal;
        let flush = 100.0 * 5.0 / ideal;
        println!("{name}: идеал {ideal:.0} Б, поток {n} Б, накладные {overhead:.2}% (флеш 5 Б = {flush:.2}%)");
    }
}
