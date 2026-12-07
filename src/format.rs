//! Контейнер архива `.cmx`, версия 3 (SPEC §7).
//!
//! ```text
//!   "CMXL" | ver=3 | mem_delta | lr | reserved(0)     8 байт заголовка
//!   повтор: u32 len | тело (cm-блок, len байт)         по одному на файл, порядок метаданных
//!   метаданные (cm-блок)
//!   u64 meta_offset | u64 meta_len | u32 crc32(meta)
//!   "ENDLITE"                                          7 байт
//! ```
//!
//! Параметры кодека живут в заголовке: без этого архив нельзя распаковать
//! «чужим» конфигом (и это ловится тестом `format_config_roundtrip`).

use std::collections::BTreeSet;
use rayon::prelude::*;

use crate::bwt;
use crate::cm;
use crate::e8;
use crate::lz;
use crate::config::{Config, Estimator};
use crate::preprocess;
use crate::error::{Error, Result};
use crate::util::crc32;
use crate::word;

pub const MAGIC: &[u8; 4] = b"CMXL";
pub const VERSION: u8 = 3;
pub const HEADER_LEN: usize = 8;
const FOOTER_MAGIC: &[u8; 7] = b"ENDLITE";
const FOOTER_LEN: usize = 8 + 8 + 4 + 7;
const META_HEAD_V2: &str = "CMXLITE-META 2";
const META_HEAD: &str = "CMXLITE-META 3";
const MAX_FILE: u64 = u32::MAX as u64;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub crc: u32,
    pub is_dir: bool,
    /// B5: тело сохранено после BPE-препроцессора (восстанавливать через
    /// `preprocess::decode`). Без этого флага распаковка вернула бы мусор.
    pub pre: bool,
    /// Режим тела: 0 = raw, 1 = BPE, 2 = BWT+MTF+RLE2, 3 = BWT+RLE2,
    /// 14/15 = BWT+M1FF+RLE2 без/с E8E9 (v3 only).
    pub mode: u8,
}

fn read_u32(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at + 4)?;
    let mut a = [0u8; 4];
    a.copy_from_slice(s);
    Some(u32::from_le_bytes(a))
}

fn read_u64(b: &[u8], at: usize) -> Option<u64> {
    let s = b.get(at..at + 8)?;
    let mut a = [0u8; 8];
    a.copy_from_slice(s);
    Some(u64::from_le_bytes(a))
}

pub fn serialize_meta(entries: &[Entry]) -> Vec<u8> {
    let mut s = String::with_capacity(64 + entries.len() * 48);
    s.push_str(META_HEAD);
    s.push('\n');
    s.push_str("entries ");
    s.push_str(&entries.len().to_string());
    s.push('\n');
    for e in entries {
        // вид записи = режим тела (FMT §13): f raw, p BPE, b BWT+MTF+RLE, c BWT+RLE
        let kind = if e.is_dir {
            'd'
        } else {
            match e.mode {
                1 => 'p',
                2 => 'b',
                3 => 'c',
                4 => 'e',
                5 => 'B',
                6 => 'C',
                10 => 'z',
                11 => 'w',
                12 => 'h',
                13 => 'R',
                14 => 'm',
                15 => 'M',
                _ => 'f',
            }
        };
        let path = e.path.replace('\\', "\\\\").replace('\n', "\\n");
        s.push_str(&format!("{kind} {} {} {path}\n", e.size, e.crc));
    }
    s.into_bytes()
}

pub fn parse_meta(data: &[u8]) -> Result<Vec<Entry>> {
    parse_meta_version(data, VERSION)
}

fn parse_meta_version(data: &[u8], version: u8) -> Result<Vec<Entry>> {
    let text = std::str::from_utf8(data).map_err(|_| Error::MetaNotUtf8)?;
    let mut lines = text.lines();
    let expected = match version {
        2 => META_HEAD_V2,
        3 => META_HEAD,
        _ => return Err(Error::BadVersion { found: version }),
    };
    if lines.next().map(str::trim) != Some(expected) {
        return Err(Error::MetaCorrupt("unexpected header line"));
    }
    let n: usize = lines
        .next()
        .and_then(|l| l.strip_prefix("entries "))
        .and_then(|v| v.trim().parse().ok())
        .ok_or(Error::MetaCorrupt("missing entry count"))?;
    let mut out = Vec::with_capacity(n.min(1 << 20));
    for _ in 0..n {
        let line = lines.next().ok_or(Error::MetaCorrupt("entry list is short"))?;
        let mut it = line.splitn(4, ' ');
        let kind = it.next().ok_or(Error::MetaCorrupt("bad entry kind"))?;
        let size: u64 = it
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or(Error::MetaCorrupt("bad entry size"))?;
        let crc: u32 = it
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or(Error::MetaCorrupt("bad entry crc"))?;
        let path = it
            .next()
            .ok_or(Error::MetaCorrupt("bad entry path"))?
            .replace("\\n", "\n")
            .replace("\\\\", "\\");
        let (is_dir, mode) = match kind {
            "f" => (false, 0u8),
            "p" => (false, 1),
            "b" => (false, 2),
            "c" => (false, 3),
            "e" => (false, 4),
            "B" => (false, 5),
            "C" => (false, 6),
            "z" => (false, 10),
            "w" => (false, 11),
            "h" if version == 3 => (false, 12),
            "R" if version == 3 => (false, 13),
            "m" if version == 3 => (false, 14),
            "M" if version == 3 => (false, 15),
            "d" => (true, 0),
            _ => return Err(Error::MetaCorrupt("unknown entry kind")),
        };
        check_path(&path)?;
        out.push(Entry { path, size, crc, is_dir, pre: mode == 1, mode });
    }
    if lines.next().is_some() {
        return Err(Error::MetaCorrupt("trailing lines after entry list"));
    }
    Ok(out)
}

/// SPEC §7 п.4: только относительные пути без пустых компонент и `..`.
pub fn check_path(path: &str) -> Result<()> {
    let norm = path.replace('\\', "/");
    if norm.is_empty()
        || norm.starts_with('/')
        || norm.split('/').any(|c| c.is_empty() || c == "." || c == "..")
        || path.contains('\0')
    {
        return Err(Error::UnsafePath(path.to_string()));
    }
    Ok(())
}

/// Режим тела файла: 0 raw, 1 BPE, 2/3 BWT, 4–6 E8E9-варианты,
/// 7–10 LZ-варианты, 11 W1 (словарь слов + CM).
const MODE_RAW: u8 = 0;
const MODE_BPE: u8 = 1;
const MODE_BWT_MTF: u8 = 2;
const MODE_BWT: u8 = 3;

