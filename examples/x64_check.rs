//! Кандидат 4 (остаток): 64-битные CALL/JMP через префикс REX.W (48 E8/E9 xx xx xx xx).
//! Проверяем, сколько таких в ELF и что даёт наивный фильтр «+4 байта».
use cmix_lite::cm;
fn main() {
    let cfg = cmix_lite::config::Config::default();
    for (name, path) in [("exe.bin", "tests/corpus/exe.bin"), ("bash", "/bin/bash")] {
        let data = match std::fs::read(path) { Ok(d) => d, Err(_) => continue };
        let d = &data[..(512 << 10).min(data.len())];
        let mut n_e8 = 0usize;
        let mut n_rel32 = 0usize;
        for i in 0..d.len().saturating_sub(6) {
            if (d[i] & 254) == 0xe8 && ((d[i+4].wrapping_add(1)) & 254) == 0 { n_e8 += 1; }
            if d[i] == 0x48 && (d[i+1] & 254) == 0xe8 { n_rel32 += 1; }
        }
        // наивный фильтр rel32: с конца, заменяем 4 байта на (x + i) mod 2^32
        let mut f = d.to_vec();
        for i in (0..d.len().saturating_sub(5)).rev() {
            if f[i] == 0x48 && (f[i+1] & 254) == 0xe8 {
                let x = u32::from_le_bytes([f[i+2], f[i+3], f[i+4], f[i+5]]);
                let v = x.wrapping_add(i as u32);
                f[i+2..i+6].copy_from_slice(&v.to_le_bytes());
            }
        }
        // обратный
        let mut g = f.clone();
        for i in 0..d.len().saturating_sub(5) {
            if g[i] == 0x48 && (g[i+1] & 254) == 0xe8 {
                let x = u32::from_le_bytes([g[i+2], g[i+3], g[i+4], g[i+5]]);
                let v = x.wrapping_sub(i as u32);
                g[i+2..i+6].copy_from_slice(&v.to_le_bytes());
            }
        }
        let ok = g == d;
        let a = cm::compress(d, cfg).len();
        let b = cm::compress(&f, cfg).len();
        println!("{name:<9} {n_e8:>6} шаблонов E8/E9(0|FF), {n_rel32:>5} с префиксом 48 | обратим: {ok} | raw {a} → {b} ({:+.2}%)",
            100.0 * (b as f64 / a as f64 - 1.0));
    }
}
