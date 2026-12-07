//! Кодек блока (SPEC §6).
//!
//! Сжатый блок = `varint((len<<1) | raw) | данные`, где `raw=0` — арифметический поток,
//! `raw=1` — данные хранятся как есть (B1, THEORY §8: байесовское переключение между
//! «сжимать» и «хранить», чтобы не раздувать несжимаемое).
//! Декодер обязан обнаружить обрезанный поток и вернуть `BlockCorrupt`,
//! а не «нули» (silent fallback запрещён).

use crate::config::Config;
use crate::error::{Error, Result};
use crate::model::Model;
use crate::model_v2::ModelV2;
use crate::rc::{Decoder, Encoder};

const MAX_BLOCK: u64 = 8 * (1 << 30);

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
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

fn get_varint(data: &[u8]) -> Result<(u64, usize)> {
    let mut v = 0u64;
    let mut shift = 0u32;
    for (i, &b) in data.iter().enumerate() {
        if shift > 63 {
            return Err(Error::BlockCorrupt("varint length overflow"));
        }
        v |= ((b & 0x7F) as u64) << shift;
        if b & 0x80 == 0 {
            return Ok((v, i + 1));
        }
        shift += 7;
    }
    Err(Error::BlockCorrupt("truncated length header"))
}

/// Оценка «стоит ли вообще сжимать»: сравнение полных размеров блоков (SPEC §6).
fn coded_block_with<M: DecodeModel>(data: &[u8], cfg: Config) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, (data.len() as u64) << 1);
    if data.is_empty() {
        return out;
    }
    let mut m = M::new(cfg, data.len() as u64);
    let mut enc = Encoder::new();
    for &byte in data {
        if let Some((predicted, ctx)) = m.predicted_byte() {
            let same = byte == predicted;
            let p_flag = m.flag_p(ctx);
            enc.encode(p_flag, same as u8);
            m.update_flag(ctx, same);
            if same {
                m.skip_byte(byte);
                continue;
            }
        }
        for i in (0..8).rev() {
            let bit = (byte >> i) & 1;
            let p = m.predict();
            enc.encode(p, bit);
            m.update(bit);
        }
    }
    out.extend_from_slice(&enc.finish());
    out
}

fn raw_block(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, ((data.len() as u64) << 1) | 1);
    out.extend_from_slice(data);
    out
}

pub fn compress(data: &[u8], cfg: Config) -> Vec<u8> {
    compress_with::<Model>(data, cfg)
}

/// Version-aware compressor, also useful for constructing compatibility fixtures.
pub fn compress_version(data: &[u8], cfg: Config, version: u8) -> Result<Vec<u8>> {
    match version {
        2 => Ok(compress_with::<ModelV2>(data, cfg)),
        3 => Ok(compress_with::<Model>(data, cfg)),
        _ => Err(Error::BadVersion { found: version }),
    }
}

fn compress_with<M: DecodeModel>(data: &[u8], cfg: Config) -> Vec<u8> {
    let coded = coded_block_with::<M>(data, cfg);
    if data.is_empty() {
        return coded;
    }
    let raw = raw_block(data);
    if raw.len() < coded.len() { raw } else { coded }
}


/// PR-038: сжатие блока КУСКАМИ, параллельно по ядрам.
///
/// Цена честная: каждый кусок стартует с пустой моделью, то есть теряет контекст
/// с предыдущим. Выигрыш — линейное ускорение по числу ядер. Формат потока тот
/// же (`varint(len<<1) | данные`), потому что куски просто ставятся подряд:
/// декодер разбирает их так же последовательно, как раньше.
///
/// `piece` = 0 — обычный режим (один кусок).
pub fn compress_pieces(data: &[u8], cfg: Config, piece: usize) -> Vec<u8> {
    if piece == 0 || data.len() <= piece {
        return compress(data, cfg);
    }
    let chunks: Vec<&[u8]> = data.chunks(piece).collect();
    let bodies: Vec<Vec<u8>> = if chunks.len() <= 1 {
        chunks.iter().map(|c| compress(c, cfg)).collect()
    } else {
        std::thread::scope(|sc| {
            let handles: Vec<_> = chunks.iter().map(|c| sc.spawn(move || compress(c, cfg))).collect();
            handles.into_iter().map(|h| h.join().expect("поток")).collect()
        })
    };
    let mut out = Vec::with_capacity(data.len() / 2);
    for b in bodies {
        out.extend_from_slice(&b);
    }
    out
}

pub fn decompress(blob: &[u8], cfg: Config) -> Result<Vec<u8>> {
    decompress_version(blob, cfg, 3)
}