/// PR-028: x86-фильтр E8E9 перед моделью. Режим говорит только, каким путём
/// пошло тело; признак применения фильтра едет в первом байте тела.
const MODE_E8E9: u8 = 4;
const MODE_BWT_MTF_E8: u8 = 5;
const MODE_BWT_E8: u8 = 6;

/// PR-037: LZ77-слой перед моделью. `MODE_LZ_BWT*` — LZ, затем BWT-цепочка по
/// выходу LZ (повторы уже убраны, BWT собирает остаточную структуру).
const MODE_LZ: u8 = 7;
const MODE_LZ_BWT_MTF: u8 = 8;
const MODE_LZ_BWT: u8 = 9;
/// Быстрый LZ-поток без дорогой CM-модели. Используется только когда
/// он не больше лучшего кандидата; это сохраняет размер и сокращает CPU.
const MODE_LZ_RAW: u8 = 10;
/// W1: file-local static word dictionary, then CM range coding.
const MODE_WORD: u8 = 11;
/// Extension-routed hybrid word/space tokenization.
const MODE_WORD_HYBRID: u8 = 12;
/// x86-64 ELF: E8E9 filter, then run-length coding of zero runs, then CM.
const MODE_ELF_ZERO_RUN: u8 = 13;
/// M1FF→RLE2 (v3 entry kinds m/M; legacy v2 metadata remains unchanged).
const MODE_BWT_M1FF: u8 = 14;
const MODE_BWT_M1FF_E8: u8 = 15;
const FLAG_M1FF: u8 = 0x02;
const FLAG_E8: u8 = 0x80;

fn is_bwt_mode(mode: u8) -> bool {
    matches!(
        mode,
        MODE_BWT_MTF | MODE_BWT | MODE_BWT_MTF_E8 | MODE_BWT_E8 | MODE_LZ_BWT_MTF | MODE_LZ_BWT
            | MODE_BWT_M1FF | MODE_BWT_M1FF_E8
    )
}

/// Тело начинается с LZ-потока: перед разбором цепочки его надо развернуть.
fn mode_has_lz(mode: u8) -> bool {
    matches!(mode, MODE_LZ | MODE_LZ_BWT_MTF | MODE_LZ_BWT)
}

fn mode_with_mtf(mode: u8) -> bool {
    matches!(mode, MODE_BWT_MTF | MODE_BWT_MTF_E8)
}

fn mode_has_e8(mode: u8) -> bool {
    matches!(mode, MODE_E8E9 | MODE_BWT_MTF_E8 | MODE_BWT_E8 | MODE_BWT_M1FF_E8)
}

/// Стоит ли считать BWT-вариант целиком. Крупный файл режется на блоки по 1 МиБ,
/// поэтому проба — это первые `PROBE_LEN` байт, а не весь файл.
///
/// `PROBE_LEN` 128 → 64 КиБ (PR-026): замер examples/probe_head.rs — на головах
/// 16/32/64 КиБ решение совпадает с эталоном 128 КиБ на 7 файлах корпуса при
/// 64 КиБ (при 32 КиБ ошибается на app.log и text.txt, при 16 КиБ — на app.log).
/// Время пробы линейно по голове, поэтому выигрыш ~x2 по самой дорогой части.
const PROBE_MIN: usize = 256 << 10;
const PROBE_LEN: usize = 64 << 10;

/// Решение о E8E9 принимается на СВОЁМ окне и по плотности шаблонов, а не по
/// выигрышу на маленькой голове. Замер examples/e8_head.rs: на голове 64 КиБ
/// фильтр вредит (+0.48% raw, +2.9% на 32 КиБ), на 128 КиБ уже помогает −0.73%,
/// на 256 КиБ −0.93%. Причина — плотность шаблонов по секциям ELF: в начале файла
/// их 6/КБ, в коде 25/КБ. Замер examples/e8_window.rs: порог плотности 2 шаблона
/// на КБ на голове 192 КиБ верно отделяет x86 (exe 9.1, bash 2.1, python 16.7)
/// от текста (0.0), а фактический выигрыш на 512 КиБ — −1.40%, −5.06%, −10.82%.
const E8_PROBE_MIN: usize = 192 << 10;
const E8_MIN_DENSITY: f64 = 2.0;

/// Цепочка после BWT. RLE-2 (varint-длина серии) вместо RLE-0: замер
/// examples/rle2_check.rs — −0.6% app.log, −1.5% data.json, −0.2% source.rs,
/// при нулевой цене по скорости. На не-MTF потоке разницы нет (нулей мало).
fn apply_chain(b: &[u8], with_mtf: bool) -> Vec<u8> {
    if with_mtf {
        bwt::rle2_encode(&bwt::mtf_encode(b))
    } else {
        bwt::rle2_encode(b)
    }
}


/// Encode zero runs as `0 | varint(count)`. A count of zero represents one
/// literal zero; positive counts represent that many consecutive zero bytes.
fn encode_zero_runs(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i] != 0 {
            out.push(data[i]);
            i += 1;
            continue;
        }
        let start = i;
        while i < data.len() && data[i] == 0 { i += 1; }
        let mut count = i - start;
        if count == 1 { count = 0; }
        out.push(0);
        loop {
            let mut b = (count & 0x7f) as u8;
            count >>= 7;
            if count != 0 { b |= 0x80; }
            out.push(b);
            if count == 0 { break; }
        }
    }
    out
}

fn decode_zero_runs(data: &[u8], want: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(want.min(1 << 26));
    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        i += 1;
        if b != 0 {
            if out.len() == want { return Err(Error::BodyTableCorrupt("zero-run: output exceeds expected size")); }
            out.push(b);
            continue;
        }
        let mut count = 0usize;
        let mut shift = 0u32;
        let mut done = false;
        for _ in 0..10 {
            let byte = *data.get(i).ok_or(Error::BodyTableCorrupt("zero-run: truncated count"))?;
            i += 1;
            let part = (byte & 0x7f) as usize;
            if shift >= usize::BITS || part > (usize::MAX >> shift) {
                return Err(Error::BodyTableCorrupt("zero-run: count overflow"));
            }
            count |= part << shift;
            if byte & 0x80 == 0 { done = true; break; }
            shift = shift.checked_add(7).ok_or(Error::BodyTableCorrupt("zero-run: count overflow"))?;
        }
        if !done { return Err(Error::BodyTableCorrupt("zero-run: invalid count")); }
        if count == 0 {
            if out.len() == want { return Err(Error::BodyTableCorrupt("zero-run: output exceeds expected size")); }
            out.push(0);
        } else {
            if count > want.saturating_sub(out.len()) {
                return Err(Error::BodyTableCorrupt("zero-run: run exceeds expected size"));
            }
            out.resize(out.len() + count, 0);
        }
    }
    if out.len() != want { return Err(Error::BodyTableCorrupt("zero-run: output size mismatch")); }
    Ok(out)
}

