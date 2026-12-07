//! Experimental static-word dictionary transform (W1) followed by the CM codec.
//!
//! Dictionary entries are file-local and ranked deterministically by estimated
//! byte savings (occurrence count times token-length reduction).
//! A zero byte introduces a dictionary id; raw zero bytes are escaped as `0, 255`.
//! The transform is useful only on word-heavy inputs, so the archive selector
//! probes it on a short prefix before paying for a full encoding.

use std::collections::HashMap;

use crate::cm;
use crate::config::Config;
use crate::error::{Error, Result};

const MAX_WORDS: usize = 255;
const MAX_WORD_LEN: usize = 256;
const MAX_TABLE_BYTES: usize = 64 << 10;
const HEADER_LEN: usize = 16;

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Cheap gate for archive mode selection. A high ratio of word characters is
/// necessary, but not sufficient; the existing probe compression ratio filters
/// out already-compressible logs and structured records.
pub fn word_byte_density(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let count = data.iter().filter(|&&b| is_word_byte(b)).count();
    count as f64 / data.len() as f64
}

fn word_score(entry: &(Vec<u8>, u32)) -> usize {
    entry.0.len().saturating_sub(2).saturating_mul(entry.1 as usize)
}

/// Conservative estimate of bytes removed by the top dictionary words before
/// entropy coding. The full candidate is only tried when the head suggests a
/// meaningful gain; this keeps W1 selection cheap.
pub fn dictionary_gain(data: &[u8]) -> usize {
    let mut words: Vec<(Vec<u8>, u32)> = word_counts(data).into_iter().collect();
    words.sort_by(|a, b| word_score(b).cmp(&word_score(a)).then_with(|| a.0.cmp(&b.0)));
    words.truncate(MAX_WORDS);
    let mut gross = 0usize;
    let mut table = 1usize;
    for (word, count) in words {
        gross = gross.saturating_add(
            word.len().saturating_sub(2).saturating_mul(count as usize),
        );
        table = table.saturating_add(word.len() + 1);
    }
    gross.saturating_sub(table)
}

fn put_varint(out: &mut Vec<u8>, mut value: usize) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn get_varint(data: &[u8], pos: &mut usize) -> Result<usize> {
    let mut value = 0usize;
    let mut shift = 0u32;
    loop {
        let byte = *data
            .get(*pos)
            .ok_or(Error::BodyTableCorrupt("word: truncated varint"))?;
        *pos += 1;
        let part = (byte & 0x7f) as usize;
        if shift >= usize::BITS || part > (usize::MAX >> shift) {
            return Err(Error::BodyTableCorrupt("word: varint overflow"));
        }
        value |= part << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
        shift += 7;
        if shift > usize::BITS {
            return Err(Error::BodyTableCorrupt("word: varint overflow"));
        }
    }
}

fn word_counts(data: &[u8]) -> HashMap<Vec<u8>, u32> {
    let mut counts = HashMap::new();
    let mut pos = 0;
    while pos < data.len() {
        if !is_word_byte(data[pos]) {
            pos += 1;
            continue;
        }
        let start = pos;
        while pos < data.len() && is_word_byte(data[pos]) {
            pos += 1;
        }
        let len = pos - start;
        if (3..=MAX_WORD_LEN).contains(&len) {
            *counts.entry(data[start..pos].to_vec()).or_insert(0) += 1;
        }
    }
    counts
}

fn cm_raw_len(block: &[u8]) -> Result<usize> {
    let mut value = 0u64;
    let mut shift = 0;
    for &byte in block.iter().take(10) {
        let part = (byte & 0x7f) as u64;
        if shift >= 64 || part > (u64::MAX >> shift) {
            return Err(Error::BodyTableCorrupt("word: CM length overflow"));
        }
        value |= part << shift;
        if byte & 0x80 == 0 {
            let n = usize::try_from(value >> 1)
                .map_err(|_| Error::BodyTableCorrupt("word: CM length too large"))?;
            return Ok(n);
        }
        shift += 7;
    }
    Err(Error::BodyTableCorrupt("word: bad CM length"))
}

fn train(data: &[u8]) -> (Vec<Vec<u8>>, HashMap<Vec<u8>, u8>) {
    let mut words: Vec<(Vec<u8>, u32)> = word_counts(data).into_iter().collect();
    words.sort_by(|a, b| word_score(b).cmp(&word_score(a)).then_with(|| a.0.cmp(&b.0)));
    words.truncate(MAX_WORDS);

    let mut dictionary = Vec::with_capacity(words.len());
    let mut ids = HashMap::with_capacity(words.len());
    for (index, (word, _)) in words.into_iter().enumerate() {
        ids.insert(word.clone(), index as u8);
        dictionary.push(word);
    }
    (dictionary, ids)
}

