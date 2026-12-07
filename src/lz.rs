//! LZ77-слой перед моделью (PR-037).
//!
//! Зачем: наш кодек силён на порядковых контекстах, но проигрывает классике ровно
//! там, где решают ДЛИННЫЕ повторы — короткий повторяющийся текст, исходники,
//! архив однотипных файлов (это же видно в BENCH.md). Порядковая модель ловит
//! повтор только через match-эксперт и только побайтово, а LZ77 заменяет целый
//! блок на 3–5 байт ссылки.
//!
//! Формат потока — пара команд, обе с varint-длиной:
//!   0x00 <varint n> <n байт>   — литеральная серия (n >= 1)
//!   0x01 <varint len> <varint dist> — повтор: len байт, взятых с расстояния dist
//! Всё остальное — зарезервировано, декодер на нём отказывает (неизвестная команда
//! даёт ошибку, а не мусор на выходе).
//!
//! Декодер проверяет dist <= уже выведено и len в границах — поток с испорченной
//! ссылкой отвергается, а не читает за пределами буфера.

use crate::error::{Error, Result};

/// Минимальное совпадение: короче — дешевле закодировать литералом.
const MIN_MATCH: usize = 4;
/// Максимальная длина одного повтора (ограничение формата, не алгоритма).
const MAX_MATCH: usize = 1 << 16; // PR-038: длинные повторы (блочные копии) до 64 КиБ
/// Окно поиска. Совпадает с размером BWT-блока, памяти хватает.
const WINDOW: usize = 1 << 20; // PR-038: окно 1 МиБ — на архиве каталога это решает
/// Сколько кандидатов в цепочке просматривать: больше — лучше сжатие, медленнее.
const CHAIN: usize = 24;
/// Биты хэш-таблицы позиций.
const HASH_BITS: u32 = 18;

fn hash4(b: &[u8], i: usize) -> usize {
    let v = u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    (v.wrapping_mul(0x9E37_79B9) >> (32 - HASH_BITS)) as usize
}

fn put_varint(out: &mut Vec<u8>, mut v: usize) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn get_varint(s: &[u8], p: &mut usize) -> Result<usize> {
    let mut v = 0usize;
    let mut shift = 0u32;
    loop {
        let b = *s.get(*p).ok_or(Error::BodyTableCorrupt("lz: обрыв varint"))?;
        *p += 1;
        v |= ((b & 0x7F) as usize) << shift;
        if b & 0x80 == 0 {
            return Ok(v);
        }
        shift += 7;
        if shift > 28 {
            return Err(Error::BodyTableCorrupt("lz: varint слишком длинный"));
        }
    }
}

/// Сжать LZ77. Возвращает поток команд; пустой вход — пустой поток.
pub fn encode(data: &[u8]) -> Vec<u8> {
    let n = data.len();
    let mut out = Vec::with_capacity(n);
    if n < MIN_MATCH {
        if !data.is_empty() {
            out.push(0x00);
            put_varint(&mut out, n);
            out.extend_from_slice(data);
        }
        return out;
    }
    let mut head = vec![usize::MAX; 1 << HASH_BITS];
    let mut prev = vec![usize::MAX; n];

    let mut lit_start = 0usize;
    let mut last_dist = 0usize;
    let mut i = 0usize;
    while i + MIN_MATCH <= n {
        let h = hash4(data, i);
        let mut cand = head[h];
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        let mut tries = 0;
        while cand != usize::MAX && tries < CHAIN {
            let dist = i - cand;
            if dist == 0 || dist > WINDOW {
                break;
            }
            // быстрая проверка: байт на позиции best_len должен совпасть.
            // Границы: both cand+best_len и i+best_len обязаны быть < n.
            let probe = best_len.min(n - i - 1);
            if data[cand + probe] == data[i + probe] {
                let mut l = 0usize;
                let max = (n - i).min(MAX_MATCH);
                while l < max && data[cand + l] == data[i + l] {
                    l += 1;
                }
                if l > best_len {
                    best_len = l;
                    best_dist = dist;
                    if l >= MAX_MATCH {
                        break;
                    }
                }
            }
            cand = prev[cand];
            tries += 1;
        }

        // PR-038: кандидат «то же расстояние, что у прошлой ссылки» — частый случай
        // в коде, где структура повторяется через одинаковый шаг.
        if last_dist > 0 && last_dist <= i && best_len < MAX_MATCH {
            let cand = i - last_dist;
            let max = (n - i).min(MAX_MATCH);
            let mut l = 0usize;
            while l < max && data[cand + l] == data[i + l] {
                l += 1;
            }
            if l > best_len {
                best_len = l;
                best_dist = last_dist;
            }
        }

        if best_len >= MIN_MATCH {
            if i > lit_start {
                out.push(0x00);
                put_varint(&mut out, i - lit_start);
                out.extend_from_slice(&data[lit_start..i]);
            }
            if best_dist == last_dist {
                out.push(0x02);
                put_varint(&mut out, best_len);
            } else {
                out.push(0x01);
                put_varint(&mut out, best_len);
                put_varint(&mut out, best_dist);
            }
            last_dist = best_dist;
            // вставить все позиции повтора в цепочку, иначе следующие совпадения хиреют
            let end = (i + best_len).min(n.saturating_sub(MIN_MATCH) + 1);
            let mut j = i;
            while j < end {
                let hh = hash4(data, j);
                prev[j] = head[hh];
                head[hh] = j;
                j += 1;
            }
            i += best_len;
            lit_start = i;
        } else {
            let hh = hash4(data, i);
            prev[i] = head[hh];
            head[hh] = i;
            i += 1;
        }
    }
    if lit_start < n {
        out.push(0x00);
        put_varint(&mut out, n - lit_start);
        out.extend_from_slice(&data[lit_start..]);
    }
    out
}

