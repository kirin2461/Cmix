//! Контракт range-кодера (SPEC §2) против **независимого** Python-оракула.
//!
//! Оракул: `tests/oracle/rc_oracle.py` — реализация по тексту спеки (не перенос Rust-кода).
//! Эталоны: `tests/golden/rc_oracle.txt` (сгенерированы оракулом, коммитятся в репозиторий).

use cmix_lite::rc::{Decoder, Encoder, PSCALE};

fn load_oracle() -> Vec<(usize, Vec<i32>, Vec<u8>, Vec<u8>)> {
    let raw = include_str!("golden/rc_oracle.txt");
    let mut out = Vec::new();
    for line in raw.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let mut f = line.split('\t');
        let (Some(n), Some(probs), Some(bits), Some(hex)) = (f.next(), f.next(), f.next(), f.next())
        else {
            panic!("битая строка эталона: {line}");
        };
        let n: usize = n.parse().expect("n");
        let probs: Vec<i32> = probs.split(',').map(|v| v.parse().expect("p1")).collect();
        let bits: Vec<u8> = bits.bytes().map(|b| b - b'0').collect();
        let bytes: Vec<u8> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).expect("hex"))
            .collect();
        assert_eq!(probs.len(), n);
        assert_eq!(bits.len(), n);
        out.push((n, probs, bits, bytes));
    }
    assert!(out.len() >= 40, "эталонов слишком мало: {}", out.len());
    out
}

// oracle:     tests/oracle/rc_oracle.py (независимая реализация по SPEC §2)
// invariant:  поток байт-в-байт совпадает с оракулом; декодер восстанавливает биты
// negative:   n/a (позитивная сверка с внешним эталоном)
// mutation:   rc_encode_swapped_branches, rc_shift_low_carry_off, rc_msb_mask_wrong
#[test]
fn rc_streams_match_python_oracle() {
    for (n, probs, bits, expected) in load_oracle() {
        let mut e = Encoder::new();
        for i in 0..n {
            e.encode(probs[i], bits[i]);
        }
        let stream = e.finish();
        assert_eq!(stream, expected, "n={n}: поток не совпал с оракулом");

        let mut d = Decoder::new(&stream);
        let got: Vec<u8> = probs.iter().map(|&p| d.decode(p)).collect();
        assert_eq!(got, bits, "n={n}: декодер не восстановил биты");
        assert!(!d.overread(), "n={n}: неожиданный overread");
    }
}

// oracle:     SPEC §2 п.2 — бит 0 занимает нижнюю часть интервала, бит 1 — верхнюю
// invariant:  P(1) = p1: при p1 > 0.5 единиц должно кодироваться дешевле нуля
// negative:   n/a
// mutation:   rc_encode_swapped_branches (перестановка ветвей) — тест обязан упасть
#[test]
fn rc_orientation_matches_probability_semantics() {
    let p_high = PSCALE * 3 / 4; // ожидаем единицы
    let n = 400usize;
    let mut ones = Encoder::new();
    for _ in 0..n {
        ones.encode(p_high, 1);
    }
    let ones = ones.finish().len();

    let mut zeros = Encoder::new();
    for _ in 0..n {
        zeros.encode(p_high, 0);
    }
    let zeros = zeros.finish().len();

    // сравниваем байты с байтами (в первой редакции теста тут была путаница бит/байт)
    assert!(
        ones < zeros,
        "при p1=0.75 единицы ({ones} Б) должны быть дешевле нулей ({zeros} Б) — \
         значит ветви интервалов перевёрнуты"
    );
}

// oracle:     SPEC §2 п.4 — чтение за концом потока обязан фиксировать overread
// invariant:  overread = true ⇒ кодек обязан вернуть BlockCorrupt (см. codec_contract)
// negative:   поток из 3 байт, декодер требует 5
// mutation:   rc_overread_ignored (убрать флаг) — тест упадёт
#[test]
fn rc_overread_is_detected() {
    let short = [0u8, 0, 0];
    let d = Decoder::new(&short);
    assert!(d.overread(), "декодер обязан сообщить о нехватке байт на инициализации");

    // 16 байт вмещают ~88 бит при p=0.5; 1024 бита обязаны исчерпать поток
    let long = [0xFFu8; 16];
    let mut d2 = Decoder::new(&long);
    assert!(!d2.overread());
    for _ in 0..1024 {
        d2.decode(PSCALE / 2);
    }
    assert!(d2.overread(), "1024 бита по 16 байтам: поток обязан кончиться");
}

// oracle:     SPEC §2 п.1 (round-trip) на псевдослучайных данных (xorshift, фиксированный seed)
// invariant:  декодер повторяет кодер при любых валидных p1, включая границы P_MIN/P_MAX
// negative:   n/a
// mutation:   rc_split_clamp_removed (b может стать 0 или range — интервал нулевой)
#[test]
fn rc_roundtrip_extremes() {
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let pmin = PSCALE >> 7;
    let pmax = PSCALE - (PSCALE >> 7);
    let mut probs = Vec::new();
    let mut bits = Vec::new();
    for i in 0..5000 {
        let p = match i % 4 {
            0 => pmin,
            1 => pmax,
            2 => PSCALE / 2,
            _ => (next() as i32 & (PSCALE - 1)).clamp(pmin, pmax),
        };
        probs.push(p);
        bits.push(((next() >> 33) & 1) as u8);
    }
    let mut e = Encoder::new();
    for i in 0..probs.len() {
        e.encode(probs[i], bits[i]);
    }
    let stream = e.finish();
    let mut d = Decoder::new(&stream);
    for i in 0..probs.len() {
        assert_eq!(d.decode(probs[i]), bits[i], "бит #{i} (p1={})", probs[i]);
    }
}

// oracle:     SPEC §2 п.3 — пустой вход даёт 5 байт флеша
// invariant:  длина потока ровно 5, декодер не читает дальше
// negative:   пустой вход (edge case)
// mutation:   rc_flush_count_wrong (4 вместо 5) — проверка поймает
#[test]
fn rc_empty_stream_is_five_bytes() {
    let stream = Encoder::new().finish();
    assert_eq!(stream.len(), 5, "флеш пустого потока должен быть 5 байт");
    let d = Decoder::new(&stream);
    assert!(!d.overread());
}