fn serialize_dictionary(dictionary: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, dictionary.len());
    for word in dictionary {
        put_varint(&mut out, word.len());
        out.extend_from_slice(word);
    }
    out
}

fn tokenize(data: &[u8], ids: &HashMap<Vec<u8>, u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut pos = 0;
    while pos < data.len() {
        if is_word_byte(data[pos]) {
            let start = pos;
            while pos < data.len() && is_word_byte(data[pos]) {
                pos += 1;
            }
            if let Some(&id) = ids.get(&data[start..pos]) {
                out.extend_from_slice(&[0, id]);
            } else {
                for &byte in &data[start..pos] {
                    if byte == 0 {
                        out.extend_from_slice(&[0, 255]);
                    } else {
                        out.push(byte);
                    }
                }
            }
        } else {
            let byte = data[pos];
            if byte == 0 {
                out.extend_from_slice(&[0, 255]);
            } else {
                out.push(byte);
            }
            pos += 1;
        }
    }
    out
}

/// Encode using a per-file dictionary plus independently CM-coded dictionary
/// and token stream. `encode` is intentionally a candidate: callers must compare
/// its length with other modes before storing it.
fn encode_dictionary(
    data: &[u8],
    cfg: Config,
    dictionary: &[Vec<u8>],
    ids: &HashMap<Vec<u8>, u8>,
) -> Vec<u8> {
    let table = serialize_dictionary(dictionary);
    let tokens = tokenize(data, ids);
    let table_c = cm::compress(&table, cfg);
    let tokens_c = cm::compress(&tokens, cfg);
    let mut out = Vec::with_capacity(HEADER_LEN + table_c.len() + tokens_c.len());
    out.extend_from_slice(&(table.len() as u32).to_le_bytes());
    out.extend_from_slice(&(table_c.len() as u32).to_le_bytes());
    out.extend_from_slice(&(tokens.len() as u32).to_le_bytes());
    out.extend_from_slice(&(tokens_c.len() as u32).to_le_bytes());
    out.extend_from_slice(&table_c);
    out.extend_from_slice(&tokens_c);
    out
}

pub fn encode(data: &[u8], cfg: Config) -> Vec<u8> {
    let (dictionary, ids) = train(data);
    encode_dictionary(data, cfg, &dictionary, &ids)
}




/// Hybrid token transform used by the extension router for `.py` and `.log`.
/// Short dictionary ids use high bytes; the remaining ids use a zero escape.
/// Runs of four or more spaces use compact length tokens.
pub fn encode_hybrid(data: &[u8], cfg: Config) -> Vec<u8> {
    let (dictionary, ids) = train(data);
    let table = serialize_dictionary(&dictionary);
    let mut tokens = Vec::with_capacity(data.len());
    let mut pos = 0;
    while pos < data.len() {
        if data[pos] == b' ' {
            let start = pos;
            while pos < data.len() && data[pos] == b' ' { pos += 1; }
            let mut n = pos - start;
            while n >= 4 {
                let k = n.min(31);
                tokens.push(k as u8);
                n -= k;
            }
            tokens.extend(std::iter::repeat(b' ').take(n));
        } else if is_word_byte(data[pos]) {
            let start = pos;
            while pos < data.len() && is_word_byte(data[pos]) { pos += 1; }
            if let Some(&id) = ids.get(&data[start..pos]) {
                if id < 128 { tokens.push(0x80 + id); }
                else { tokens.extend_from_slice(&[0, id]); }
            } else {
                for &b in &data[start..pos] {
                    if b < 32 || b >= 128 { tokens.extend_from_slice(&[0, 255, b]); }
                    else { tokens.push(b); }
                }
            }
        } else {
            let b = data[pos];
            if b < 32 || b >= 128 { tokens.extend_from_slice(&[0, 255, b]); }
            else { tokens.push(b); }
            pos += 1;
        }
    }
    let table_c = cm::compress(&table, cfg);
    let tokens_c = cm::compress(&tokens, cfg);
    let mut out = Vec::with_capacity(HEADER_LEN + table_c.len() + tokens_c.len());
    out.extend_from_slice(&(table.len() as u32).to_le_bytes());
    out.extend_from_slice(&(table_c.len() as u32).to_le_bytes());
    out.extend_from_slice(&(tokens.len() as u32).to_le_bytes());
    out.extend_from_slice(&(tokens_c.len() as u32).to_le_bytes());
    out.extend_from_slice(&table_c);
    out.extend_from_slice(&tokens_c);
    out
}

