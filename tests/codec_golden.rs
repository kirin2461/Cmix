//! Golden-векторы кодека: фиксируют детерминированное поведение (SPEC §4 п.1).
//!
//! Как обновлять: `UPDATE_GOLDEN=1 cargo test --release --test codec_golden`.
//! Обновление допускается **только** вместе с обоснованием в PR (почему изменился
//! поток: новая модель/исправление), иначе тест перестаёт что-либо доказывать.

use std::fs;
use std::path::Path;

use cmix_lite::cm;
use cmix_lite::config::Config;

fn fnv1a(data: &[u8]) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn vectors() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("empty", Vec::new()),
        ("one", b"a".to_vec()),
        ("periodic8", b"abcdefgh".repeat(64)),
        ("text_ru", "Съешь же ещё этих мягких французских булок, да выпей чаю. ".repeat(20).into_bytes()),
        ("zeros", vec![0u8; 4096]),
        ("ramp", (0..=255u8).cycle().take(2048).collect()),
    ]
}

// oracle:     детерминизм модели (SPEC §4 п.1) — FNV-1a от сжатого потока
// invariant:  повторный прогон на той же платформе даёт тот же хэш
// negative:   n/a
// mutation:   любая мутация, меняющая поток (например, model_update_skipped)
#[test]
fn codec_golden_vectors_stable() {
    let path = Path::new("tests/golden/codec_vectors.txt");
    let update = std::env::var("UPDATE_GOLDEN").as_deref() == Ok("1");
    let cfg = Config::new(0, 192).expect("cfg");

    let mut produced = String::from("# oracle: cmix-lite v3 (far-context expert), Config::new(0, 192), FNV-1a(поток)\n");
    produced.push_str("# формат: <имя> <сжатых байт> <fnv1a>\n");
    for (name, data) in vectors() {
        let c = cm::compress(&data, cfg);
        produced.push_str(&format!("{name} {} {:016x}\n", c.len(), fnv1a(&c)));
    }

    if update || !path.exists() {
        fs::write(path, &produced).expect("запись эталона");
        eprintln!("эталон создан: {}", path.display());
        return;
    }
    let expected = fs::read_to_string(path).expect("чтение эталона");
    assert_eq!(
        produced, expected,
        "поток кодека изменился. Если это намеренно — обновите эталон \
         (UPDATE_GOLDEN=1) и опишите причину в PR"
    );
}