fn is_x86_64_elf(data: &[u8]) -> bool {
    data.len() >= 64 && data.starts_with(b"\x7fELF")
        && data[4] == 2 && data[5] == 1
        && data.get(18..20) == Some(&[0x3e, 0x00])
}

/// Return merged, in-bounds executable PROGBITS section ranges for ELF64 LE.
/// Unsupported/stripped/malformed section tables simply do not select this mode.
fn elf_exec_ranges(data: &[u8]) -> Option<Vec<(usize, usize)>> {
    if !is_x86_64_elf(data) { return None; }
    let shoff = usize::try_from(read_u64(data, 40)?).ok()?;
    let entsize = u16::from_le_bytes(data.get(58..60)?.try_into().ok()?) as usize;
    let shnum = u16::from_le_bytes(data.get(60..62)?.try_into().ok()?) as usize;
    if shoff == 0 || entsize < 64 || shnum == 0 { return None; }
    let table_bytes = entsize.checked_mul(shnum)?;
    let table_end = shoff.checked_add(table_bytes)?;
    if table_end > data.len() { return None; }
    let mut ranges = Vec::new();
    for n in 0..shnum {
        let at = shoff.checked_add(n.checked_mul(entsize)?)?;
        let kind = read_u32(data, at + 4)?;
        let flags = read_u64(data, at + 8)?;
        if kind != 1 || flags & 4 == 0 { continue; } // SHT_PROGBITS + SHF_EXECINSTR
        let start = usize::try_from(read_u64(data, at + 24)?).ok()?;
        let len = usize::try_from(read_u64(data, at + 32)?).ok()?;
        let end = start.checked_add(len)?;
        if len == 0 { continue; }
        if end > data.len() { return None; }
        ranges.push((start, end));
    }
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 { last.1 = last.1.max(end); continue; }
        }
        merged.push((start, end));
    }
    (!merged.is_empty()).then_some(merged)
}

fn encode_elf_zero_run(data: &[u8], ranges: &[(usize, usize)], cfg: Config) -> Vec<u8> {
    let mut filtered = data.to_vec();
    for &(start, end) in ranges { e8::encode(&mut filtered[start..end]); }
    cm::compress(&encode_zero_runs(&filtered), cfg)
}

/// Разобрать ОДНО тело по записанному режиму. Вынесено из `extract`, чтобы
/// солидный поток (PR-030) и обычный файл шли одним и тем же путём: раньше
/// solid всегда читался как `cm::decompress`, и выбор режима для него был
/// невозможен, потому что декодер не знал бы, как разбирать тело.
fn decode_one_body(body: &[u8], mode: u8, pre: bool, cfg: Config, want: usize, version: u8) -> Result<Vec<u8>> {
    if mode == MODE_WORD {
        return word::decode_version(body, cfg, want, version);
    }
    if mode == MODE_WORD_HYBRID {
        return word::decode_hybrid(body, cfg, want, version);
    }
    if mode == MODE_ELF_ZERO_RUN {
        let tokens = cm::decompress_version(body, cfg, version)?;
        let mut out = decode_zero_runs(&tokens, want)?;
        let ranges = elf_exec_ranges(&out).ok_or(Error::BodyTableCorrupt("elf filter: invalid executable sections"))?;
        for (start, end) in ranges { e8::decode(&mut out[start..end]); }
        return Ok(out);
    }
    if matches!(mode, MODE_LZ | MODE_LZ_RAW) {
        // MODE_LZ хранит [флаги][cm(lz-поток)], а быстрый MODE_LZ_RAW
        // хранит [флаги][lz-поток] без контекстной модели.
        let flags = *body.first().ok_or(Error::BodyTableCorrupt("lz body: пустое тело"))?;
        if flags != 0 {
            return Err(Error::BodyTableCorrupt("lz body: неизвестные флаги"));
        }
        let stream = if mode == MODE_LZ {
cm::decompress_version(&body[1..], cfg, version)?
        } else {
            body[1..].to_vec()
        };
        return lz::decode(&stream, want).map_err(|_| Error::BodyTableCorrupt("lz: поток"));
    }
    if is_bwt_mode(mode) {
        // [флаги: u8][cm(блоки BWT)] — признак цепочки и E8E9 идут ПЕРЕД
        // телом, иначе длина cm-блока читается со сдвигом на байт.
        let flags = *body.first().ok_or(Error::BodyTableCorrupt("bwt body: пустое тело"))?;
        if flags & !(FLAG_E8 | FLAG_M1FF | 1) != 0 || flags & 3 == 3 {
            return Err(Error::BodyTableCorrupt("bwt body: неизвестная цепочка"));
        }
        let with_mtf = flags & 1 == 1;
        let with_m1ff = flags & FLAG_M1FF != 0;
        let with_e8 = flags & FLAG_E8 != 0;
        let r = cm::decompress_version(&body[1..], cfg, version)?;
        let blocks = undo_chain_kind(&r, with_mtf, with_m1ff)?;
        let mut out = bwt::decode_blocks(&blocks)?;
        if with_e8 {
            e8::decode(&mut out);
        }
        if mode_has_lz(mode) {
            out = lz::decode(&out, want)?;
        }
        Ok(out)
    } else if pre {
        let table_len = read_u32(body, 0)
            .ok_or(Error::BodyTableCorrupt("preprocessed body: no table length"))?
            as usize;
        let body_len = read_u32(body, 4)
            .ok_or(Error::BodyTableCorrupt("preprocessed body: no body length"))?
            as usize;
        let t0 = 8;
        let t1 = t0 + table_len;
        let b1 = t1 + body_len;
        if b1 != body.len() {
            return Err(Error::BodyTableCorrupt("preprocessed body: length mismatch"));
        }
        let table = cm::decompress_version(&body[t0..t1], cfg, version)?;
        let model = preprocess::deserialize(&table)?;
        let coded = cm::decompress_version(&body[t1..b1], cfg, version)?;
        preprocess::decode(&model, &coded)
    } else {
        // raw / E8E9: [флаги: u8][модель]
        let flags = *body.first().ok_or(Error::BodyTableCorrupt("raw body: пустое тело"))?;
        if flags & !FLAG_E8 != 0 {
            return Err(Error::BodyTableCorrupt("raw body: неизвестные флаги"));
        }
        let mut out = cm::decompress_version(&body[1..], cfg, version)?;
        if flags & FLAG_E8 != 0 {
            e8::decode(&mut out);
        }
        Ok(out)
    }
}

