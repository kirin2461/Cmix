//! BWT-режим (PR-022): предобработка, после которой порядковая модель работает
//! на структурных данных точнее.
//!
//! Зачем: наш CM — порядковая модель, она видит «что было до байта». BWT
//! переставляет байты так, что байты с одинаковым ДАЛЬНИМ контекстом оказываются
//! рядом (суффиксная сортировка). После этого порядковая статистика богаче:
//! на `data.json` энтропия порядка 4 падает, а кодек даёт −73%.
//!
//! Обратимость: хранится первичный индекс (позиция исходной строки в матрице),
//! восстановление — через LF-отображение.
//!
//! Суффиксный массив строится SA-IS за O(n) времени и O(n) памяти; старый вариант
//! префиксного удвоения оставлен только как медленный контрольный benchmark.

use crate::error::{Error, Result};
use rayon::prelude::*;

/// Максимальный размер файла, к которому применяем BWT в этой реализации.
pub const MAX_BWT: usize = 8 << 20;

/// Сортировка ЦИКЛИЧЕСКИХ ротаций префиксным удвоением, O(n log² n).
///
/// Важно: раньше здесь была сортировка суффиксов, а `decode` — это LF-обращение
/// для ротаций. Это два разных BWT: на `[1,0,1]` суффиксный вариант давал
/// неверное восстановление. Ротации + LF согласованы (так делает bzip2) и
/// корректны даже для периодических строк, где ротации совпадают.
pub fn rotation_array_doubling(s: &[u8]) -> Vec<u32> {
    let n = s.len();
    if n <= 1 {
        return (0..n as u32).collect();
    }
    let mut sa: Vec<u32> = (0..n as u32).collect();
    let mut rank: Vec<i64> = s.iter().map(|&b| b as i64).collect();
    let mut tmp = vec![0i64; n];
    let mut k = 1usize;
    while k < n {
        let key = |i: usize| -> (i64, i64) { (rank[i], rank[(i + k) % n]) };
        sa.sort_by(|&a, &b| key(a as usize).cmp(&key(b as usize)));
        tmp[sa[0] as usize] = 0;
        for i in 1..n {
            let (pa, pb) = (sa[i - 1] as usize, sa[i] as usize);
            tmp[pb] = tmp[pa] + i64::from(key(pa) != key(pb));
        }
        rank.copy_from_slice(&tmp);
        // Ранги могли стать уникальными раньше — тогда дальше сортировать нечего.
        if rank[sa[n - 1] as usize] == (n - 1) as i64 {
            break;
        }
        k = k.saturating_mul(2);
    }
    sa
}

/// Порядок циклических ротаций через SA-IS: O(n) по времени и O(n) памяти
/// (2n элементов u32). Это замена префиксному удвоению — см. PR-024.
fn rotation_array(s: &[u8]) -> Vec<u32> {
    let n = s.len();
    if n <= 1 {
        return (0..n as u32).collect();
    }
    // `s+s` со сдвигом +1 и сентинелом — сразу в одном буфере, без промежуточных копий.
    let mut t: Vec<u32> = Vec::with_capacity(2 * n + 1);
    t.extend(s.iter().map(|&b| b as u32 + 1));
    t.extend(s.iter().map(|&b| b as u32 + 1));
    t.push(0);
    // Из SA(s+s) берём только индексы < n: суффикс ss[i..] длиной ≥ n начинается
    // с ротации i, поэтому именно эти индексы идут в порядке ротаций.
    crate::sais::suffix_array_of_prepared(&mut t, 256)
        .into_iter()
        .filter(|&i| (i as usize) < n)
        .collect()
}

/// Прямое преобразование: (перестановка, первичный индекс).
pub fn encode(data: &[u8]) -> (Vec<u8>, u32) {
    let n = data.len();
    if n == 0 {
        return (Vec::new(), 0);
    }
    let sa = rotation_array(data);
    let mut out = Vec::with_capacity(n);
    let mut primary = 0u32;
    for (i, &p) in sa.iter().enumerate() {
        let p = p as usize;
        // символ, стоящий ПЕРЕД ротацией p (по кругу)
        out.push(data[(p + n - 1) % n]);
        if p == 0 {
            primary = i as u32;
        }
    }
    (out, primary)
}

/// Обратное преобразование через LF-отображение.
pub fn decode(last: &[u8], primary: u32) -> Result<Vec<u8>> {
    let n = last.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    if primary as usize >= n {
        return Err(Error::BlockCorrupt("bwt: первичный индекс вне диапазона"));
    }
    // counts[c] — сколько раз встречается байт c; start[c] — начало его блока в F
    let mut counts = [0usize; 257];
    for &b in last {
        counts[b as usize + 1] += 1;
    }
    for c in 1..257 {
        counts[c] += counts[c - 1];
    }
    let start = counts;
    // rank[i] — сколько раз last[i] встретился до позиции i
    let mut seen = [0usize; 256];
    let mut lf = vec![0usize; n];
    for (i, &b) in last.iter().enumerate() {
        lf[i] = start[b as usize] + seen[b as usize];
        seen[b as usize] += 1;
    }
    let mut out = vec![0u8; n];
    let mut row = primary as usize;
    for i in (0..n).rev() {
        out[i] = last[row];
        row = lf[row];
    }
    Ok(out)
}

