//! Контекстно-смешивающая модель: 10 предсказателей -> логистический микшер -> 2 APM.
//!
//! ```text
//!   order-0..order-8, match, word, sparse
//!            |  (stretch p)
//!       [логистический микшер: 64 набора весов по (бит-позиция, длина совпадения)]
//!            |
//!       APM #1 (контекст: неполный байт)
//!            |
//!       APM #2 (контекст: последний байт + неполный байт)
//!            |
//!        финальная вероятность -> range coder
//! ```
//!
//! Всё в целых числах: внутри модели вероятность живёт в домене 2^12
//! (stretch/squash), на выход — 2^22 для кодера.

use crate::config::Config;
use crate::rc::PBITS;
use crate::segment::{HashTable, S16, P_MAX, P_MIN};

pub const NORDER: usize = 6;
pub const ORDERS: [u32; NORDER] = [1, 2, 3, 4, 6, 8];
pub const NIN: usize = 10; // 6 order + word + sparse + match + order-0
const MATCH_MIN: u32 = 6;
const MIXSETS: usize = 64;

// ---------------------------------------------------------------- stretch/squash

pub struct Tables {
    pub squash: [i16; 4096],  // x+2047 -> p*4096
    pub stretch: [i16; 4096], // p*4096 -> stretch
}

impl Tables {
    pub fn new() -> Self {
        let mut squash = [0i16; 4096];
        for i in 0..4096usize {
            let x = i as f64 - 2047.0;
            let v = 4096.0 / (1.0 + (-x / 256.0).exp());
            squash[i] = (v - 0.5).round().clamp(0.0, 4095.0) as i16;
        }
        let mut stretch = [0i16; 4096];
        let mut pi = 0usize;
        for x in 0..4096usize {
            let p = squash[x] as usize;
            for j in pi..=p.min(4095) {
                stretch[j] = (x as i32 - 2047) as i16;
            }
            pi = (p + 1).max(pi);
        }
        for j in pi..4096 {
            stretch[j] = 2047;
        }
        Self { squash, stretch }
    }
}

#[inline(always)]
pub fn clamp12(p: i32) -> i32 {
    if p < 1 {
        1
    } else if p > 4094 {
        4094
    } else {
        p
    }
}

// ---------------------------------------------------------------- APM

/// Adaptive Probability Map: нелинейная калибровка вероятности по контексту.
struct Apm {
    t: Vec<u16>, // n * 33
    n: usize,
    idx: usize,
}

impl Apm {
    fn new(n: usize, tab: &Tables) -> Self {
        let mut t = vec![0u16; n * 33];
        for c in 0..n {
            for j in 0..33 {
                let x = (j as i32 - 16) * 128;
                t[c * 33 + j] = tab.squash[(x + 2047).clamp(0, 4095) as usize] as u16;
            }
        }
        Self { t, n, idx: 0 }
    }

    #[inline(always)]
    fn pp(&mut self, pr: i32, cx: usize, tab: &Tables) -> i32 {
        let st = tab.stretch[clamp12(pr) as usize] as i32 + 2048; // 1..4095
        let j = (st >> 7) as usize;
        let w = st & 127;
        self.idx = (cx % self.n) * 33 + j;
        let a = self.t[self.idx] as i32;
        let b = self.t[self.idx + 1] as i32;
        clamp12((a * (128 - w) + b * w) >> 7)
    }

    #[inline(always)]
    fn update(&mut self, bit: u8) {
        let target = if bit == 1 { 4095i32 } else { 0i32 };
        let a = self.idx;
        let b = self.idx + 1;
        self.t[a] = (self.t[a] as i32 + ((target - self.t[a] as i32) >> 7)) as u16;
        self.t[b] = (self.t[b] as i32 + ((target - self.t[b] as i32) >> 7)) as u16;
    }
}

// ---------------------------------------------------------------- helpers

