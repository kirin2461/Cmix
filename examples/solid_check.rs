//! B4: сравнение обычного и solid-режима на множестве мелких файлов (source.rs × 40).
use cmix_lite::config::Config;
use cmix_lite::format;

fn main() {
    let cfg = Config::new(0, 192).unwrap();
    let src = std::fs::read("tests/corpus/source.rs").unwrap();
    // множество мелких «похожих» файлов — типичный случай для solid-архива
    let mut files = Vec::new();
    for i in 0..40 {
        let mut d = src.clone();
        d.extend_from_slice(format!("// version {i}\n").as_bytes());
        files.push((format!("f{i:02}.rs"), d));
    }
    let raw: usize = files.iter().map(|(_, d)| d.len()).sum();
    for solid in [false, true] {
        let r = format::build_with(&files, cfg, solid).expect("build");
        let ar = format::Archive::open(&r.arch).expect("open");
        let all = ar.extract_all().expect("extract_all");
        for (e, d) in &all {
            if e.is_dir {
                continue;
            }
            let orig = files.iter().find(|(p, _)| p == &e.path).expect("entry").1.clone();
            assert_eq!(d, &orig, "{}: roundtrip", e.path);
        }
        let ratio = 100.0 * r.arch.len() as f64 / raw as f64;
        println!("solid={solid:<5} {} файлов, {raw} -> {} байт ({ratio:.2}%)", files.len(), r.arch.len());
    }
}
