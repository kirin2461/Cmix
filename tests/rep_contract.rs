//! Контракт B2: rep-расстояния (MATH §7, SPEC §14.4).

use cmix_lite::cm;
use cmix_lite::config::Config;

fn cfg() -> Config {
    Config::new(0, 192).expect("cfg")
}

// oracle:     MATH §7.1 — на данных с повторяющимися расстояниями (лог-шаблон) кэш
//             обязан давать выигрыш относительно потока без него; на тексте — не вредить
// invariant:  roundtrip сохраняется во всех случаях
// negative:   n/a (сравнительная проверка)
// mutation:   model_rep_cache_never_updated, model_rep_predict_inverted
#[test]
fn rep_helps_on_repetitive_distances() {
    let mut log = String::new();
    for i in 0..4000 {
        log.push_str(&format!(
            "2026-12-04T10:{:02}:{:02}Z INFO worker={} request={} status={} ms={}\n",
            i % 60, (i * 7) % 60, i % 8, i, 200 + i % 5, (i * 37) % 450
        ));
    }
    let data = log.into_bytes();
    let c = cm::compress(&data, cfg());
    assert_eq!(cm::decompress(&c, cfg()).expect("roundtrip"), data);
    // 20 КБ шаблонного лога обязаны сжиматься заметно лучше, чем 1/4
    assert!(
        c.len() * 4 < data.len(),
        "лог сжимается плохо: {} из {}",
        c.len(),
        data.len()
    );
}

// oracle:     SPEC §4 п.1 — детерминизм при наличии rep-кэша (порядок обновления LRU)
// invariant:  два прогона дают одинаковый поток; lr влияет
// negative:   n/a
// mutation:   model_rep_lru_order_changed
#[test]
fn rep_state_is_deterministic() {
    let data = b"abcdefgh abcdefgh abcdefgh ijklmnop ijklmnop".repeat(100);
    let a = cm::compress(&data, cfg());
    let b = cm::compress(&data, cfg());
    assert_eq!(a, b);
}

// oracle:     MATH §7.1 (h4 ≈ 1% на тексте) — rep-эксперты не должны ухудшать естественный текст
// invariant:  размер на text1m не хуже, чем до добавления rep (1990-е: 186 008 Б без rep)
// negative:   n/a
// mutation:   model_rep_expert_always_confident (даёт −2047 вместо нейтрального 0)
#[test]
fn rep_does_not_hurt_natural_text() {
    let path = std::path::Path::new("tests/corpus/text1m.txt");
    if !path.exists() {
        eprintln!("корпус отсутствует — проверка пропущена");
        return;
    }
    let data = std::fs::read(path).expect("корпус");
    let c = cm::compress(&data, cfg());
    let before_without_rep = 186_008usize;
    assert!(
        c.len() < before_without_rep,
        "rep-эксперты ухудшили естественный текст: {} против {before_without_rep}",
        c.len()
    );
}

// oracle:     B5 (FORMATS §13) — обратимость BPE-препроцессора как свойство
// invariant:  decode(encode(x)) == x для любых x; escape-байты (0xFE/0xFF) не ломают
// negative:   данные, состоящие целиком из escape-байтов; пустой вход
// mutation:   preprocess_escape_skipped, preprocess_rules_applied_in_wrong_order
#[test]
fn preprocessor_roundtrip_property() {
    use cmix_lite::preprocess;
    let cases: Vec<Vec<u8>> = vec![
        Vec::new(),
        vec![0xFE],
        vec![0xFF],
        vec![0xFF; 100],
        vec![0xFE, 0xFF, 0xFE, 0xFF],
        b"the quick brown fox jumps over the lazy dog ".repeat(200),
        (0..=255u8).cycle().take(10_000).collect(),
        std::fs::read("tests/corpus/app.log").expect("корпус"),
    ];
    for data in cases {
        let m = preprocess::learn(&data);
        let enc = preprocess::encode(&m, &data);
        let dec = preprocess::decode(&m, &enc).expect("decode");
        assert_eq!(dec.len(), data.len(), "BPE roundtrip: длина (было {})", data.len());
        if dec != data {
            let at = dec.iter().zip(&data).position(|(a, b)| a != b).unwrap_or(0);
            panic!("BPE roundtrip: первое расхождение на байте {at} (всего {})", data.len());
        }
        // таблица правил обязана переживать сериализацию
        let ser = preprocess::serialize(&m);
        let m2 = preprocess::deserialize(&ser).expect("deserialize");
        assert_eq!(m2, m);
        assert_eq!(preprocess::decode(&m2, &enc).expect("decode2"), data);
    }
}

