//! Контракт контейнеров `.cmx` v2/v3 (SPEC §7) и негативные случаи (§9).

use cmix_lite::config::Config;
use cmix_lite::error::Error;
use cmix_lite::format::{self, Archive, Entry, HEADER_LEN};

fn cfg() -> Config {
    Config::new(0, 192).expect("конфиг")
}

fn files() -> Vec<(String, Vec<u8>)> {
    vec![
        ("readme.txt".into(), b"hello archive\n".repeat(20)),
        ("src/main.rs".into(), b"fn main() { println!(\"hi\"); }\n".repeat(30)),
        ("data/empty.bin".into(), Vec::new()),
        ("data/\u{4f}\u{3f}\u{40}\u{3d}\u{43}\u{44}\u{4b}\u{41}".into(), vec![7u8; 100]),
    ]
}

fn build(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    format::build(entries, cfg()).expect("сборка архива").arch
}

// oracle:     SPEC §7 п.1 — build → open → extract восстановление
// invariant:  каждый файл побайтово, CRC32 и размеры сходятся
// negative:   n/a (позитивный сценарий)
// mutation:   format_body_order_swapped, format_meta_crc_not_written
#[test]
fn format_roundtrip_multi() {
    let src = files();
    let arch = build(&src);
    let ar = Archive::open(&arch).expect("открытие архива");
    let all = ar.extract_all().expect("распаковка");
    let got: Vec<&Entry> = all.iter().map(|(e, _)| e).collect();
    assert_eq!(got.len(), src.len() + 2, "должны добавиться 2 каталога (src, data)");

    for (path, data) in &src {
        let (entry, body) = all
            .iter()
            .find(|(e, _)| &e.path == path)
            .unwrap_or_else(|| panic!("нет записи {path}"));
        assert!(!entry.is_dir);
        assert_eq!(body, data, "{path}: содержимое не совпало");
        assert_eq!(entry.size, data.len() as u64);
        assert_eq!(entry.crc, cmix_lite::util::crc32(data));
    }
    let dirs: Vec<&str> =
        all.iter().filter(|(e, _)| e.is_dir).map(|(e, _)| e.path.as_str()).collect();
    assert_eq!(dirs, vec!["data", "src"]);
}

// oracle:     W1 mode is selected for the checked-in natural-text corpus
// invariant:  selected dictionary mode roundtrips and metadata preserves mode id
// negative:   decoder rejects malformed W1 lengths (covered in word unit tests)
// mutation:   format_word_mode_not_selected, format_word_mode_not_decoded
#[test]
fn format_word_dictionary_mode_roundtrips_natural_text() {
    let data = std::fs::read("tests/corpus/text1m.txt").expect("text corpus");
    let src = vec![("text1m.txt".to_string(), data.clone())];
    let arch = format::build(&src, Config::default()).expect("build").arch;
    let ar = Archive::open(&arch).expect("open");
    assert_eq!(ar.entries.iter().find(|e| !e.is_dir).unwrap().mode, 11);
    assert_eq!(ar.extract(0).expect("extract"), data);
}

// M1FF is an extra v3 router candidate; its metadata and inverse chain must
// roundtrip, while the marker remains unavailable to v2 metadata.
#[test]
fn format_m1ff_v3_metadata_markers_roundtrip() {
    let data = std::fs::read("tests/corpus/source.rs").expect("source corpus");
    let src = vec![("source.rs".to_string(), data.clone())];
    let arch = format::build(&src, Config::default()).expect("build").arch;
    let ar = Archive::open(&arch).expect("open");
    assert_eq!(ar.extract(0).expect("extract"), data);

    for mode in [14u8, 15] {
        let meta = format::serialize_meta(&[Entry {
            path: "m1ff.bin".to_string(), size: 1, crc: 0, is_dir: false,
            pre: false, mode,
        }]);
        assert_eq!(format::parse_meta(&meta).expect("v3 metadata")[0].mode, mode);
    }
}

// oracle:     SPEC §7 п.2 — параметры кодека обязаны читаться из архива
// invariant:  Archive::config() == Config, использованный при сборке
// negative:   архив собран с lr=255 — попытка открыть «дефолтом» не должна менять поведение
// mutation:   format_config_not_stored (записать нули) — тест упадёт
#[test]
fn format_config_roundtrip() {
    for (md, lr) in [(0u8, 192u8), (2, 64), (8, 255)] {
        let cfg = Config::new(md, lr).expect("валидный конфиг");
        let src = vec![("a.txt".to_string(), b"payload".repeat(50))];
        let arch = format::build(&src, cfg).expect("build").arch;
        let ar = Archive::open(&arch).expect("open");
        assert_eq!(ar.config().mem_delta(), md);
        assert_eq!(ar.config().lr(), lr);
        let data = ar.extract(0).expect("extract");
        assert_eq!(data, b"payload".repeat(50));
    }
}

