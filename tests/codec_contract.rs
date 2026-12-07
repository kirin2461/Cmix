//! Контракт кодека блока (SPEC §6) и модели (SPEC §4).
//!
//! Ключевое: round-trip — это **свойство**, ошибки — из таблицы §9,
//! а «нет ли деградации» проверяется дифференциальным оракулом (gzip).

use std::io::Write;
use std::process::{Command, Stdio};

use cmix_lite::cm;
use cmix_lite::config::Config;
use cmix_lite::error::Error;

fn cfg() -> Config {
    Config::new(0, 192).expect("дефолтный конфиг")
}

/// Псевдослучайные данные с фиксированным seed (property-генерация без зависимостей).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() >> 24) as u8).collect()
    }
}

fn roundtrip(data: &[u8]) {
    let c = cm::compress(data, cfg());
    let d = cm::decompress(&c, cfg()).expect("декомпрессия не должна падать");
    assert_eq!(d.len(), data.len(), "длина не совпала");
    assert_eq!(d, data, "содержимое не совпало");
}

// oracle:     SPEC §6 п.1 — round-trip как свойство на 7 семействах данных
// invariant:  decompress(compress(x)) == x
// negative:   n/a
// mutation:   model_update_skipped, codec_len_prefix_wrong
#[test]
fn codec_roundtrip_property() {
    let mut r = Rng(0xDEAD_BEEF_1234_5678);
    roundtrip(b"");
    roundtrip(b"a");
    roundtrip(b"\x00");
    roundtrip(&[0xFF; 1]);
    roundtrip(&r.bytes(1));
    roundtrip(&r.bytes(2));
    roundtrip(&r.bytes(7));
    roundtrip(&vec![0u8; 10_000]);
    roundtrip(&vec![0xFFu8; 10_000]);
    roundtrip(&r.bytes(5_000));
    roundtrip("Пример текста с кириллицей, повторённый трижды. ".repeat(50).as_bytes());
    let mut periodic = Vec::new();
    for i in 0..5000 {
        periodic.push(b"abcdefgh"[i % 8]);
    }
    roundtrip(&periodic);
    let all_bytes: Vec<u8> = (0..=255u8).cycle().take(4096).collect();
    roundtrip(&all_bytes);
}

// oracle:     SPEC §6 п.2 — пустой блок = [0x00]
// invariant:  побайтовая форма пустого блока стабильна
// negative:   пустой вход
// mutation:   codec_empty_varint_omitted
#[test]
fn codec_empty_block_format() {
    let c = cm::compress(b"", cfg());
    assert_eq!(c, vec![0u8], "пустой блок должен быть ровно одним нулевым байтом");
    assert!(cm::decompress(&c, cfg()).expect("ok").is_empty());
}

// oracle:     SPEC §9 B5 — длина > 8 ГиБ отвергается
// invariant:  никаких гигантских аллокаций по заголовку
// negative:   varint с длиной 2^40
// mutation:   codec_no_size_limit
#[test]
fn codec_huge_length_rejected() {
    // 2^40 в varint (LEB128): 0x80 0x80 0x80 0x80 0x80 0x20
    // varint кодирует (len<<1)|raw, поэтому 2^41 в заголовке = длина 2^40
    let blob = [0x80u8, 0x80, 0x80, 0x80, 0x80, 0x40, 0, 0, 0, 0, 0];
    match cm::decompress(&blob, cfg()) {
        Err(Error::BlockTooLarge { len }) => assert_eq!(len, 1u64 << 40),
        other => panic!("ожидали BlockTooLarge, получили {other:?}"),
    }
}