/// MTF: после BWT почти все байты — «тот же, что предыдущий», MTF превращает это
/// в поток нулей (их дальше сжимает RLE).
pub fn mtf_encode(data: &[u8]) -> Vec<u8> {
    let mut tbl: Vec<u8> = (0..=255).collect();
    let mut pos = [0usize; 256];
    for (i, &b) in tbl.iter().enumerate() {
        pos[b as usize] = i;
    }
    let mut out = Vec::with_capacity(data.len());
    for &b in data {
        let j = pos[b as usize];
        out.push(j as u8);
        if j > 0 {
            // сдвиг вверх: обновляем позиции только для затронутого префикса
            for k in (1..=j).rev() {
                let v = tbl[k - 1];
                tbl[k] = v;
                pos[v as usize] = k;
            }
            tbl[0] = b;
            pos[b as usize] = 0;
        }
    }
    out
}

pub fn mtf_decode(data: &[u8]) -> Result<Vec<u8>> {
    let mut tbl: Vec<u8> = (0..=255).collect();
    let mut out = Vec::with_capacity(data.len());
    for &j in data {
        let j = j as usize;
        if j >= tbl.len() {
            return Err(Error::BlockCorrupt("bwt: MTF-индекс вне диапазона"));
        }
        let b = tbl.remove(j);
        out.push(b);
        tbl.insert(0, b);
    }
    Ok(out)
}

/// M1FF variant: move the symbol at list position 1 to the front; symbols
/// found after position 1 move to position 1. Position 0 stays in place.
pub fn m1ff_encode(data: &[u8]) -> Vec<u8> {
    let mut tbl: Vec<u8> = (0..=255).collect();
    let mut pos = [0usize; 256];
    for (i, &b) in tbl.iter().enumerate() { pos[b as usize] = i; }
    let mut out = Vec::with_capacity(data.len());
    for &b in data {
        let j = pos[b as usize];
        out.push(j as u8);
        if j == 1 {
            let first = tbl[0];
            tbl[0] = b; tbl[1] = first;
            pos[b as usize] = 0; pos[first as usize] = 1;
        } else if j > 1 {
            for k in (2..=j).rev() {
                let v = tbl[k - 1]; tbl[k] = v; pos[v as usize] = k;
            }
            tbl[1] = b; pos[b as usize] = 1;
        }
    }
    out
}

/// Inverse of `m1ff_encode`; the 256-symbol alphabet makes every index valid.
pub fn m1ff_decode(data: &[u8]) -> Vec<u8> {
    let mut tbl: Vec<u8> = (0..=255).collect();
    let mut out = Vec::with_capacity(data.len());
    for &x in data {
        let j = x as usize;
        let b = tbl[j]; out.push(b);
        if j == 1 {
            tbl.swap(0, 1);
        } else if j > 1 {
            for k in (2..=j).rev() { tbl[k] = tbl[k - 1]; }
            tbl[1] = b;
        }
    }
    out
}

/// RLE нулевых серий. Формат: `0x00, count` = `count` нулей; любой другой байт —
/// литерал. Однозначно, потому что после `0x00` всегда идёт счётчик.
///
/// Первый вариант («байт + длина») был НЕОДНОЗНАЧЕН: `[0, 5]` декодировался как
/// «пять нулей», хотя это мог быть литерал 0 и литерал 5. Дефект поймал
/// property-тест `bwt_mtf_rle_roundtrip_property` на входе из одного байта.
pub fn rle_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i] == 0 {
            let mut run = 0usize;
            while i + run < data.len() && data[i + run] == 0 && run < 255 {
                run += 1;
            }
            out.push(0);
            out.push(run as u8);
            i += run;
        } else {
            out.push(data[i]);
            i += 1;
        }
    }
    out
}

pub fn rle_decode(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        let v = data[i];
        i += 1;
        if v == 0 {
            if i >= data.len() {
                return Err(Error::BlockCorrupt("bwt: оборванный счётчик RLE"));
            }
            let n = data[i] as usize;
            i += 1;
            if n == 0 {
                return Err(Error::BlockCorrupt("bwt: нулевая длина серии"));
            }
            out.extend(std::iter::repeat(0u8).take(n));
        } else {
            out.push(v);
        }
    }
    Ok(out)
}

/// Размер блока BWT. Файл режется на блоки: память ограничена O(блок), время
/// линейно по файлу, а выигрыш от длинного блока насыщается (замер
/// examples/block_scan.rs: 256 КиБ → 1 МиБ даёт −2…−10%, 4 МиБ — те же цифры).
pub const BLOCK: usize = 1 << 20;