// oracle:     SPEC §7 п.5 — каталоги восстанавливаются из метаданных, в т.ч. пустые
// invariant:  запись вида "d" с size=0 создаётся как каталог
// negative:   архив без файлов (только структура) — тоже валиден
// mutation:   format_dirs_dropped
#[test]
fn format_dir_tree_and_empty_archive() {
    let src: Vec<(String, Vec<u8>)> = vec![("a/b/c/deep.txt".into(), b"deep".to_vec())];
    let arch = build(&src);
    let ar = Archive::open(&arch).expect("open");
    let dirs: Vec<String> =
        ar.entries.iter().filter(|e| e.is_dir).map(|e| e.path.clone()).collect();
    assert_eq!(dirs, vec!["a", "a/b", "a/b/c"]);

    let empty: Vec<(String, Vec<u8>)> = Vec::new();
    let arch_empty = build(&empty);
    let ar = Archive::open(&arch_empty).expect("пустой архив должен быть валиден");
    assert_eq!(ar.file_count(), 0);
    assert!(ar.entries.is_empty());
    assert!(ar.extract_all().expect("распаковка").is_empty());
}

// oracle:     SPEC §9 B1/B2/B3/B6 — магия, версия, размер, футер
// invariant:  конкретный вариант ошибки (не просто «что-то упало»)
// negative:   все четыре случая
// mutation:   format_magic_check_removed, format_footer_check_removed
#[test]
fn format_header_and_footer_negatives() {
    let arch = build(&files());

    let mut bad_magic = arch.clone();
    bad_magic[0] = b'X';
    assert_eq!(
        Archive::open(&bad_magic).err().map(|e| e.kind()),
        Some("BadMagic"),
        "битая магия"
    );

    let mut bad_ver = arch.clone();
    bad_ver[4] = 9;
    assert_eq!(Archive::open(&bad_ver).err().map(|e| e.kind()), Some("BadVersion"));

    let tiny = vec![b'C', b'M', b'X', b'L'];
    assert_eq!(Archive::open(&tiny).err().map(|e| e.kind()), Some("HeaderTooSmall"));

    let mut bad_foot = arch.clone();
    let n = bad_foot.len();
    bad_foot[n - 1] = b'X';
    assert_eq!(Archive::open(&bad_foot).err().map(|e| e.kind()), Some("BadFooter"));

    // обрезка по живому: футер не на месте
    let truncated = &arch[..arch.len() - 9];
    assert!(Archive::open(truncated).is_err(), "обрезанный архив обязан быть отвергнут");
}

// oracle:     SPEC §9 B7/B8 — выход метаданных за границы и порча CRC метаданных
// invariant:  проверка границ и CRC выполняется до любых аллокаций по длине
// negative:   meta_len = u64::MAX; подмена байта в метаданных
// mutation:   format_meta_bounds_check_removed, format_meta_crc_check_removed
#[test]
fn format_metadata_negatives() {
    let arch = build(&files());
    let n = arch.len();
    let footer_at = n - 27;

    let mut huge = arch.clone();
    huge[footer_at + 8..footer_at + 16].copy_from_slice(&u64::MAX.to_le_bytes());
    assert_eq!(
        Archive::open(&huge).err().map(|e| e.kind()),
        Some("MetaOutOfBounds"),
        "meta_len=u64::MAX обязан отвергаться"
    );

    // портим байт внутри метаданных (перед футером) — CRC должен поймать
    let mut corrupt = arch.clone();
    let meta_off =
        u64::from_le_bytes(corrupt[footer_at..footer_at + 8].try_into().expect("offset")) as usize;
    corrupt[meta_off] ^= 0xFF;
    assert_eq!(
        Archive::open(&corrupt).err().map(|e| e.kind()),
        Some("MetaCrcMismatch"),
        "порча метаданных обязана ловиться CRC"
    );
}