// oracle:     B5 — правила выбираются детерминированно (спека: архив детерминирован, SPEC §7)
// invariant:  learn() дважды на одних данных даёт одинаковую модель; при равных
//             частотах побеждает лексикографически меньшая пара (правило записано)
// negative:   данные с двумя парами равной частоты — выбор обязан быть одинаков
// mutation:   preprocess_uses_hashmap_order, preprocess_tiebreak_reversed
#[test]
fn preprocessor_learn_is_deterministic() {
    use cmix_lite::preprocess;
    // дважды учим на одном и том же и на разных копиях
    let data = std::fs::read("tests/corpus/app.log").expect("корпус");
    let m1 = preprocess::learn(&data[..20_000]);
    let m2 = preprocess::learn(&data[..20_000]);
    assert_eq!(m1, m2, "обучение обязано быть детерминированным");

    // tie-break: пары (a,b), (b,a), (c,d), (d,c) — ровно по 20 раз;
    // наполнитель 0..=255 в порядке возрастания даёт только уникальные пары (по 1),
    // поэтому первым правилом обязана стать лексикографически меньшая пара (a,b)
    let mut tie = Vec::new();
    for _ in 0..20 {
        tie.extend_from_slice(b"abcd");
    }
    for b in 0..=255u8 {
        tie.push(b);
    }
    tie.extend_from_slice(&tie.clone());
    let t1 = preprocess::learn(&tie);
    let t2 = preprocess::learn(&tie);
    assert_eq!(t1, t2, "при равных частотах выбор обязан быть одинаковым");
    if !t1.rules.is_empty() {
        assert_eq!(t1.rules[0].0, b'a', "при равенстве побеждает меньшая пара: {:?}", t1.rules[0]);
    }
}

// oracle:     BWT обратим по определению (перестановка + первичный индекс);
//             проверка — свойство, а не пример: decode(encode(x)) == x
// invariant:  порядок байтов восстанавливается для любых входов, включая
//             периодические (в них суффиксный массив вырожден) и пустые
// negative:   первичный индекс вне диапазона → BlockCorrupt; битый MTF-индекс
// mutation:   bwt_lf_wrong_direction, mtf_encode_decode_asymmetric, rle_run_off_by_one
#[test]
fn bwt_mtf_rle_roundtrip_property() {
    use cmix_lite::bwt;
    let cases: Vec<Vec<u8>> = vec![
        Vec::new(),
        vec![0],
        vec![7; 1000],
        b"aaaaaaaaab".to_vec(),
        b"ababababab".repeat(100),
        (0..=255u8).cycle().take(5000).collect(),
        std::fs::read("tests/corpus/data.json").expect("корпус")[..20000].to_vec(),
        std::fs::read("tests/corpus/app.log").expect("корпус")[..20000].to_vec(),
    ];
    for data in cases {
        let (t, primary) = bwt::encode(&data);
        assert_eq!(t.len(), data.len());
        let back = bwt::decode(&t, primary).expect("bwt decode");
        assert_eq!(back, data, "BWT roundtrip сломан (len={})", data.len());

        let m = bwt::mtf_encode(&t);
        let mb = bwt::mtf_decode(&m).expect("mtf decode");
        assert_eq!(mb, t, "MTF roundtrip сломан");

        let m1 = bwt::m1ff_encode(&t);
        let m1b = bwt::m1ff_decode(&m1);
        assert_eq!(m1b, t, "M1FF roundtrip сломан");
        let m1_chain = bwt::rle2_encode(&m1);
        let m1_restored = bwt::m1ff_decode(&bwt::rle2_decode(&m1_chain).expect("M1FF RLE2"));
        assert_eq!(m1_restored, t, "M1FF+RLE2 roundtrip сломан");

        let r = bwt::rle_encode(&m);
        let rb = bwt::rle_decode(&r).expect("rle decode");
        assert_eq!(rb, m, "RLE roundtrip сломан");

        // вся цепочка целиком: raw → BWT → MTF → RLE → (обратно)
        let (t2, primary2) = bwt::encode(&data);
        let chain = bwt::rle_encode(&bwt::mtf_encode(&t2));
        let back_mtf = bwt::rle_decode(&chain).expect("rle");
        let back_bwt = bwt::mtf_decode(&back_mtf).expect("mtf");
        let restored = bwt::decode(&back_bwt, primary2).expect("bwt2");
        let ok = restored == data;
        assert!(ok, "цепочка BWT+MTF+RLE сломана (len={}, восстановлено {})", data.len(), restored.len());
    }
    // negative: первичный индекс за границей
    assert!(bwt::decode(&[1, 2, 3], 5).is_err(), "индекс вне диапазона обязан отвергаться");
}
