use cmix_lite::cm;
use cmix_lite::config::Config;
use std::process::Command;
use std::time::Instant;

fn ext(cmd: &str, args: &[&str], input: &[u8]) -> usize {
    use std::io::Write;
    let mut ch = Command::new(cmd).args(args)
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null()).spawn().expect("spawn");
    ch.stdin.as_mut().unwrap().write_all(input).unwrap();
    ch.wait_with_output().unwrap().stdout.len()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let names: Vec<String> = if args.is_empty() {
        ["text.txt","app.log","data.json","source.rs","source.py","random.bin"].iter().map(|s| s.to_string()).collect()
    } else { args };
    let corpus: Vec<(String, Vec<u8>)> = names.iter().map(|n| (n.clone(), std::fs::read(format!("tests/corpus/{n}")).unwrap())).collect();
    let ext_sizes: Vec<(usize, usize, usize)> = corpus.iter().map(|(_, d)| {
        (ext("gzip", &["-9","-c"], d), ext("xz", &["-9","-e","-c"], d), ext("bzip2", &["-9","-c"], d))
    }).collect();
    println!("{:>6} {:>9} {:>8} {:>8} {:>9} {:>9} {:>8} {:>8}", "lr", "file", "cmix", "gzip9", "xz9", "bzip2", "vs_gz", "KiB/s");
    for lr in [192u8] {
        let cfg = Config::new(0, lr).unwrap();
        for (i,(name,d)) in corpus.iter().enumerate() {
            let t = Instant::now();
            let c = cm::compress(d, cfg);
            assert_eq!(cm::decompress(&c, cfg).unwrap(), *d, "roundtrip lr={lr} {name}");
            let dt = t.elapsed().as_secs_f64();
            let (gz, xz, bz) = ext_sizes[i];
            println!("{:>6} {:>9} {:>8} {:>8} {:>9} {:>9} {:>+7.1}% {:>8.0}", lr, name, c.len(), gz, xz, bz,
                100.0*(gz as f64 - c.len() as f64)/gz as f64, d.len() as f64/1024.0/dt);
        }
        println!();
    }
}