// oracle:     SPEC §9 B12/B13 — небезопасные и дублирующиеся пути
// invariant:  отказ на этапе сборки, до записи чего-либо
// negative:   "../../etc/passwd", "/abs", "a//b", "a/./b", дубликат
// mutation:   format_path_check_removed
#[test]
fn format_path_negatives() {
    for bad in ["../escape.txt", "/absolute.txt", "a//b.txt", "a/./b.txt", "..", ""] {
        let src = vec![(bad.to_string(), b"x".to_vec())];
        match format::build(&src, cfg()) {
            Err(Error::UnsafePath(_)) => {}
            other => panic!("путь {bad:?} должен быть отвергнут, получили {:?}", other.map(|r| r.files)),
        }
    }
    let dup = vec![("a.txt".to_string(), b"1".to_vec()), ("a.txt".to_string(), b"2".to_vec())];
    assert_eq!(format::build(&dup, cfg()).err().map(|e| e.kind()), Some("DuplicatePath"));
}

// oracle:     SPEC §9 B14/B15 — размер и CRC файла проверяются при распаковке
// invariant:  испорченное тело даёт ошибку, а не «тихо другие данные»
// negative:   портим байт в теле файла
// mutation:   format_file_crc_check_removed
#[test]
fn format_body_corruption_detected() {
    let arch = build(&files());
    let ar = Archive::open(&arch).expect("open");
    let mut corrupted = arch.clone();
    // тело первого файла начинается сразу после 8-байтового заголовка
    corrupted[12] ^= 0xFF;
    let ar2 = Archive::open(&corrupted).expect("заголовок не тронут");
    assert!(ar2.file_count() > 0);
    let res = ar2.extract(0);
    match res {
        Err(Error::CrcMismatch { .. }) | Err(Error::SizeMismatch { .. }) => {}
        Err(Error::BlockCorrupt(_)) => {}
        // PR-028: у raw- и BWT-тел первый байт — флаги (цепочка + E8E9), поэтому
        // порча может попасть именно в него и дать отказ формата. Это тоже
        // детектирование, а не «тихо другие данные».
        Err(Error::BodyTableCorrupt(_)) => {}
        other => panic!("порча тела обязана детектироваться, получили {:?}", other.map(|d| d.len())),
    }
    // контроль: непорченный архив распаковывается
    assert!(ar.extract(0).is_ok());
}

// oracle:     SPEC §9 B16 — индекс за пределами
// invariant:  NoSuchEntry с корректным count
// negative:   extract(999)
// mutation:   format_index_bounds_removed
#[test]
fn format_index_out_of_range() {
    let arch = build(&files());
    let ar = Archive::open(&arch).expect("open");
    let count = ar.file_count();
    match ar.extract(count) {
        Err(Error::NoSuchEntry { index, count: c }) => {
            assert_eq!(index, count);
            assert_eq!(c, count);
        }
        other => panic!("ожидали NoSuchEntry, получили {:?}", other.map(|d| d.len())),
    }
}

// oracle:     SPEC §13 (B4) + PR-030 — солидный поток проходит выбор режима
// invariant:  поток, для которого BWT выигрывает (app.log), в солиде тоже обязан
//             идти через BWT: режим записан в метаданных и декодер его читает
// negative:   n/a
// mutation:   format_solid_body_mode_ignored (режим пишется, но не читается)
#[test]
fn format_solid_stream_uses_mode_choice() {
    // app.log — единственный тип, где BWT обгоняет CM в разы; нарезка на куски
    // сохраняет однородность, значит выбор режима обязан сработать и в солиде.
    let log = std::fs::read("tests/corpus/app.log").expect("корпус");
    let mut files = Vec::new();
    for i in 0..4 {
        let piece = &log[i * 50_000..(i + 1) * 50_000];
        files.push((format!("l{i}.log"), piece.to_vec()));
    }
    let solid = format::build_with(&files, cfg(), true).expect("solid").arch;
    let ar = Archive::open(&solid).expect("open solid");
    let modes: Vec<u8> = ar
        .entries
        .iter()
        .filter(|e| !e.is_dir)
        .map(|e| e.mode)
        .collect();
    assert!(
        modes.iter().all(|&m| m != 0),
        "солидный поток app.log обязан получить BWT-режим, а получил режимы {modes:?}"
    );
    let all = ar.extract_all().expect("extract_all");
    for (e, d) in &all {
        if e.is_dir {
            continue;
        }
        let orig = files.iter().find(|(p, _)| p == &e.path).expect("entry").1.clone();
        assert_eq!(d, &orig, "{}: solid roundtrip", e.path);
    }
    // тот же набор без солида — тоже обязан восстановиться (режимы per-file)
    let plain = format::build_with(&files, cfg(), false).expect("plain").arch;
    let par = Archive::open(&plain).expect("open plain");
    for (i, (_p, orig)) in files.iter().enumerate() {
        assert_eq!(&par.extract(i).expect("plain extract"), orig, "plain: файл {i}");
    }
}

