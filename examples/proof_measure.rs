//! Измерения для PROOF: сжатие против внешних архиваторов + скорость + golden-хэши.
use cmix_lite::cm;
use cmix_lite::config::Config;
use std::process::Command;
use std::time::Instant;

fn sh(cmd: &str, args: &[&str], input: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn");
    child.stdin.as_mut().expect("stdin").write_all(input).expect("write");
    let out = child.wait_with_output().expect("wait");
    out.stdout
}

fn main() {
    let cfg = Config::default();
    println!("| файл | исходный | cmix-lite | gzip -9 | xz -9 | bzip2 -9 | zstd -19 | vs gzip | КиБ/с |");
    println!("|---|---|---|---|---|---|---|---|---|");
    let mut tot = (0u64, 0u64);
    for name in ["text.txt", "app.log", "data.json", "source.rs", "random.bin"] {
        let path = format!("tests/corpus/{name}");
        let raw = std::fs::read(&path).expect("corpus");
        let t = Instant::now();
        let c = cm::compress(&raw, cfg);
        let dt = t.elapsed().as_secs_f64().max(1e-9);
        assert_eq!(cm::decompress(&c, cfg).expect("decompress"), raw, "{name}: roundtrip");
        let gz = sh("gzip", &["-9", "-c"], &raw).len();
        let xz = sh("xz", &["-9", "-e", "-c"], &raw).len();
        let bz = sh("bzip2", &["-9", "-c"], &raw).len();
        let zs = sh("zstd", &["-19", "-q", "-c"], &raw).len();
        println!(
            "| {name} | {} | {} | {gz} | {xz} | {bz} | {zs} | {:+.1}% | {:.0} |",
            raw.len(),
            c.len(),
            100.0 * (gz as f64 - c.len() as f64) / gz as f64,
            raw.len() as f64 / 1024.0 / dt
        );
        tot.0 += raw.len() as u64;
        tot.1 += c.len() as u64;
    }
    println!("| **итого** | {} | {} | | | | | {:.2}% от исходного | |", tot.0, tot.1, 100.0 * tot.1 as f64 / tot.0 as f64);
}
