//! Контракт параллельного BWT (PR-024 + PR-027): потоки не должны менять ни один байт
//! потока, блоки обязаны восстановиться, а границы блоков — не смещаться.
use cmix_lite::bwt;

fn same_as_sequential(data: &[u8]) -> Vec<u8> {
    // «эталон»: те же блоки, собранные вручную, без потоков
    let blocks: Vec<&[u8]> = data.chunks(bwt::BLOCK).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
    for c in blocks {
        let (b, p) = bwt::encode(c);
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(&p.to_le_bytes());
        out.extend_from_slice(&b);
    }
    out
}

#[test]
fn parallel_matches_sequential_and_roundtrips() {
    // 3 блока разного типа: текст, около-случайные данные, повтор
    let mut data = std::fs::read("tests/corpus/text1m.txt").expect("корпус");
    data.truncate(bwt::BLOCK + 12345);
    let mut rand_like = Vec::with_capacity(bwt::BLOCK / 2);
    let mut st: u32 = 12345;
    for _ in 0..(bwt::BLOCK / 2) {
        st = st.wrapping_mul(1103515245).wrapping_add(12345);
        rand_like.push((st >> 16) as u8);
    }
    data.extend_from_slice(&rand_like);
    data.extend_from_slice(b"abcabcabcabc");

    let par = bwt::encode_blocks(&data);
    assert_eq!(par, same_as_sequential(&data), "параллельный и последовательный поток обязаны совпасть байт в байт");
    let back = bwt::decode_blocks(&par).expect("decode");
    assert_eq!(back, data, "блоки обязаны восстановиться");
}

#[test]
fn many_blocks_are_stable() {
    // много мелких блоков: проверяем, что разбиение по потокам не теряет и не
    // дублирует блоки (типичная ошибка арифметики chunks_mut/div_ceil)
    let mut data = Vec::new();
    for i in 0..97 {
        let s = format!("блок {i} ");
        data.extend_from_slice(s.as_bytes());
        data.extend(std::iter::repeat(b'a' + (i % 26) as u8).take(i * 7 % 51));
    }
    let par = bwt::encode_blocks(&data);
    assert_eq!(par, same_as_sequential(&data));
    assert_eq!(bwt::decode_blocks(&par).unwrap(), data);
    assert_eq!(bwt::block_threads(0), 1);
    assert_eq!(bwt::block_threads(1), 1);
    assert!(bwt::block_threads(64) >= 1);
}

/// PR-024: BWT на SA-IS обязан давать ту же строку, что и прежний BWT на префиксном
/// удвоении. Проверяется именно поток, а не перестановка: при периодических данных
/// порядок внутри класса равных ротаций произволен, но кодер и LF-декодер работают
/// на одной перестановке, поэтому совпадение потока — правильный критерий.
#[test]
fn sais_bwt_matches_doubling_reference() {
    let corpora = ["text.txt", "source.rs", "data.json", "app.log", "random.bin"];
    for name in corpora {
        let data = std::fs::read(format!("tests/corpus/{name}")).expect("корпус");
        for cut in [1000usize, 40000, data.len()] {
            let d = &data[..cut.min(data.len())];
            if d.is_empty() {
                continue;
            }
            let (got, _) = bwt::encode(d);
            let order = bwt::rotation_array_doubling(d);
            let expect: Vec<u8> = order
                .iter()
                .map(|&p| d[(p as usize + d.len() - 1) % d.len()])
                .collect();
            assert_eq!(got, expect, "{name} ({cut} Б): SA-IS и удвоение обязаны совпасть");
        }
    }
    // малые алфавиты — самый неудобный случай для SA-IS (периодика)
    let mut st: u32 = 7;
    for alpha in [1u8, 2, 3, 5] {
        let mut d = Vec::with_capacity(5000);
        for _ in 0..5000 {
            st = st.wrapping_mul(1103515245).wrapping_add(12345);
            d.push((st >> 16) as u8 % alpha);
        }
        let (got, primary) = bwt::encode(&d);
        let order = bwt::rotation_array_doubling(&d);
        let expect: Vec<u8> = order.iter().map(|&p| d[(p as usize + d.len() - 1) % d.len()]).collect();
        assert_eq!(got, expect, "alpha={alpha}");
        assert_eq!(bwt::decode(&got, primary).unwrap(), d, "alpha={alpha}: roundtrip");
    }
}
