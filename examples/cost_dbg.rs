//! Учёт стоимости по ветвям (§II.3: L = −log2 P) — для PROOF и тюнинга.
use cmix_lite::config::Config;
use cmix_lite::model::Model;

fn cost_bits(p1: i32, bit: u8) -> f64 {
    let p = if bit == 1 { p1 as f64 } else { (1i32 << 22) as f64 - p1 as f64 };
    -(p / (1i32 << 22) as f64).log2()
}

fn main() {
    for (name, lr) in [("text.txt", 255u8), ("text.txt", 64), ("text.txt", 192)] {
        let raw = std::fs::read(format!("tests/corpus/{name}")).unwrap();
        let mut m = Model::from_config(Config::new(0, lr).unwrap());
        let (mut c_flag, mut c_bit, mut n_series, mut n_esc, mut n_plain) = (0.0, 0.0, 0, 0, 0);
        for &b in &raw {
            if let Some((pred, ctx)) = m.predicted_byte() {
                let same = b == pred;
                c_flag += cost_bits(m.flag_p(ctx), same as u8);
                m.update_flag(ctx, same);
                if same { n_series += 1; m.skip_byte(b); continue; }
                n_esc += 1;
            } else { n_plain += 1; }
            for i in (0..8).rev() {
                let bit = (b >> i) & 1;
                let p = m.predict();
                c_bit += cost_bits(p, bit);
                m.update(bit);
            }
        }
        println!("{name} lr={lr}: series={n_series} esc={n_esc} plain={n_plain} | flag={:.0}Б bit={:.0}Б total={:.0}Б",
            c_flag / 8.0, c_bit / 8.0, (c_flag + c_bit) / 8.0);
    }
}