fn undo_chain_kind(r: &[u8], with_mtf: bool, with_m1ff: bool) -> Result<Vec<u8>> {
    let t = bwt::rle2_decode(r)?;
    if with_m1ff {
        Ok(bwt::m1ff_decode(&t))
    } else if with_mtf {
        bwt::mtf_decode(&t)
    } else {
        Ok(t)
    }
}

/// Собрать BWT-тело из готовой цепочки (RLE2 после BWT[/MTF]).
fn bwt_body_from_chain(chain: &[u8], cfg: Config, with_mtf: bool, with_e8: bool) -> Vec<u8> {
    let body_c = compress_step(chain, cfg);
    let mut v = Vec::with_capacity(1 + body_c.len());
    v.push(u8::from(with_mtf) | if with_e8 { FLAG_E8 } else { 0 });
    v.extend_from_slice(&body_c);
    v
}

fn bwt_m1ff_body_from_chain(chain: &[u8], cfg: Config, with_e8: bool) -> Vec<u8> {
    let body_c = compress_step(chain, cfg);
    let mut v = Vec::with_capacity(1 + body_c.len());
    v.push(FLAG_M1FF | if with_e8 { FLAG_E8 } else { 0 });
    v.extend_from_slice(&body_c);
    v
}

/// raw-тело: `[флаги: u8][модель]`. Второй байт нужен ради флага E8E9; для
/// файлов без шаблонов CALL/JMP (весь текстовый корпус) флаг нулевой.
fn raw_body_from_payload(payload: &[u8], cfg: Config, with_e8: bool) -> Vec<u8> {
    let c = compress_step(payload, cfg);
    let mut v = Vec::with_capacity(1 + c.len());
    v.push(if with_e8 { FLAG_E8 } else { 0 });
    v.extend_from_slice(&c);
    v
}

fn lz_raw_body_from_stream(stream: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(1 + stream.len());
    v.push(0);
    v.extend_from_slice(stream);
    v
}

fn lz_raw_body(data: &[u8]) -> Vec<u8> {
    lz_raw_body_from_stream(&lz::encode(data))
}

/// BWT-часть потока: фильтр (если просили) → блоки BWT → цепочка → модель.
fn bwt_body(data: &[u8], cfg: Config, with_mtf: bool, with_e8: bool) -> Vec<u8> {
    let mut buf;
    let src = if with_e8 {
        buf = data.to_vec();
        e8::encode(&mut buf);
        &buf[..]
    } else {
        data
    };
    let blocks = bwt::encode_blocks(src);
    bwt_body_from_chain(&apply_chain(&blocks, with_mtf), cfg, with_mtf, with_e8)
}

/// PR-038: с какой длины потока резать его на куски для параллельного счёта.
/// Замер (examples/piece_tradeoff.rs, 2 ядра): цена куска 512 КиБ — +5.7% на
/// прозе и +2.6% на коде при ускорении всего ×1.7, потому что внутри файла
/// остаются два последовательных прохода (проба + тело). Порог 4 МиБ: до него
/// куски только вредят, после — ускорение перевешивает.
const PIECE_MIN: usize = 4 << 20;

/// Длина куска: половина потока, кратно 512 КиБ, если поток большой.
fn piece_len(n: usize) -> usize {
    if n <= PIECE_MIN {
        return 0;
    }
    ((n / 2 + (1 << 19) - 1) / (1 << 19)) * (1 << 19)
}

/// Сжать с возможным распараллеливанием по кускам (PR-038).
fn compress_step(data: &[u8], cfg: Config) -> Vec<u8> {
    cm::compress_pieces(data, cfg, piece_len(data.len()))
}

fn encode_bpe_body(data: &[u8], cfg: Config) -> Result<(Vec<u8>, bool)> {
    let plain = cm::compress(data, cfg);
    let model = preprocess::learn(data);
    if model.rules.is_empty() {
        return Ok((plain, false));
    }
    let coded = preprocess::encode(&model, data);
    let table_c = cm::compress(&preprocess::serialize(&model), cfg);
    let body_c = cm::compress(&coded, cfg);
    let total = 8 + table_c.len() + body_c.len();
    if total >= plain.len() {
        return Ok((plain, false));
    }
    let mut v = Vec::with_capacity(total);
    v.extend_from_slice(&(table_c.len() as u32).to_le_bytes());
    v.extend_from_slice(&(body_c.len() as u32).to_le_bytes());
    v.extend_from_slice(&table_c);
    v.extend_from_slice(&body_c);
    Ok((v, true))
}

/// Результат пробы: выбранный режим ПЛЮС уже посчитанные тела.
///
/// PR-025: раньше проба считала варианты и выбрасывала их, а `encode_best_body`
/// затем повторял ту же работу. Для файла не длиннее `PROBE_MIN` проба идёт по
/// всему файлу, то есть считает ровно те тела, которые нужны на выходе —
/// дублирование стоило 87%, 90%, 77%, 73%, 79%, 80% времени на шести файлах
/// корпуса (examples/time_split.rs). Теперь тела кешируются.
struct Probe {
    mode: u8,
    /// Тела по режимам; заполнены, только когда проба шла по всему файлу.
    raw: Option<Vec<u8>>,
    bwt_mtf: Option<Vec<u8>>,
    bwt_plain: Option<Vec<u8>>,
    bwt_m1ff: Option<Vec<u8>>,
    bpe: Option<Vec<u8>>,
    /// Тела с E8E9 — только для данных, где шаблон CALL/JMP вообще встречается.
    raw_e8: Option<Vec<u8>>,
    bwt_mtf_e8: Option<Vec<u8>>,
    bwt_plain_e8: Option<Vec<u8>>,
    bwt_m1ff_e8: Option<Vec<u8>>,
}