#[inline(always)]
fn combine(base: u64, c0: u32) -> u64 {
    base ^ (c0 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

pub fn fnv1a(data: &[u8]) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

// ---------------------------------------------------------------- model

pub struct Model {
    tables: Box<Tables>,
    pub buf: Vec<u8>,
    pub pos: usize,
    hist: u64,
    c0: u32, // неполный байт (с ведущей 1)
    bitpos: u32,

    orders: Vec<HashTable>,
    word_tab: HashTable,
    sparse_tab: HashTable,
    o0: Vec<S16>,
    obase: [u64; NORDER],
    word_base: u64,
    sparse_base: u64,
    word_hash: u64,

    match_tab: Vec<u32>,
    m_ptr: usize,
    m_len: u32,
    m_valid: bool,

    inputs: [i32; NIN],
    mix: Vec<i32>,
    mctx: usize,
    apm1: Apm,
    apm2: Apm,
    pmix: i32,
    lr: i32,
}

impl Model {
    pub fn new() -> Self {
        Self::from_config(Config::default())
    }

    /// Единственный конструктор: параметры уже провалидированы в `Config` (SPEC §1).
    pub fn from_config(cfg: Config) -> Self {
        let d = |b: u32| cfg.table_bits(b);
        let sizes = [d(16), d(18), d(20), d(21), d(21), d(21)];
        let orders: Vec<HashTable> = sizes.iter().map(|&b| HashTable::new(b)).collect();
        let mut mix = vec![0i32; MIXSETS * NIN];
        for s in 0..MIXSETS {
            for i in 0..NIN {
                mix[s * NIN + i] = 65536 / NIN as i32;
            }
        }
        let tables = Box::new(Tables::new());
        let apm1 = Apm::new(256, &tables);
        let apm2 = Apm::new(16384, &tables);
        Self {
            tables,
            buf: Vec::new(),
            pos: 0,
            hist: 0,
            c0: 1,
            bitpos: 0,
            orders,
            word_tab: HashTable::new(d(20)),
            sparse_tab: HashTable::new(d(20)),
            o0: vec![S16::init(); 256],
            obase: [0; NORDER],
            word_base: 0,
            sparse_base: 0,
            word_hash: 0,
            match_tab: vec![0u32; 1 << d(21)],
            m_ptr: 0,
            m_len: 0,
            m_valid: false,
            inputs: [0; NIN],
            mix,
            mctx: 0,
            apm1,
            apm2,
            pmix: 2048,
            lr: cfg.lr() as i32,
        }
    }

    /// Пересчёт хэшей контекстов в начале нового байта.
    fn start_byte(&mut self) {
        let h = self.hist;
        for k in 0..NORDER {
            let o = ORDERS[k] as u32;
            let mask = if o >= 8 { u64::MAX } else { (1u64 << (8 * o)) - 1 };
            let v = h & mask;
            let salt = (k as u64 + 1).wrapping_mul(0xD6E8_FEB8_6659_FD93) ^ (o as u64) << 56;
            self.obase[k] = v.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt;
        }

        // word model: токен из букв/цифр/подчёркиваний
        let b = (h & 0xFF) as u8;
        if b.is_ascii_alphanumeric() || b == b'_' {
            self.word_hash = self
                .word_hash
                .wrapping_mul(0x3B9A_CA07_1B3D_9D2B)
                .wrapping_add((b as u64) | 0x100);
        } else {
            self.word_hash = 0;
        }
        self.word_base = self.word_hash.wrapping_mul(0x2545_F491_4F6C_DD1D) ^ 0x7777_7777;

        // sparse: байты на расстояниях 2 и 4
        let s = ((h >> 8) & 0xFF) | (((h >> 24) & 0xFF) << 8) | 0x1_0000;
        self.sparse_base = s.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x5555_5555;

        self.match_update_byte();
    }

    fn match_update_byte(&mut self) {
        let pos = self.pos;
        let last = (self.hist & 0xFF) as u8;

        // продолжение текущего совпадения?
        if self.m_valid {
            if self.m_ptr < pos && self.buf[self.m_ptr] == last {
                self.m_ptr += 1;
                self.m_len = (self.m_len + 1).min(1 << 20);
            } else {
                self.m_valid = false;
                self.m_len = 0;
            }
            // длинные совпадения не переиндексируем — так дешевле и стабильнее
            return;
        }

        if pos < MATCH_MIN as usize {
            return;
        }
        let mask = (1u64 << (8 * MATCH_MIN)) - 1;
        let ctx = (self.hist & mask) ^ 0x0123_4567_89AB_CDEF;
        let h = (ctx.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 24) as usize & (self.match_tab.len() - 1);
        let cand = self.match_tab[h] as usize;
        if cand >= MATCH_MIN as usize && cand < pos && self.verify(cand, pos) {
            self.m_ptr = cand;
            self.m_valid = true;
            self.m_len = MATCH_MIN;
        }
        self.match_tab[h] = pos as u32;
    }

    fn verify(&self, cand: usize, pos: usize) -> bool {
        let n = MATCH_MIN as usize;
        self.buf[cand - n..cand] == self.buf[pos - n..pos]
    }

    /// P(бит=1) для следующего бита, домен 2^22.
    pub fn predict(&mut self) -> i32 {
        let c0 = self.c0;
        let bitpos = self.bitpos;
        let tab = &self.tables;

        self.inputs[0] = tab.stretch[(self.o0[c0 as usize].p() >> 10) as usize] as i32;

        for k in 0..NORDER {
            let cx = combine(self.obase[k], c0);
            let p = self.orders[k].get(cx).p();
            self.inputs[1 + k] = tab.stretch[(p >> 10) as usize] as i32;
        }

        let p = {
            let cx = combine(self.word_base, c0);
            self.word_tab.get(cx).p()
        };
        self.inputs[7] = tab.stretch[(p >> 10) as usize] as i32;

        let p = {
            let cx = combine(self.sparse_base, c0);
            self.sparse_tab.get(cx).p()
        };
        self.inputs[8] = tab.stretch[(p >> 10) as usize] as i32;

        // match model
        let mut mstate = 0usize;
        let mut xm = 0i32;
        if self.m_valid && self.m_ptr < self.pos {
            let expected = self.buf[self.m_ptr] as u32;
            let prefix = (expected | 0x100) >> (8 - bitpos);
            if prefix == c0 {
                let bit = (expected >> (7 - bitpos)) & 1;
                let strength = (160 + 48 * self.m_len.min(36)) as i32;
                xm = if bit == 1 { strength.min(1900) } else { -strength.min(1900) };
                mstate = 1 + (self.m_len as usize / 8).min(6);
            } else {
                self.m_valid = false;
                self.m_len = 0;
            }
        }
        self.inputs[9] = xm;

        let set = (((bitpos as usize) << 3) | mstate) & (MIXSETS - 1);
        self.mctx = set;
        let wo = set * NIN;
        let mut dot: i64 = 0;
        for i in 0..NIN {
            dot += (self.inputs[i] as i64) * (self.mix[wo + i] as i64);
        }
        let z = (dot >> 16).clamp(-2047, 2047) as i32;
        let pmix = tab.squash[(z + 2047) as usize] as i32;
        self.pmix = pmix;

        let pa = self.apm1.pp(pmix, c0 as usize, tab);
        let h2 = ((((self.hist & 0xFF) as usize) << 8) | c0 as usize).wrapping_mul(0x9E37) & 0x3FFF;
        let pb = self.apm2.pp(pmix, h2, tab);

        // SPEC §4 п.2: вероятность всегда внутри [P_MIN, P_MAX]
        let p = (clamp12((pmix + pa + 2 * pb) >> 2)) << (PBITS - 12);
        if p < P_MIN {
            P_MIN
        } else if p > P_MAX {
            P_MAX
        } else {
            p
        }
    }

    /// Обновление всех моделей после того, как стал известен бит.
    pub fn update(&mut self, bit: u8) {
        let c0 = self.c0;
        self.o0[c0 as usize].update(bit);
        for k in 0..NORDER {
            let cx = combine(self.obase[k], c0);
            self.orders[k].get(cx).update(bit);
        }
        let cx = combine(self.word_base, c0);
        self.word_tab.get(cx).update(bit);
        let cx = combine(self.sparse_base, c0);
        self.sparse_tab.get(cx).update(bit);

        self.apm1.update(bit);
        self.apm2.update(bit);

        let err = ((bit as i32) << 12) - self.pmix;
        let wo = self.mctx * NIN;
        let lr = self.lr;
        for i in 0..NIN {
            self.mix[wo + i] += (err * self.inputs[i] * lr) >> 16;
        }

        self.c0 = (c0 << 1) | bit as u32;
        self.bitpos += 1;
        if self.bitpos == 8 {
            let byte = (self.c0 & 0xFF) as u8;
            self.buf.push(byte);
            self.pos += 1;
            self.hist = (self.hist << 8) | byte as u64;
            self.c0 = 1;
            self.bitpos = 0;
            self.start_byte();
        }
    }
}

impl Default for Model {
    fn default() -> Self {
        Self::new()
    }
}