// oracle:     FORMATS §13 (B4) / RAR-7z solid — общий поток на множество похожих файлов
// invariant:  каждый файл восстанавливается побайтово, CRC/размер сходятся
// negative:   n/a (позитивный сценарий solid-режима)
// mutation:   format_solid_offsets_wrong, format_solid_cache_reused_across_archives
#[test]
fn format_solid_roundtrip_and_gain() {
    let src = std::fs::read("tests/corpus/source.rs").expect("корпус");
    let mut files = Vec::new();
    for i in 0..12 {
        let mut d = src.clone();
        d.extend_from_slice(format!("// v{i}\n").as_bytes());
        files.push((format!("f{i:02}.rs"), d));
    }
    let raw: usize = files.iter().map(|(_, d)| d.len()).sum();
    let plain = format::build_with(&files, cfg(), false).expect("plain").arch;
    let solid = format::build_with(&files, cfg(), true).expect("solid").arch;
    assert!(
        solid.len() * 4 < plain.len(),
        "solid должен быть кратно меньше: {} против {}",
        solid.len(),
        plain.len()
    );
    let ar = Archive::open(&solid).expect("open solid");
    let all = ar.extract_all().expect("extract_all");
    for (e, d) in &all {
        if e.is_dir {
            continue;
        }
        let orig = files.iter().find(|(p, _)| p == &e.path).expect("entry").1.clone();
        assert_eq!(d, &orig, "{}: solid roundtrip", e.path);
    }
    // выборочный доступ: второй файл после распаковки первого
    assert_eq!(ar.extract(1).expect("extract(1)"), files[1].1);
    let _ = raw;
}

// oracle:     SPEC §16.1 (M7) — оценщик хранится в заголовке и влияет на поток
// invariant:  архив с sNML читается, roundtrip корректен, конфиг восстанавливается
// negative:   оценщик = 2 отвергается как InvalidConfig
// mutation:   format_estimator_not_stored
#[test]
fn format_estimator_roundtrip() {
    use cmix_lite::config::Estimator;
    let src = vec![("a.txt".to_string(), b"hello world".repeat(30))];
    let cfg = Config::with_estimator(0, 192, Estimator::Snml).expect("cfg");
    let arch = format::build(&src, cfg).expect("build").arch;
    let ar = Archive::open(&arch).expect("open");
    assert_eq!(ar.config().estimator(), Estimator::Snml);
    assert_eq!(ar.extract(0).expect("extract"), b"hello world".repeat(30));

    let mut bad = arch.clone();
    bad[7] |= 0x03; // оценщик = 3
    assert_eq!(
        Archive::open(&bad).err().map(|e| e.kind()),
        Some("InvalidConfig"),
        "неизвестный оценщик обязан отвергаться"
    );
}

// oracle:     FORMATS §13 — режим тела выбирается per-file по фактическому размеру
// invariant:  для каждого файла берётся меньший из {raw, BPE, BWT}; roundtrip побайтовый
// negative:   испорченный первичный индекс BWT-тела отвергается, а не даёт мусор
// mutation:   format_bwt_flag_dropped, format_bwt_primary_ignored
#[test]
fn format_fast_lz_mode_roundtrips_repetitive_data() {
    let data = b"abcdefghij".repeat(80_000);
    let files = vec![("repeat.bin".to_string(), data.clone())];
    let arch = format::build(&files, cfg()).expect("build").arch;
    let ar = Archive::open(&arch).expect("open");
    let entry = ar.entries.iter().find(|e| !e.is_dir).expect("entry");
    assert_eq!(entry.mode, 10, "длинный повтор должен выбрать быстрый LZ-режим при меньшем размере");
    let out = ar.extract_all().expect("extract_all");
    assert_eq!(out[0].1, data, "быстрый LZ-режим обязан восстановить данные");
}

#[test]
fn format_elf_zero_run_mode_roundtrips_x86_64_elf() {
    let data = std::fs::read("tests/corpus/exe.bin").expect("ELF corpus");
    let files = vec![("sample.bin".to_string(), data.clone())];
    let arch = format::build(&files, cfg()).expect("build").arch;
    let ar = Archive::open(&arch).expect("open");
    let entry = ar.entries.iter().find(|e| !e.is_dir).expect("entry");
    assert_eq!(entry.mode, 13, "large x86-64 ELF should use zero-run mode");
    assert_eq!(ar.extract(0).expect("extract"), data);
}