/// Выбрать режим и закодировать тело. Возвращает `(тело, режим)`.
///
/// PR-022: BWT ставит рядом байты с общим ДАЛЬНИМ контекстом, поэтому
/// порядковая модель начинает их видеть. PR-028: для x86-кода перед моделью
/// добавляется E8E9-фильтр, если он уменьшает поток (решение по факту).
fn encode_best_body(data: &[u8], cfg: Config) -> Result<(Vec<u8>, u8)> {
    let p = probe(data, cfg);
    let body = match p.mode {
        MODE_BWT_MTF => p.bwt_mtf,
        MODE_BWT => p.bwt_plain,
        MODE_BWT_MTF_E8 => p.bwt_mtf_e8,
        MODE_BWT_E8 => p.bwt_plain_e8,
        MODE_BWT_M1FF => p.bwt_m1ff,
        MODE_BWT_M1FF_E8 => p.bwt_m1ff_e8,
        MODE_E8E9 => p.raw_e8,
        MODE_BPE => p.bpe,
        MODE_WORD => None,
        MODE_LZ_RAW => None,
        _ => p.raw,
    };
    if let Some(body) = body {
        return Ok((body, p.mode));
    }
    // Кеша нет (проба шла по усечённому префиксу) — считаем тело целиком.
    Ok(match p.mode {
        MODE_BPE => {
            let (body, ok) = encode_bpe_body(data, cfg)?;
            (body, if ok { MODE_BPE } else { MODE_RAW })
        }
        MODE_BWT_M1FF | MODE_BWT_M1FF_E8 => {
            let mut buf;
            let src = if mode_has_e8(p.mode) {
                buf = data.to_vec(); e8::encode(&mut buf); &buf[..]
            } else { data };
            let blocks = bwt::encode_blocks(src);
            (bwt_m1ff_body_from_chain(&bwt::rle2_encode(&bwt::m1ff_encode(&blocks)), cfg, mode_has_e8(p.mode)), p.mode)
        }
        m if is_bwt_mode(m) => (
            bwt_body(data, cfg, mode_with_mtf(m), mode_has_e8(m)),
            m,
        ),
        m if m == MODE_E8E9 => {
            let mut buf = data.to_vec();
            e8::encode(&mut buf);
            (raw_body_from_payload(&buf, cfg, true), MODE_E8E9)
        }
        MODE_LZ_RAW => (lz_raw_body(data), MODE_LZ_RAW),
        MODE_WORD => (word::encode(data, cfg), MODE_WORD),
        _ => (raw_body_from_payload(data, cfg, false), MODE_RAW),
    })
}

/// Route long `.py` files through hybrid. Although the isolated `.log` sample
/// beat W1, the normal router already chooses a much smaller BWT body for it;
/// forcing hybrid there enlarged the full corpus archive. The 256 KiB floor
/// avoids extrapolating the `.py` result to tiny files. Solid archives use the
/// normal content-based selector because a merged stream has no single extension.
fn encode_best_body_for_path(data: &[u8], cfg: Config, path: &str) -> Result<(Vec<u8>, u8)> {
    if data.len() >= PROBE_MIN {
        if let Some(ranges) = elf_exec_ranges(data) {
            return Ok((encode_elf_zero_run(data, &ranges, cfg), MODE_ELF_ZERO_RUN));
        }
    }
    let extension = std::path::Path::new(path).extension().and_then(std::ffi::OsStr::to_str);
    if data.len() >= PROBE_MIN
        && extension.is_some_and(|e| e.eq_ignore_ascii_case("py"))
    {
        Ok((word::encode_hybrid(data, cfg), MODE_WORD_HYBRID))
    } else {
        encode_best_body(data, cfg)
    }
}

/// Стоит ли применять E8E9 к этим данным: плотность шаблонов CALL/JMP на голове
/// `E8_PROBE_MIN` не ниже порога. Для файлов мельче окна — нет (там решение
/// недостоверно, а выигрыш на таких размерах мал).
fn want_e8(data: &[u8]) -> bool {
    if data.len() <= E8_PROBE_MIN {
        return false;
    }
    let h = &data[..E8_PROBE_MIN];
    let dens = e8::count_patterns(h) as f64 * 1024.0 / h.len() as f64;
    dens >= E8_MIN_DENSITY
}