// oracle:     SPEC §9 B4 — обрезанный заголовок/поток
// invariant:  ошибка BlockCorrupt, не паника и не «нули»
// negative:   0xFF (незакрытый varint), поток короче 5 байт
// mutation:   codec_truncated_ignored
#[test]
fn codec_truncated_rejected() {
    assert!(matches!(cm::decompress(&[0xFF], cfg()), Err(Error::BlockCorrupt(_))));
    assert!(matches!(
        cm::decompress(&[0xFF, 0xFF, 0xFF], cfg()),
        Err(Error::BlockCorrupt(_))
    ));
    // заявлено 100 байт, а поток — 2 байта
    assert!(matches!(cm::decompress(&[100, 1, 2], cfg()), Err(Error::BlockCorrupt(_))));
}

// oracle:     SPEC §2 п.4 + §6 п.3 — потеря данных в середине потока обязана
//             детектироваться хотя бы по CRC/overread, а не давать «почти верные» байты
// invariant:  любой обрезанный валидный блок ⇒ Err, а не Ok с коротким результатом
// negative:   обрезаем готовый поток побайтово
// mutation:   codec_overread_ignored
#[test]
fn codec_overread_rejected() {
    let data = b"The quick brown fox jumps over the lazy dog. ".repeat(40);
    let c = cm::compress(&data, cfg());
    // отрезаем хвост флеша: декодер упрётся в конец потока
    for cut in [1usize, 3, 5] {
        let truncated = &c[..c.len().saturating_sub(cut)];
        if truncated.len() <= 1 {
            continue;
        }
        match cm::decompress(truncated, cfg()) {
            Err(Error::BlockCorrupt(_)) => {}
            Err(other) => panic!("ожидали BlockCorrupt, получили {other:?}"),
            Ok(out) => panic!("обрезанный поток распакован как валидный ({} байт)", out.len()),
        }
    }
}

// oracle:     SPEC §4 (детерминизм) — одинаковый вход+конфиг ⇒ одинаковые байты
// invariant:  нет зависимости от времени/RNG/порядка вызовов
// negative:   n/a
// mutation:   model_nondeterministic_init (например, недетерминированный хэш-сид)
#[test]
fn codec_is_deterministic() {
    let data = b"determinism check: 1234567890 abcdefghijklmnop".repeat(30);
    let a = cm::compress(&data, cfg());
    let b = cm::compress(&data, cfg());
    assert_eq!(a, b, "сжатие недетерминировано");
    let c = Config::new(0, 255).expect("другой lr");
    let c_stream = cm::compress(&data, c);
    assert_ne!(a, c_stream, "смена lr обязана менять поток (иначе параметр мёртв)");
}

fn external(cmd: &str, args: &[&str], input: &[u8]) -> Option<usize> {
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    child.stdin.as_mut()?.write_all(input).ok()?;
    let out = child.wait_with_output().ok()?;
    Some(out.stdout.len())
}

