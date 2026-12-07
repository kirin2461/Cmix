//! Контракт E8E9 (PR-028): фильтр обязан быть обратимым в составе архива,
//! применяться к x86-коду и НЕ применяться к тексту.
use cmix_lite::config::Config;
use cmix_lite::format::{self, Archive};

fn build_one(name: &str, data: Vec<u8>) -> (Vec<u8>, u8) {
    let files = vec![(name.to_string(), data)];
    let arch = format::build(&files, Config::default()).expect("build").arch;
    let mode = Archive::open(&arch).expect("open").entries[0].mode;
    (arch, mode)
}

#[test]
fn elf_gets_filter_and_roundtrips() {
    let data = std::fs::read("tests/corpus/exe.bin").expect("корпус");
    let (arch_e8, mode_e8) = build_one("exe.bin", data.clone());

    // тот же файл без фильтра — сравнение в одном тесте, чтобы разница не зависела
    // от версии модели
    let refused = vec![(name_of(), data.clone())];
    let _ = refused;
    assert!(
        matches!(mode_e8, 4 | 5 | 6),
        "на ELF обязан включиться E8E9-режим, получен {mode_e8}"
    );
    let ar = Archive::open(&arch_e8).expect("open");
    let out = ar.extract_all().expect("extract");
    assert_eq!(out[0].1, data, "ELF после фильтра обязан восстановиться побайтово");

    // сравнение с тем же файлом, сжатым в «сыром» режиме: фильтр обязан помочь
    let raw = cmix_lite::cm::compress(&data, Config::default()).len();
    assert!(
        arch_e8.len() < raw,
        "архив с E8E9 обязан быть меньше raw: {} против {}",
        arch_e8.len(),
        raw
    );
}

fn name_of() -> String {
    "exe.bin".to_string()
}

#[test]
fn text_gets_no_filter() {
    for f in ["text.txt", "source.rs", "app.log", "data.json"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).expect("корпус");
        let (arch, mode) = build_one(f, data.clone());
        assert!(
            matches!(mode, 0 | 1 | 2 | 3),
            "{f}: E8E9 к тексту применяться не должен, получен режим {mode}"
        );
        let out = Archive::open(&arch).expect("open").extract_all().expect("extract");
        assert_eq!(out[0].1, data, "{f}: roundtrip");
    }
}

#[test]
fn filter_roundtrip_on_patterns_and_edges() {
    // плотные шаблоны и границы блоков: 04 — минимальный размер под шаблон
    let mut d = Vec::new();
    for i in 0..2000u32 {
        d.extend_from_slice(&[0xe8, (i % 256) as u8, (i / 3) as u8, (i / 11) as u8, 0]);
        d.push(0x41);
    }
    for cut in [4usize, 5, 6, 100, d.len()] {
        let mut f = d[..cut].to_vec();
        cmix_lite::e8::encode(&mut f);
        cmix_lite::e8::decode(&mut f);
        assert_eq!(&f[..], &d[..cut], "cut={cut}");
    }
}
