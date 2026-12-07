//! Битовый (арифметический) кодер — по схеме carryless range coder из LZMA.
//!
//! Кодируется один бит за шаг по квантованной вероятности P(1) в домене 2^22.
//! Кодер побайтовый, поэтому одинаково хорошо подходит и для файлов, и для WASM.

pub const PBITS: u32 = 22;
pub const PSCALE: i32 = 1 << PBITS;

/// Точка деления интервала: `range * p1 / 2^22`, посчитанная в 64 битах.
///
/// Наивное `(range >> 22) * p1` при `range ∈ [2^24, 2^32)` квантует
/// вероятность до 2…8 уровней (у LZMA домен 11 бит — там это незаметно,
/// а наш 22-битный домен требует точного умножения; дефект найден аудитом
/// `audit_coder_overhead`, потеря была 35% на длинных сериях).
/// Гарантируем непустые подинтервалы: `1 <= b <= range-1`.
#[inline(always)]
pub fn split(range: u32, p1: i32) -> u32 {
    let p = (p1 as u64).min(PSCALE as u64 - 1).max(1);
    let b = ((range as u64) * p) >> PBITS;
    b.clamp(1, (range - 1) as u64) as u32
}

#[derive(Clone)]
pub struct Encoder {
    low: u64,
    range: u32,
    cache: u8,
    cache_size: u64,
    out: Vec<u8>,
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Encoder {
    pub fn new() -> Self {
        Self { low: 0, range: 0xFFFF_FFFF, cache: 0, cache_size: 1, out: Vec::new() }
    }

    /// `p1` — вероятность бита 1 в домене 2^22.
    ///
    /// Отрезок [0, range) делится на два подинтервала:
    ///   бит 0 -> [0, range - b),  бит 1 -> [range - b, range),  где b = range * p1.
    #[inline(always)]
    pub fn encode(&mut self, p1: i32, bit: u8) {
        let b = split(self.range, p1);
        if bit == 1 {
            self.low += (self.range - b) as u64;
            self.range = b;
        } else {
            self.range -= b;
        }
        while self.range < (1 << 24) {
            self.range <<= 8;
            self.shift_low();
        }
    }

    #[inline(always)]
    fn shift_low(&mut self) {
        if (self.low as u32) < 0xFF00_0000u32 || (self.low >> 32) != 0 {
            let carry = (self.low >> 32) as u8;
            let mut temp = self.cache;
            loop {
                self.out.push(temp.wrapping_add(carry));
                temp = 0xFF;
                self.cache_size -= 1;
                if self.cache_size == 0 {
                    break;
                }
            }
            self.cache = ((self.low >> 24) & 0xFF) as u8;
        }
        self.cache_size += 1;
        self.low = (self.low & 0x00FF_FFFF) << 8;
    }

    pub fn finish(mut self) -> Vec<u8> {
        for _ in 0..5 {
            self.shift_low();
        }
        self.out
    }
}

pub struct Decoder<'a> {
    code: u32,
    range: u32,
    data: &'a [u8],
    pos: usize,
    overread: bool,
}

impl<'a> Decoder<'a> {
    /// Инициализация читает 5 байт: кодер всегда выдаёт ведущий нулевой байт.
    /// Нехватка данных не маскируется: выставляется `overread`, который
    /// вызывающая сторона обязана превратить в ошибку (SPEC §2 п.4).
    pub fn new(data: &'a [u8]) -> Self {
        let mut d = Self { code: 0, range: 0xFFFF_FFFF, data, pos: 0, overread: false };
        for _ in 0..5 {
            let b = d.next();
            d.code = (d.code << 8) | b as u32;
        }
        d
    }

    #[inline(always)]
    fn next(&mut self) -> u8 {
        match self.data.get(self.pos) {
            Some(&b) => {
                self.pos += 1;
                b
            }
            None => {
                self.overread = true;
                0
            }
        }
    }

    /// Была ли попытка чтения за концом потока.
    #[inline(always)]
    pub fn overread(&self) -> bool {
        self.overread
    }

    /// PR-038: сколько байт потока декодер уже израсходовал. Нужно, чтобы
    /// склеенный поток из нескольких блоков (compress_pieces) разбирался
    /// без догадок о выравнивании.
    pub fn consumed(&self) -> usize {
        self.pos.min(self.data.len())
    }

    /// Декодировать бит по вероятности P(1) в домене 2^22.
    #[inline(always)]
    pub fn decode(&mut self, p1: i32) -> u8 {
        let b = split(self.range, p1);
        let zero_range = self.range - b;
        let bit;
        if self.code < zero_range {
            self.range = zero_range;
            bit = 0;
        } else {
            self.code -= zero_range;
            self.range = b;
            bit = 1;
        }
        while self.range < (1 << 24) {
            self.range <<= 8;
            self.code = (self.code << 8) | self.next() as u32;
        }
        bit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_bits() {
        let bits: Vec<u8> = (0..50_000).map(|i| ((i * 7919 + i / 13) % 3 == 0) as u8).collect();
        let mut e = Encoder::new();
        for &b in &bits {
            e.encode(if b == 1 { PSCALE * 2 / 3 } else { PSCALE / 3 }, b);
        }
        let data = e.finish();
        let mut d = Decoder::new(&data);
        for &b in &bits {
            let got = d.decode(if b == 1 { PSCALE * 2 / 3 } else { PSCALE / 3 });
            assert_eq!(got, b);
        }
    }
}