/// Распаковка CM с моделью, соответствующей версии контейнера.
/// v2 сохраняет исходную предсказательную модель, v3 использует P4.
pub fn decompress_version(blob: &[u8], cfg: Config, version: u8) -> Result<Vec<u8>> {
    match version {
        2 => decompress_with::<ModelV2>(blob, cfg),
        3 => decompress_with::<Model>(blob, cfg),
        _ => Err(Error::BadVersion { found: version }),
    }
}

trait DecodeModel {
    fn new(cfg: Config, size: u64) -> Self;
    fn predicted_byte(&self) -> Option<(u8, usize)>;
    fn flag_p(&self, ctx: usize) -> i32;
    fn update_flag(&mut self, ctx: usize, same: bool);
    fn skip_byte(&mut self, byte: u8);
    fn predict(&mut self) -> i32;
    fn update(&mut self, bit: u8);
}

impl DecodeModel for Model {
    fn new(cfg: Config, size: u64) -> Self { Self::from_config_size(cfg, size) }
    fn predicted_byte(&self) -> Option<(u8, usize)> { self.predicted_byte() }
    fn flag_p(&self, ctx: usize) -> i32 { self.flag_p(ctx) }
    fn update_flag(&mut self, ctx: usize, same: bool) { self.update_flag(ctx, same) }
    fn skip_byte(&mut self, byte: u8) { self.skip_byte(byte) }
    fn predict(&mut self) -> i32 { self.predict() }
    fn update(&mut self, bit: u8) { self.update(bit) }
}

impl DecodeModel for ModelV2 {
    fn new(cfg: Config, size: u64) -> Self { Self::from_config_size(cfg, size) }
    fn predicted_byte(&self) -> Option<(u8, usize)> { self.predicted_byte() }
    fn flag_p(&self, ctx: usize) -> i32 { self.flag_p(ctx) }
    fn update_flag(&mut self, ctx: usize, same: bool) { self.update_flag(ctx, same) }
    fn skip_byte(&mut self, byte: u8) { self.skip_byte(byte) }
    fn predict(&mut self) -> i32 { self.predict() }
    fn update(&mut self, bit: u8) { self.update(bit) }
}

fn decompress_with<M: DecodeModel>(blob: &[u8], cfg: Config) -> Result<Vec<u8>> {
    let mut rest = blob;
    let mut first = true;
    let mut acc: Vec<u8> = Vec::new();
    loop {
        let (chunk, consumed) = decompress_one::<M>(rest, cfg)?;
        if first {
            acc = chunk;
            first = false;
        } else {
            acc.extend_from_slice(&chunk);
        }
        rest = &rest[consumed..];
        if rest.is_empty() {
            return Ok(acc);
        }
    }
}

/// Разобрать ОДИН блок, вернуть данные и сколько байт потока он занял.
fn decompress_one<M: DecodeModel>(blob: &[u8], cfg: Config) -> Result<(Vec<u8>, usize)> {
    let (v, hdr) = get_varint(blob)?;
    let len = v >> 1;
    let is_raw = v & 1 == 1;
    if len == 0 {
        return Ok((Vec::new(), hdr));
    }
    if len > MAX_BLOCK {
        return Err(Error::BlockTooLarge { len });
    }
    if is_raw {
        let len = len as usize;
        let payload = blob
            .get(hdr..)
            .ok_or(Error::BlockCorrupt("stored block header truncated"))?;
        if payload.len() != len {
            return Err(Error::BlockCorrupt("stored block length mismatch"));
        }
        return Ok((payload.to_vec(), hdr + len));
    }
    if len > MAX_BLOCK {
        return Err(Error::BlockTooLarge { len });
    }
    let len = len as usize;
    let payload = &blob[hdr..];
    if payload.len() < 5 {
        return Err(Error::BlockCorrupt("arithmetic stream shorter than 5 bytes"));
    }
    let mut m = M::new(cfg, len as u64);
    let mut dec = Decoder::new(payload);
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        // симметрично энкодеру: сначала флаг, потом (при несовпадении) 8 бит
        if let Some((predicted, ctx)) = m.predicted_byte() {
            let p_flag = m.flag_p(ctx);
            let same = dec.decode(p_flag);
            m.update_flag(ctx, same == 1);
            if same == 1 {
                m.skip_byte(predicted);
                out.push(predicted);
                continue;
            }
        }
        let mut byte = 0u8;
        for _ in 0..8 {
            let p = m.predict();
            let bit = dec.decode(p);
            byte = (byte << 1) | bit;
            m.update(bit);
        }
        out.push(byte);
    }
    // Проверяем, что поток не «кончился» раньше времени: кодер дописывает
    // 5 байт флеша, поэтому при корректном блоке overread возникнуть не должен.
    if dec.overread() {
        return Err(Error::BlockCorrupt("arithmetic stream over-read"));
    }
    // Сколько байт потока занял блок: заголовок + всё, что дочитал декодер.
    let consumed = hdr + dec.consumed();
    Ok((out, consumed.min(blob.len())))
}