/// Проба режима. Крупный файл: BWT-проба на голове против raw-пробы,
/// затем полный проход только для победителя.
///
/// E8E9 здесь больше не перебирается как отдельный вариант (PR-028): решение
/// принимает `want_e8` на своём окне, а после этого фильтр применяется ко всем
/// вариантам сразу. Перебор «с фильтром и без» на 64 КиБ голове стоил бы вдвое
/// и всё равно ошибался бы — на такой голове фильтр ещё вредит.
fn probe(data: &[u8], cfg: Config) -> Probe {
    let n = data.len();
    let mut cache = Probe {
        mode: MODE_RAW,
        raw: None,
        bwt_mtf: None,
        bwt_plain: None,
        bwt_m1ff: None,
        bpe: None,
        raw_e8: None,
        bwt_mtf_e8: None,
        bwt_plain_e8: None,
        bwt_m1ff_e8: None,
    };
    if n < 4096 {
        return cache;
    }
    let whole = n <= PROBE_MIN;
    let mut head_buf;
    let use_e8 = want_e8(data);
    let head = if whole { data } else { &data[..PROBE_LEN] };
    let h: &[u8] = if use_e8 {
        head_buf = head.to_vec();
        e8::encode(&mut head_buf);
        &head_buf[..]
    } else {
        head
    };

    // W1-fast: detect the known word-heavy class before launching the more
    // expensive BWT/MTF and LZ probes. Keep the same conservative >12% raw-CM
    // gate used below; if it does not qualify, continue through all modes.
    if n >= PROBE_MIN
        && !use_e8
        && word::word_byte_density(h) >= 0.50
        && word::dictionary_gain(h) > h.len() / 6
        && raw_body_from_payload(h, cfg, false).len().saturating_mul(100) > h.len().saturating_mul(12)
    {
        cache.mode = MODE_WORD;
        return cache;
    }

    // Independent raw/MTF/plain-BWT/M1FF probes share the global Rayon pool.
    let blocks = bwt::encode_blocks(h);
    let (raw, (mtf_body, (bwt_body_res, m1ff_body))) = rayon::join(
        || raw_body_from_payload(h, cfg, use_e8),
        || {
            rayon::join(
                || {
                    let chain = apply_chain(&blocks, true);
                    bwt_body_from_chain(&chain, cfg, true, use_e8)
                },
                || rayon::join(
                    || {
                        let chain = apply_chain(&blocks, false);
                        bwt_body_from_chain(&chain, cfg, false, use_e8)
                    },
                    || {
                        let chain = bwt::rle2_encode(&bwt::m1ff_encode(&blocks));
                        bwt_m1ff_body_from_chain(&chain, cfg, use_e8)
                    },
                ),
            )
        },
    );

    let mut best = (raw.len(), if use_e8 { MODE_E8E9 } else { MODE_RAW });
    if whole {
        if use_e8 { cache.raw_e8 = Some(raw) } else { cache.raw = Some(raw) }
    }

    let (m_mtf, m_bwt, m_m1ff) = if use_e8 {
        (MODE_BWT_MTF_E8, MODE_BWT_E8, MODE_BWT_M1FF_E8)
    } else {
        (MODE_BWT_MTF, MODE_BWT, MODE_BWT_M1FF)
    };
    let mut best_chain = (usize::MAX, m_mtf);
    for (kind, mode, body) in [
        (0u8, m_mtf, mtf_body),
        (1u8, m_bwt, bwt_body_res),
        (2u8, m_m1ff, m1ff_body),
    ] {
        if body.len() < best_chain.0 {
            best_chain = (body.len(), mode);
        }
        if whole {
            match (use_e8, kind) {
                (true, 0) => cache.bwt_mtf_e8 = Some(body),
                (true, 1) => cache.bwt_plain_e8 = Some(body),
                (true, _) => cache.bwt_m1ff_e8 = Some(body),
                (false, 0) => cache.bwt_mtf = Some(body),
                (false, 1) => cache.bwt_plain = Some(body),
                (false, _) => cache.bwt_m1ff = Some(body),
            }
        }
    }
    if best_chain.0 < best.0 {
        best = (best_chain.0, best_chain.1);
    }

    // PR-037: LZ-варианты. Считаются всегда на голове: LZ дешёвый (линейный),
    // а выигрыш именно на повторах, которые порядковая модель берёт плохо.
    let lz_stream = lz::encode(h);
    if !lz_stream.is_empty() {
        let fast = lz_raw_body_from_stream(&lz_stream);
        // Быстрый режим разрешён только при строгом выигрыше по размеру.
        // Скорость не должна покупаться даже небольшим ростом архива.
        if fast.len() < best.0 {
            best = (fast.len(), MODE_LZ_RAW);
        }
        let body = raw_body_from_payload(&lz_stream, cfg, false);
        if body.len() < best.0 {
            best = (body.len(), MODE_LZ);
        }
        let lb = bwt::encode_blocks(&lz_stream);
        for (with_mtf, mode) in [(true, MODE_LZ_BWT_MTF), (false, MODE_LZ_BWT)] {
            let chain = apply_chain(&lb, with_mtf);
            let b = bwt_body_from_chain(&chain, cfg, with_mtf, false);
            if b.len() < best.0 {
                best = (b.len(), mode);
            }
        }
    }

    // W1: a file-local static word dictionary amortizes its table on long,
    // word-heavy data. The head's cheap dictionary-gain estimate selects it;
    // avoid a second CM probe here, since it would encode the sample twice.
    // The <=12% gate leaves already-compressible logs/JSON on their proven path.
    if n >= PROBE_MIN
        && !use_e8
        && best.0.saturating_mul(100) > h.len().saturating_mul(12)
        && word::word_byte_density(h) >= 0.50
        && word::dictionary_gain(h) > h.len() / 6
    {
        best.1 = MODE_WORD;
    }

    // BPE из пробы убран (PR-026): ни одного выигрыша на семи файлах корпуса
    // (examples/bpe_vs.rs), а проба BPE стоила 448 мс из 1000 (examples/probe_cost.rs).
    cache.mode = best.1;
    cache
}

/// Внешний доступ к выбору режима: `(режим, with_mtf)` для замеров.
pub fn probe_choice(data: &[u8], cfg: Config) -> (u8, bool) {
    let p = probe(data, cfg);
    (p.mode, p.mode == MODE_BWT_MTF)
}

/// Закодировать один файл тем же путём, что и `build` (для замеров и тестов).
pub fn encode_one(data: &[u8], cfg: Config) -> Result<Vec<u8>> {
    Ok(encode_best_body(data, cfg)?.0)
}

pub struct BuildResult {
    pub arch: Vec<u8>,
    pub raw_total: u64,
    pub files: usize,
}

/// Собрать архив из списка `(путь, содержимое)`. Порядок тел = порядок `files`.
pub fn build(files: &[(String, Vec<u8>)], cfg: Config) -> Result<BuildResult> {
    build_with(files, cfg, false)
}