// oracle:     SPEC §11 + THEORY §II.7 — дифференциальный оракул gzip -9
// invariant:  на тексте/логе/JSON наш архив меньше gzip; на шуме накладные <= 0.2%
// negative:   случайные данные (несжимаемые) — проверяем отсутствие «раздувания»
// mutation:   model_order_tables_disabled (все эксперты выключены) — тест упадёт
#[test]
fn codec_beats_gzip_on_structured_data() {
    let cases: Vec<(&str, Vec<u8>)> = vec![
        (
            "text",
            "Контекстно-смешивающее моделирование объединяет предсказания моделей. \
             The quick brown fox jumps over the lazy dog. "
                .repeat(800)
                .into_bytes(),
        ),
        (
            "log",
            (0..15000)
                .map(|i| {
                    format!("2026-12-04T10:{:02}:{:02}Z INFO worker={} req={} ms={}\n",
                        i % 60, (i * 7) % 60, i % 8, i, (i * 37) % 450)
                })
                .collect::<String>()
                .into_bytes(),
        ),
        (
            "json",
            (0..4000)
                .map(|i| format!("{{\"id\":{i},\"name\":\"user_{i}\",\"score\":{}}}\n", i % 100))
                .collect::<String>()
                .into_bytes(),
        ),
    ];
    // Сравниваем АРХИВ (то, что отдаём пользователю), а не внутренний raw-путь
    // кодекa: с PR-022 структурные данные уходят в BWT-режим контейнера, и
    // именно архив обязан быть меньше gzip -9. Raw-путь остаётся базой для
    // неструктурных данных и проверяется отдельно ниже.
    for (name, data) in cases {
        let ours = cmix_lite::format::build(&[(name.to_string(), data.clone())], cfg())
            .expect("build")
            .arch
            .len();
        let Some(gz) = external("gzip", &["-9", "-c"], &data) else {
            eprintln!("gzip недоступен — дифференциальная проверка {name} пропущена");
            continue;
        };
        // Порог 10% — из замера: text +46%, log +71%, json +87%. На КОРОТКИХ
        // входах выигрыш съедают ~80 байт фиксированных накладных контейнера
        // (заголовок, таблица длин, метаданные, футер), поэтому входы здесь
        // соразмерны архиву — иначе тест проверял бы не кодек, а цену обёртки.
        let gain = 100.0 * (gz as f64 - ours as f64) / gz as f64;
        assert!(gain >= 10.0, "{name}: выигрыш архива к gzip -9 всего {gain:.1}% (нужно ≥10%)");
    }

    let mut r = Rng(7);
    let noise = r.bytes(40_000);
    let ours = cm::compress(&noise, cfg()).len();
    let Some(gz) = external("gzip", &["-9", "-c"], &noise) else {
        return;
    };
    let overhead = 100.0 * (ours as f64 - noise.len() as f64) / noise.len() as f64;
    assert!(
        overhead <= 0.2,
        "накладные на несжимаемых данных {overhead:.2}% (нужно ≤0.2%); gzip={gz}"
    );
}

// oracle:     THEORY §8 / MATH §8 — блок не должен раздувать несжимаемые данные
// invariant:  размер блока <= len + varint + 1 байт флага; содержимое восстанавливается
// negative:   случайные данные, а также «сжатый уже» поток (второе сжатие)
// mutation:   cm_raw_block_flag_ignored, cm_raw_block_length_not_checked
#[test]
fn codec_stored_block_used_for_incompressible() {
    let mut r = Rng(0xC0FFEE);
    for n in [1usize, 40, 1024, 60_000] {
        let data = r.bytes(n);
        let c = cm::compress(&data, cfg());
        let overhead = c.len() - n;
        assert!(
            c.len() >= n,
            "несжимаемые данные не могут сжаться ({n} -> {})",
            c.len()
        );
        assert!(
            overhead <= 3 + 1,
            "накладные {overhead} Б при n={n}: raw-режим не включился"
        );
        assert_eq!(cm::decompress(&c, cfg()).expect("raw"), data);
    }
    // уже сжатый поток — тоже несжимаем для нас
    let inner = cm::compress(&b"aaaa bbbb cccc dddd ".repeat(500), cfg());
    let outer = cm::compress(&inner, cfg());
    assert!(outer.len() <= inner.len() + 4, "двойное сжатие раздувает: {} -> {}", inner.len(), outer.len());
    assert_eq!(cm::decompress(&outer, cfg()).expect("nested"), inner);
}

// oracle:     SPEC §9 B4 — усечённый raw-блок обязан отвергаться
// invariant:  длина полезной нагрузки сверяется с заголовком
// negative:   заголовок обещает 100 байт, а данных 10
// mutation:   cm_raw_length_check_removed
#[test]
fn codec_stored_block_truncated_rejected() {
    let mut blob: Vec<u8> = vec![(((100u64) << 1) | 1) as u8];
    blob.extend_from_slice(&[7u8; 10]);
    match cm::decompress(&blob, cfg()) {
        Err(Error::BlockCorrupt(_)) => {}
        other => panic!("ожидали BlockCorrupt, получили {:?}", other.map(|d| d.len())),
    }
}