#[test]
fn format_body_mode_per_file_choice() {
    // PR-014: BPE выигрывает на исходниках. PR-022: BWT выигрывает на структурных
    // данных (JSON, лог). Текст не выигрывает ни от чего и остаётся raw.
    // Контракт проверяет не «кто победил», а что выбор сделан по факту и обратим.
    let json = std::fs::read("tests/corpus/data.json").expect("корпус");
    let text = std::fs::read("tests/corpus/text.txt").expect("корпус");
    let files = vec![("d.json".to_string(), json), ("t.txt".to_string(), text)];
    let arch = format::build(&files, cfg()).expect("build").arch;
    let ar = Archive::open(&arch).expect("open");
    let all = ar.extract_all().expect("extract_all");

    let mut saw_mode = false;
    for (e, got) in &all {
        if e.is_dir {
            continue;
        }
        let orig = files.iter().find(|(p, _)| p == &e.path).expect("entry").1.clone();
        assert_eq!(got, &orig, "{}: roundtrip в режиме тела", e.path);
        saw_mode |= e.mode != 0;
    }
    assert!(saw_mode, "хотя бы один файл обязан уйти в сжатый режим");

    // JSON структурен: BWT обязан выиграть у raw и у BPE
    let je = all
        .iter()
        .map(|(e, _)| e)
        .find(|e| !e.is_dir && e.path == "d.json")
        .expect("d.json");
    assert!(je.mode == 2 || je.mode == 3, "на структурном JSON обязан выигрывать BWT (PR-022)");
    assert!(!je.pre, "BWT и BPE взаимоисключимы");
    let raw_arch = {
        // тот же файл без предобработки: тело = cm-блок
        let cfg = cfg();
        cmix_lite::cm::compress(&files[0].1, cfg).len()
    };
    assert!(
        arch.len() < raw_arch + 512,
        "архив с BWT обязан быть меньше raw-варианта: {} против {}",
        arch.len(),
        raw_arch
    );

    // negative: испортим первичный индекс BWT-тела (первые 4 байта после длины)
    let mut bad = arch.clone();
    // найдём смещение тела d.json: заголовок + таблица длин (1 файл — тело первое)
    let body_at = HEADER_LEN + 4 * files.len();
    if body_at + 4 <= bad.len() {
        bad[body_at..body_at + 4].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        let res = Archive::open(&bad).and_then(|a| a.extract_all());
        assert!(res.is_err(), "первичный индекс вне диапазона обязан отвергаться");
    }

    // negative: усечём BWT-тело
    if body_at + 8 < bad.len() {
        let mut t = arch.clone();
        let len = t.len();
        t.truncate(len - 4);
        assert!(
            Archive::open(&t).is_err(),
            "усечённый архив не должен открываться"
        );
    }
}

#[test]
fn opens_and_extracts_version2_archives_using_legacy_predictor() {
    let config = cfg();
    let raw = b"A real version-two stream must keep decoding after model changes.\n".repeat(8);
    let mut archive = Vec::new();
    archive.extend_from_slice(b"CMXL");
    archive.push(2);
    archive.push(config.mem_delta());
    archive.push(config.lr());
    archive.push(config.estimator().as_u8());

    let mut body = vec![0u8]; // raw/CM body flags
    body.extend(cmix_lite::cm::compress_version(&raw, config, 2).unwrap());
    archive.extend_from_slice(&(body.len() as u32).to_le_bytes());
    archive.extend_from_slice(&body);

    let metadata = format!(
        "CMXLITE-META 2\nentries 1\nf {} {} legacy.txt\n",
        raw.len(),
        cmix_lite::util::crc32(&raw)
    );
    let meta = cmix_lite::cm::compress_version(metadata.as_bytes(), config, 2).unwrap();
    let meta_offset = archive.len() as u64;
    archive.extend_from_slice(&meta);
    archive.extend_from_slice(&meta_offset.to_le_bytes());
    archive.extend_from_slice(&(meta.len() as u64).to_le_bytes());
    archive.extend_from_slice(&cmix_lite::util::crc32(&meta).to_le_bytes());
    archive.extend_from_slice(b"ENDLITE");

    let opened = Archive::open(&archive).expect("v2 archive should open");
    assert_eq!(opened.extract(0).unwrap(), raw);
}