/// `solid = true` — один общий поток на все файлы (B4, FORMATS §13).
pub fn build_with(files: &[(String, Vec<u8>)], cfg: Config, solid: bool) -> Result<BuildResult> {
    // Тела должны лежать в том же порядке, в котором индексируются записи
    // (метаданные сортируются по пути) — иначе extract(i) вернёт чужой файл.
    // Дефект поймал тест `format_roundtrip_multi` (SizeMismatch).
    let mut ordered: Vec<(String, &Vec<u8>)> =
        files.iter().map(|(p, d)| (p.replace('\\', "/"), d)).collect();
    ordered.sort_by(|a, b| a.0.cmp(&b.0));
    let files = &ordered;

    let mut file_entries = Vec::with_capacity(files.len());
    let mut dirs: BTreeSet<String> = BTreeSet::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for (norm, data) in files {
        check_path(norm)?;
        if !seen.insert(norm.clone()) {
            return Err(Error::DuplicatePath(norm.clone()));
        }
        if data.len() as u64 > MAX_FILE {
            return Err(Error::FileTooLarge { path: norm.clone(), size: data.len() as u64 });
        }
        if let Some(parent) = std::path::Path::new(norm.as_str()).parent() {
            let s = parent.to_string_lossy().replace('\\', "/");
            if !s.is_empty() && s != "." {
                let mut acc = String::new();
                for part in s.split('/') {
                    if !acc.is_empty() {
                        acc.push('/');
                    }
                    acc.push_str(part);
                    dirs.insert(acc.clone());
                }
            }
        }
        file_entries.push(Entry {
            path: norm.clone(),
            size: data.len() as u64,
            crc: crc32(data),
            is_dir: false,
            pre: false,
            mode: 0,
        });
    }

    let mut entries: Vec<Entry> =
        dirs.into_iter()
        .map(|p| Entry { path: p, size: 0, crc: 0, is_dir: true, pre: false, mode: 0 })
        .collect();
    entries.extend(file_entries.iter().cloned());
    entries.sort_by(|a, b| a.path.cmp(&b.path));

    let mut arch = Vec::with_capacity(HEADER_LEN + 4096);
    arch.extend_from_slice(MAGIC);
    arch.push(VERSION);
    arch.push(cfg.mem_delta());
    arch.push(cfg.lr());
    // байт 7: бит 7 — solid-режим (B4), биты 0..1 — оценщик (M7)
    arch.push(cfg.estimator().as_u8() | if solid { 0x80 } else { 0 });

    let mut raw_total = 0u64;
    let mut solid_body_mode: u8 = MODE_RAW;
    if solid {
        // B4: один общий поток на все файлы — модель не сбрасывается между файлами,
        // поэтому общие префиксы/словарь работают (как solid-архивы в RAR/7z).
        let mut all = Vec::new();
        let mut offsets = Vec::with_capacity(files.len() + 1);
        for (_p, data) in files {
            offsets.push(all.len() as u64);
            all.extend_from_slice(data);
            raw_total += data.len() as u64;
        }
        offsets.push(all.len() as u64); // конец последнего файла
        let off_bytes: Vec<u8> = offsets.iter().flat_map(|v| v.to_le_bytes()).collect();
        let off_c = cm::compress(&off_bytes, cfg);
        arch.extend_from_slice(&(off_c.len() as u32).to_le_bytes());
        arch.extend_from_slice(&off_c);
        // PR-030: солидный поток тоже проходит выбор режима. Раньше он всегда
        // шёл через CM без BWT, и на app.log это стоило 3.95% против per-file.
        let (body, solid_mode) = encode_best_body(&all, cfg)?;
        solid_body_mode = solid_mode;
        arch.extend_from_slice(&(body.len() as u32).to_le_bytes());
        arch.extend_from_slice(&body);
    } else {
        // Files are independent. Rayon keeps one bounded worker pool shared
        // with the BWT block tasks and uses indexed collection to preserve the
        // archive's deterministic file order.
        let encoded: Vec<Result<(Vec<u8>, u8)>> = files
            .par_iter()
            .map(|(path, data)| encode_best_body_for_path(data, cfg, path))
            .collect();
        for ((e, (_path, data)), encoded) in file_entries.iter_mut().zip(files.iter()).zip(encoded) {
            let (best, mode) = encoded?;
            e.mode = mode;
            e.pre = mode == MODE_BPE;
            arch.extend_from_slice(&(best.len() as u32).to_le_bytes());
            arch.extend_from_slice(&best);
            raw_total += data.len() as u64;
        }
    }
    // Метаданные сериализуются ПОСЛЕ тел: флаг препроцессора `pre` выставляется
    // при выборе варианта сжатия, и он обязан попасть в архив (дефект вскрыт
    // тестом format_preprocessor_per_file_choice: тело было препроцессировано,
    // а метаданные утверждали обратное).
    if solid {
        // PR-030: режим записан у КАЖДОЙ записи (он один на весь поток). Байт 7
        // метаданных свободен — раньше здесь стоял 0; старые архивы читаются,
        // потому что 0 = MODE_RAW = прежнее поведение (CM без BWT).
        for e in entries.iter_mut() {
            if !e.is_dir {
                e.pre = false;
                e.mode = solid_body_mode;
            }
        }
    } else {
        for e in entries.iter_mut() {
            if let Some(f) = file_entries.iter().find(|f| f.path == e.path) {
                e.pre = f.pre;
                e.mode = f.mode;
            }
        }
    }
    let meta_c = cm::compress(&serialize_meta(&entries), cfg);
    let meta_offset = arch.len() as u64;
    arch.extend_from_slice(&meta_c);
    arch.extend_from_slice(&meta_offset.to_le_bytes());
    arch.extend_from_slice(&(meta_c.len() as u64).to_le_bytes());
    arch.extend_from_slice(&crc32(&meta_c).to_le_bytes());
    arch.extend_from_slice(FOOTER_MAGIC);

    Ok(BuildResult { arch, raw_total, files: entries.iter().filter(|e| !e.is_dir).count() })
}

pub struct Archive<'a> {
    pub entries: Vec<Entry>,
    cfg: Config,
    solid: bool,
    solid_cache: std::cell::RefCell<Option<Vec<u8>>>,
    bodies: &'a [u8],
    spans: Vec<(usize, usize)>,
    version: u8,
}