pub fn decode_hybrid(body: &[u8], cfg: Config, want: usize, version: u8) -> Result<Vec<u8>> {
    if body.len() < HEADER_LEN { return Err(Error::BodyTableCorrupt("hybrid: truncated header")); }
    let read = |at: usize| u32::from_le_bytes(body[at..at + 4].try_into().unwrap()) as usize;
    let table_len = read(0);
    let table_c_len = read(4);
    let tokens_len = read(8);
    let tokens_c_len = read(12);
    if table_len > MAX_TABLE_BYTES || tokens_len > want.saturating_mul(3) {
        return Err(Error::BodyTableCorrupt("hybrid: declared size exceeds limit"));
    }
    let table_end = HEADER_LEN.checked_add(table_c_len).ok_or(Error::BodyTableCorrupt("hybrid: table length overflow"))?;
    let body_end = table_end.checked_add(tokens_c_len).ok_or(Error::BodyTableCorrupt("hybrid: token length overflow"))?;
    if body_end != body.len() { return Err(Error::BodyTableCorrupt("hybrid: body length mismatch")); }
    let table = cm::decompress_version(&body[HEADER_LEN..table_end], cfg, version)?;
    let tokens = cm::decompress_version(&body[table_end..body_end], cfg, version)?;
    if table.len() != table_len || tokens.len() != tokens_len {
        return Err(Error::BodyTableCorrupt("hybrid: decoded length mismatch"));
    }
    let mut p = 0;
    let count = get_varint(&table, &mut p)?;
    if count > MAX_WORDS { return Err(Error::BodyTableCorrupt("hybrid: too many words")); }
    let mut dictionary = Vec::with_capacity(count);
    for _ in 0..count {
        let len = get_varint(&table, &mut p)?;
        if !(3..=MAX_WORD_LEN).contains(&len) { return Err(Error::BodyTableCorrupt("hybrid: invalid word length")); }
        let end = p.checked_add(len).ok_or(Error::BodyTableCorrupt("hybrid: word length overflow"))?;
        let word = table.get(p..end).ok_or(Error::BodyTableCorrupt("hybrid: truncated word"))?;
        if !word.iter().copied().all(is_word_byte) { return Err(Error::BodyTableCorrupt("hybrid: invalid word")); }
        dictionary.push(word.to_vec());
        p = end;
    }
    if p != table.len() { return Err(Error::BodyTableCorrupt("hybrid: trailing table data")); }
    let mut out = Vec::with_capacity(want.min(1 << 26));
    let mut i = 0;
    while i < tokens.len() {
        let b = tokens[i];
        i += 1;
        if b == 0 {
            let code = *tokens.get(i).ok_or(Error::BodyTableCorrupt("hybrid: truncated escape"))?;
            i += 1;
            if code == 255 {
                out.push(*tokens.get(i).ok_or(Error::BodyTableCorrupt("hybrid: truncated literal"))?);
                i += 1;
            } else {
                out.extend_from_slice(dictionary.get(code as usize).ok_or(Error::BodyTableCorrupt("hybrid: invalid long word id"))?);
            }
        } else if (4..32).contains(&b) {
            out.extend(std::iter::repeat(b' ').take(b as usize));
        } else if b < 4 {
            return Err(Error::BodyTableCorrupt("hybrid: invalid short token"));
        } else if b >= 128 {
            out.extend_from_slice(dictionary.get((b - 128) as usize).ok_or(Error::BodyTableCorrupt("hybrid: invalid short word id"))?);
        } else {
            out.push(b);
        }
        if out.len() > want { return Err(Error::BodyTableCorrupt("hybrid: output exceeds expected size")); }
    }
    if out.len() != want { return Err(Error::BodyTableCorrupt("hybrid: output size mismatch")); }
    Ok(out)
}

/// Decode a W1 body, rejecting malformed tables, invalid ids and size overruns.
pub fn decode(body: &[u8], cfg: Config, want: usize) -> Result<Vec<u8>> {
    decode_version(body, cfg, want, crate::format::VERSION)
}