/// Блоковый BWT: `[n_blocks u32]`, затем на блок `[len u32][primary u32][данные]`.
pub fn encode_blocks(data: &[u8]) -> Vec<u8> {
    let chunks: Vec<&[u8]> = data.chunks(BLOCK).collect();
    let encoded = encode_blocks_parallel(&chunks);
    let mut out = Vec::with_capacity(data.len() + 8 * encoded.len() + 4);
    out.extend_from_slice(&(encoded.len() as u32).to_le_bytes());
    for (b, primary) in encoded {
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(&primary.to_le_bytes());
        out.extend_from_slice(&b);
    }
    out
}

/// Целевое число workers для benchmark helper (Rayon использует ту же доступную
/// параллельность по умолчанию).
///
/// Замер: `examples/par_speed.rs` (2 ядра, text4m.txt, блок 1 МиБ) —
/// последовательный BWT 0.74 с, 2-worker BWT 0.42 с. SA-IS на крупных блоках
/// упирается в память; oversubscription не помогает.
pub fn block_threads(nblocks: usize) -> usize {
    let cores = std::thread::available_parallelism().map(|v| v.get()).unwrap_or(1);
    cores.clamp(1, 8).min(nblocks.max(1))
}

/// Независимые блоки BWT кодируются параллельно: у каждого блока свой суффиксный
/// массив и своя перестановка, поэтому гонок нет — только общий вход `&[u8]`.
fn encode_blocks_parallel(chunks: &[&[u8]]) -> Vec<(Vec<u8>, u32)> {
    if chunks.len() <= 1 {
        return chunks.iter().map(|c| encode(c)).collect();
    }
    // The indexed parallel iterator preserves block order. Rayon keeps a shared
    // worker pool across files, avoiding repeated scoped-thread creation while
    // allowing nested archive tasks to share the same bounded pool.
    chunks.par_iter().map(|chunk| encode(chunk)).collect()
}

pub fn decode_blocks(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 4 {
        return Err(Error::BlockCorrupt("bwt: нет заголовка блоков"));
    }
    let mut a = [0u8; 4];
    a.copy_from_slice(&data[..4]);
    let nblocks = u32::from_le_bytes(a) as usize;
    let mut p = 4usize;
    let mut out = Vec::new();
    for _ in 0..nblocks {
        let len = read_u32_at(data, p)? as usize;
        let primary = read_u32_at(data, p + 4)?;
        p += 8;
        let end = p.checked_add(len).ok_or(Error::BlockCorrupt("bwt: переполнение"))?;
        let chunk = data.get(p..end).ok_or(Error::BlockCorrupt("bwt: блок за границей"))?;
        out.extend_from_slice(&decode(chunk, primary)?);
        p = end;
    }
    if p != data.len() {
        return Err(Error::BlockCorrupt("bwt: лишние байты после блоков"));
    }
    Ok(out)
}

fn read_u32_at(b: &[u8], at: usize) -> Result<u32> {
    let s = b.get(at..at + 4).ok_or(Error::BlockCorrupt("bwt: оборванный заголовок блока"))?;
    let mut a = [0u8; 4];
    a.copy_from_slice(s);
    Ok(u32::from_le_bytes(a))
}

/// RLE серий нулей с varint-длиной (вместо жёсткого (0x00, n<=255)).
///
/// Наш RLE-0 тратит 2 байта на серию до 255 и 4 байта на 256…510. Здесь длина
/// пишется varint-ом: 7 бит на байт, старший бит — «продолжение». Это тот же
/// класс схемы, что RUNA/RUNB в bzip2, но без выравнивания по битам.
pub fn rle2_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i] != 0 {
            out.push(data[i]);
            i += 1;
            continue;
        }
        let mut run = 0usize;
        while i + run < data.len() && data[i + run] == 0 {
            run += 1;
        }
        i += run;
        out.push(0);
        let mut v = run;
        loop {
            let chunk = (v & 0x7F) as u8;
            v >>= 7;
            if v == 0 {
                out.push(chunk);
                break;
            }
            out.push(chunk | 0x80);
        }
    }
    out
}

pub fn rle2_decode(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        i += 1;
        if b != 0 {
            out.push(b);
            continue;
        }
        let mut v: u64 = 0;
        let mut shift = 0u32;
        loop {
            let byte = *data.get(i).ok_or(Error::BlockCorrupt("bwt: оборванная длина"))?;
            i += 1;
            v |= ((byte & 0x7F) as u64) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                break;
            }
            if shift > 42 {
                return Err(Error::BlockCorrupt("bwt: длина серии слишком велика"));
            }
        }
        if v == 0 {
            return Err(Error::BlockCorrupt("bwt: нулевая длина серии"));
        }
        out.extend(std::iter::repeat(0u8).take(v as usize));
    }
    Ok(out)
}