impl<'a> Archive<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self> {
        if data.len() < HEADER_LEN + FOOTER_LEN {
            return Err(Error::HeaderTooSmall { len: data.len() });
        }
        if data.get(..4) != Some(&MAGIC[..]) {
            return Err(Error::BadMagic);
        }
        let ver = data[4];
        if ver != 2 && ver != VERSION {
            return Err(Error::BadVersion { found: ver });
        }
        let cfg = Config::with_estimator(data[5], data[6], Estimator::from_u8(data[7] & 0x03)?)?;

        let foot = &data[data.len() - FOOTER_LEN..];
        if foot.get(20..27) != Some(&FOOTER_MAGIC[..]) {
            return Err(Error::BadFooter);
        }
        let meta_offset = read_u64(foot, 0).ok_or(Error::BadFooter)?;
        let meta_len = read_u64(foot, 8).ok_or(Error::BadFooter)?;
        let meta_crc = read_u32(foot, 16).ok_or(Error::BadFooter)?;

        let file_len = data.len() as u64;
        let meta_end = meta_offset.checked_add(meta_len).ok_or(Error::MetaOutOfBounds {
            offset: meta_offset,
            len: meta_len,
            file_len,
        })?;
        // метаданные должны лежать между заголовком и футером
        if meta_offset < HEADER_LEN as u64 || meta_end > file_len - FOOTER_LEN as u64 {
            return Err(Error::MetaOutOfBounds { offset: meta_offset, len: meta_len, file_len });
        }
        let mstart = meta_offset as usize;
        let mend = meta_end as usize;
        let meta_c = &data[mstart..mend];
        let actual = crc32(meta_c);
        if actual != meta_crc {
            return Err(Error::MetaCrcMismatch { expected: meta_crc, actual });
        }
        let entries = parse_meta_version(&cm::decompress_version(meta_c, cfg, ver)?, ver)?;
        // бит 0 байта 7 = solid-режим (одно общее тело на все файлы, B4)
        let solid = data[7] & 0x80 != 0;

        let bodies = &data[..mstart];
        if solid {
            let mut p = HEADER_LEN;
            let off_len = read_u32(bodies, p)
                .ok_or(Error::BodyTableCorrupt("truncated solid offset table"))? as usize;
            p += 4;
            let off_end = p.checked_add(off_len).ok_or(Error::BodyTableCorrupt("offset overflow"))?;
            if off_end > bodies.len() {
                return Err(Error::BodyTableCorrupt("solid offsets out of range"));
            }
            let off_raw = cm::decompress_version(&bodies[p..off_end], cfg, ver)?;
            let mut offsets = Vec::new();
            for chunk in off_raw.chunks_exact(8) {
                let mut a = [0u8; 8];
                a.copy_from_slice(chunk);
                offsets.push(u64::from_le_bytes(a) as usize);
            }
            p = off_end;
            let all_len = read_u32(bodies, p)
                .ok_or(Error::BodyTableCorrupt("truncated solid body"))? as usize;
            p += 4;
            let all_end = p.checked_add(all_len).ok_or(Error::BodyTableCorrupt("body overflow"))?;
            if all_end != mstart {
                return Err(Error::BodyTableCorrupt("solid body does not reach metadata"));
            }
            // длина распакованных склеенных данных = размер всех файлов из метаданных
            let body_raw_len: usize = entries
                .iter()
                .filter(|e| !e.is_dir)
                .map(|e| e.size as usize)
                .sum();
            let mut spans = Vec::new();
            let n = entries.iter().filter(|e| !e.is_dir).count();
            if offsets.len() != n + 1 {
                return Err(Error::BodyTableCorrupt("solid offset count mismatch"));
            }
            for i in 0..n {
                let s = offsets[i];
                let e = offsets[i + 1];
                if e < s || e > body_raw_len {
                    return Err(Error::BodyTableCorrupt("solid span out of range"));
                }
                spans.push((s, e - s));
            }
            // тело общее: читаем целиком при первом обращении (кэш)
            let body_start = p;
            let body_len = all_len;
            return Ok(Self {
                entries,
                cfg,
                solid,
                bodies: &bodies[body_start..body_start + body_len],
                spans,
                version: ver,
                solid_cache: std::cell::RefCell::new(None),
            });
        }
        let mut spans = Vec::new();
        let mut p = HEADER_LEN;
        for _ in 0..entries.iter().filter(|e| !e.is_dir).count() {
            let len = read_u32(bodies, p)
                .ok_or(Error::BodyTableCorrupt("truncated length table"))? as usize;
            p += 4;
            let end = p.checked_add(len).ok_or(Error::BodyTableCorrupt("length overflow"))?;
            if end > bodies.len() {
                return Err(Error::BodyTableCorrupt("body extends past metadata"));
            }
            spans.push((p, len));
            p = end;
        }
        if p != mstart {
            return Err(Error::BodyTableCorrupt("gap between bodies and metadata"));
        }
        Ok(Self { entries, cfg, solid, bodies, spans, version: ver, solid_cache: std::cell::RefCell::new(None) })
    }

    /// Параметры кодека, записанные при сборке (SPEC §7 п.2).
    pub fn config(&self) -> Config {
        self.cfg
    }

    pub fn file_count(&self) -> usize {
        self.spans.len()
    }

    pub fn extract(&self, index: usize) -> Result<Vec<u8>> {
        let count = self.spans.len();
        let (off, len) = *self.spans.get(index).ok_or(Error::NoSuchEntry { index, count })?;
        let out = if self.solid {
            // B4: общий поток — распаковываем один раз, режем по смещениям
            let mut cache = self.solid_cache.borrow_mut();
            if cache.is_none() {
                // PR-030: режим потока записан в метаданных (раньше всегда CM).
                let mode = self
                    .entries
                    .iter()
                    .filter(|e| !e.is_dir)
                    .next()
                    .map(|e| e.mode)
                    .unwrap_or(MODE_RAW);
                // для солида ожидаемая длина — сумма размеров всех файлов
                let want: usize = self
                    .entries
                    .iter()
                    .filter(|e| !e.is_dir)
                    .map(|e| e.size as usize)
                    .sum();
                *cache = Some(decode_one_body(self.bodies, mode, false, self.cfg, want, self.version)?);
            }
            let all = cache.as_ref().ok_or(Error::BodyTableCorrupt("solid cache"))?;
            all.get(off..off + len)
                .ok_or(Error::BodyTableCorrupt("solid slice out of range"))?
                .to_vec()
        } else {
            let body = &self.bodies[off..off + len];
            let entry_pre = self
                .entries
                .iter()
                .filter(|e| !e.is_dir)
                .nth(index)
                .map(|e| e.pre)
                .unwrap_or(false);
            let entry_mode = self
                .entries
                .iter()
                .filter(|e| !e.is_dir)
                .nth(index)
                .map(|e| e.mode)
                .unwrap_or(0);
            // PR-037: LZ-телу нужна ожидаемая длина — она есть в метаданных и
            // служит границей, чтобы испорченный поток не раздулся.
            let entry_size = self
                .entries
                .iter()
                .filter(|e| !e.is_dir)
                .nth(index)
                .map(|e| e.size as usize)
                .unwrap_or(0);
            decode_one_body(body, entry_mode, entry_pre, self.cfg, entry_size, self.version)?
        };
        let entry = self
            .entries
            .iter()
            .filter(|e| !e.is_dir)
            .nth(index)
            .ok_or(Error::NoSuchEntry { index, count })?;
        if out.len() as u64 != entry.size {
            return Err(Error::SizeMismatch {
                path: entry.path.clone(),
                expected: entry.size,
                actual: out.len() as u64,
            });
        }
        let actual = crc32(&out);
        if actual != entry.crc {
            return Err(Error::CrcMismatch {
                path: entry.path.clone(),
                expected: entry.crc,
                actual,
            });
        }
        Ok(out)
    }

    pub fn extract_all(&self) -> Result<Vec<(Entry, Vec<u8>)>> {
        let mut out = Vec::with_capacity(self.entries.len());
        let mut idx = 0;
        for e in &self.entries {
            if e.is_dir {
                out.push((e.clone(), Vec::new()));
            } else {
                out.push((e.clone(), self.extract(idx)?));
                idx += 1;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod m1ff_chain_tests {
    use super::*;

    #[test]
    fn m1ff_modes_14_and_15_roundtrip() {
        let cfg = Config::default();
        let original = std::fs::read("tests/corpus/source.rs").expect("source corpus");
        for with_e8 in [false, true] {
            let mut filtered = original.clone();
            if with_e8 {
                e8::encode(&mut filtered);
            }
            let blocks = bwt::encode_blocks(&filtered);
            let chain = bwt::rle2_encode(&bwt::m1ff_encode(&blocks));
            let body = bwt_m1ff_body_from_chain(&chain, cfg, with_e8);
            let mode = if with_e8 { MODE_BWT_M1FF_E8 } else { MODE_BWT_M1FF };
            let restored = decode_one_body(&body, mode, false, cfg, original.len(), VERSION)
                .expect("decode M1FF body");
            assert_eq!(restored, original);
        }
    }
}