pub fn decode_version(body: &[u8], cfg: Config, want: usize, version: u8) -> Result<Vec<u8>> {
    if body.len() < HEADER_LEN {
        return Err(Error::BodyTableCorrupt("word: truncated header"));
    }
    let read_len = |at: usize| -> usize {
        u32::from_le_bytes(body[at..at + 4].try_into().unwrap()) as usize
    };
    let table_raw_len = read_len(0);
    let table_c_len = read_len(4);
    let tokens_raw_len = read_len(8);
    let tokens_c_len = read_len(12);
    if table_raw_len > MAX_TABLE_BYTES || tokens_raw_len > want.saturating_mul(2) {
        return Err(Error::BodyTableCorrupt("word: declared size exceeds limit"));
    }
    let table_end = HEADER_LEN
        .checked_add(table_c_len)
        .ok_or(Error::BodyTableCorrupt("word: table length overflow"))?;
    let tokens_end = table_end
        .checked_add(tokens_c_len)
        .ok_or(Error::BodyTableCorrupt("word: tokens length overflow"))?;
    if table_end > body.len() || tokens_end != body.len() {
        return Err(Error::BodyTableCorrupt("word: body length mismatch"));
    }
    let table_c = &body[HEADER_LEN..table_end];
    let tokens_c = &body[table_end..tokens_end];
    if cm_raw_len(table_c)? != table_raw_len || cm_raw_len(tokens_c)? != tokens_raw_len {
        return Err(Error::BodyTableCorrupt("word: CM length does not match header"));
    }
    let table = cm::decompress_version(table_c, cfg, version)?;
    let tokens = cm::decompress_version(tokens_c, cfg, version)?;
    if table.len() != table_raw_len || tokens.len() != tokens_raw_len {
        return Err(Error::BodyTableCorrupt("word: decoded length mismatch"));
    }

    let mut pos = 0;
    let count = get_varint(&table, &mut pos)?;
    if count > MAX_WORDS {
        return Err(Error::BodyTableCorrupt("word: too many dictionary entries"));
    }
    let mut dictionary = Vec::with_capacity(count);
    for _ in 0..count {
        let len = get_varint(&table, &mut pos)?;
        if !(3..=MAX_WORD_LEN).contains(&len) {
            return Err(Error::BodyTableCorrupt("word: invalid dictionary word length"));
        }
        let end = pos
            .checked_add(len)
            .ok_or(Error::BodyTableCorrupt("word: dictionary length overflow"))?;
        let word = table
            .get(pos..end)
            .ok_or(Error::BodyTableCorrupt("word: truncated dictionary entry"))?;
        if !word.iter().copied().all(is_word_byte) {
            return Err(Error::BodyTableCorrupt("word: invalid dictionary bytes"));
        }
        dictionary.push(word.to_vec());
        pos = end;
    }
    if pos != table.len() {
        return Err(Error::BodyTableCorrupt("word: trailing dictionary data"));
    }

    let mut out = Vec::with_capacity(want.min(1 << 26));
    let mut i = 0;
    while i < tokens.len() {
        let byte = tokens[i];
        i += 1;
        if byte != 0 {
            out.push(byte);
        } else {
            let code = *tokens
                .get(i)
                .ok_or(Error::BodyTableCorrupt("word: truncated escape"))?;
            i += 1;
            if code == 255 {
                out.push(0);
            } else {
                let word = dictionary
                    .get(code as usize)
                    .ok_or(Error::BodyTableCorrupt("word: dictionary id out of range"))?;
                out.extend_from_slice(word);
            }
        }
        if out.len() > want {
            return Err(Error::BodyTableCorrupt("word: output exceeds expected size"));
        }
    }
    if out.len() != want {
        return Err(Error::BodyTableCorrupt("word: output length mismatch"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionary_transform_roundtrips_text_binary_and_empty() {
        let cfg = Config::default();
        for data in [
            b"one common word, one common word, one common word".to_vec(),
            vec![0, 1, 255, 0, b'a', b'b', b'c', 0, 0],
            Vec::new(),
        ] {
            let coded = encode(&data, cfg);
            assert_eq!(decode(&coded, cfg, data.len()).unwrap(), data);
        }
    }

    #[test]
    fn corrupted_headers_and_ids_are_rejected() {
        let cfg = Config::default();
        let data = b"repeat this repeat this repeat this";
        let mut coded = encode(data, cfg);
        coded[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode(&coded, cfg, data.len()).is_err());
    }
}