/// Развернуть поток команд. `want` — ожидаемая длина (из метаданных), служит
/// верхней границей, чтобы испорченный поток не раздулся до гигабайт.
pub fn decode(stream: &[u8], want: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(want.min(1 << 26));
    let mut p = 0usize;
    let mut last_dist = 0usize;
    while p < stream.len() {
        let cmd = stream[p];
        p += 1;
        match cmd {
            0x00 => {
                let len = get_varint(stream, &mut p)?;
                let end = p
                    .checked_add(len)
                    .ok_or(Error::BodyTableCorrupt("lz: длина литералов"))?;
                if end > stream.len() {
                    return Err(Error::BodyTableCorrupt("lz: литералы за концом потока"));
                }
                if out.len() + len > want {
                    return Err(Error::BodyTableCorrupt("lz: выход больше ожидаемого"));
                }
                out.extend_from_slice(&stream[p..end]);
                p = end;
            }
            0x01 | 0x02 => {
                let len = get_varint(stream, &mut p)?;
                let dist = if cmd == 0x02 {
                    if last_dist == 0 {
                        return Err(Error::BodyTableCorrupt("lz: rep без предыдущего расстояния"));
                    }
                    last_dist
                } else {
                    get_varint(stream, &mut p)?
                };
                last_dist = dist;
                if dist == 0 || dist > out.len() || len == 0 || len > MAX_MATCH {
                    return Err(Error::BodyTableCorrupt("lz: ссылка вне уже выведенного"));
                }
                if out.len() + len > want {
                    return Err(Error::BodyTableCorrupt("lz: выход больше ожидаемого"));
                }
                // Ссылки LZ77 могут перекрываться: при `len > dist` источник
                // уже включает байты, добавленные этой же командой. Чтение
                // через `start + k` выходило за текущую длину `out` и могло
                // паниковать на сериях вроде `aaaaaaaa...`.
                for _ in 0..len {
                    let b = out[out.len() - dist];
                    out.push(b);
                }
            }
            _ => return Err(Error::BodyTableCorrupt("lz: неизвестная команда")),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rt(data: &[u8]) {
        let s = encode(data);
        let back = decode(&s, data.len()).expect("decode");
        assert_eq!(back, data, "roundtrip на {} байтах", data.len());
    }

    #[test]
    fn empty_and_tiny() {
        rt(b"");
        rt(b"a");
        rt(b"abc");
        rt(b"abcd");
    }

    #[test]
    fn repeats_shrink() {
        let data: Vec<u8> = b"abcdefgh".iter().copied().cycle().take(10_000).collect();
        let s = encode(&data);
        assert!(s.len() * 10 < data.len(), "LZ обязан сжать периодику: {} из {}", s.len(), data.len());
        rt(&data);
    }

    #[test]
    fn overlapping_copy_commands_expand_from_the_growing_output() {
        // command: literal "a", then repeat the preceding byte 31 times (dist=1).
        let stream = [0x00, 0x01, b'a', 0x01, 0x1f, 0x01];
        assert_eq!(decode(&stream, 32).expect("decode overlap"), vec![b'a'; 32]);
    }

    #[test]
    fn random_stays_stable() {
        let mut x = 0x1234_5678u32;
        let data: Vec<u8> = (0..4096)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x & 0xFF) as u8
            })
            .collect();
        let s = encode(&data);
        assert!(s.len() < data.len() * 2, "на шуме не должно быть раздувания вдвое");
        rt(&data);
    }

    #[test]
    fn overlapping_match_and_boundaries() {
        rt(b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        rt(b"abcabcabcabcabcabcabc");
        let mut v = Vec::new();
        for i in 0..300 {
            v.extend_from_slice(format!("token{i} ").as_bytes());
        }
        rt(&v);
    }

    #[test]
    fn rep_and_long_matches() {
        // структура с одинаковым шагом: код/разметка — типичный случай для 0x02
        let mut v = Vec::new();
        for i in 0..400 {
            v.extend_from_slice(format!("<item id=\"{i}\">value</item>\n").as_bytes());
        }
        let s = encode(&v);
        assert!(s.len() * 4 < v.len(), "серии обязаны сжиматься: {} из {}", s.len(), v.len());
        assert!(s.windows(1).any(|w| w[0] == 0x02), "rep-команда должна встретиться");
        rt(&v);
        // длинный повтор: два одинаковых блока по 40 КиБ
        let block: Vec<u8> = (0..40_000).map(|i| (i * 7 % 251) as u8).collect();
        let mut v2 = block.clone();
        v2.extend_from_slice(&block);
        let s2 = encode(&v2);
        assert!(s2.len() < block.len() / 2, "второй блок обязан стать ссылкой: {}", s2.len());
        rt(&v2);
    }

    #[test]
    fn corrupt_stream_rejected() {
        let data = b"hello world hello world hello world".to_vec();
        let mut s = encode(&data);
        // портим дальнюю ссылку: ставим расстояние больше уже выведенного
        s[0] = 0x01;
        s[1] = 0x05;
        s[2] = 0x7F;
        assert!(decode(&s, data.len()).is_err(), "ссылка вне выведенного обязана отвергаться");
        assert!(decode(&[0x07], data.len()).is_err(), "неизвестная команда обязана отвергаться");
    }
}
