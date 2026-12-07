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

use crate::config::{Config, Estimator};
use crate::rc::PBITS;
use crate::segment::{HashTable, S16, P_FINAL_MAX, P_FINAL_MIN};

pub const NORDER: usize = 6;
pub const ORDERS: [u32; NORDER] = [1, 2, 3, 4, 6, 8];
pub const NIN: usize = 15; // добавлен PAQ-style sparse context (байты -1 и -3)
pub const NREP: usize = 4; // кэш последних расстояний (LZMA/zstd/brotli используют 4; MATH §7.1)
pub const MATCH_MIN: u32 = 6;
/// Порог включения режима серий (SPEC §14.1): ниже него флаг не окупается.
pub const SERIES_MIN: u32 = 12;
/// M5 (MATH2 §5, gated geometric mixing): наборы весов специализируются по
/// (позиция бита, длина совпадения, класс предыдущего байта): 64 × 6 = 384 набора.
const MIXSETS: usize = 384;
const MIX0: usize = 64;
/// Второй слой: веса зависят ещё и от класса предыдущего байта (M5, MATH2 §5).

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

/// Класс байта для гейтирования микшера и 13-го эксперта.
///
/// **Гипотеза P1 (docs/PHYSICS.md §3, RSMI):** разбиение алфавита — это
/// огрубление прошлого (real-space RG), и оптимальное огрубление сохраняет
/// максимум взаимной информации о следующем байте:
/// `κ* = argmax_κ I(κ(b); x_{t+1})`. Ручное разбиение (пробел/цифра/строчная/…)
/// интуитивно, но не оптимально: RSMI даёт **+58%** MI на естественном тексте и
/// **+18%** на всём корпусе (tests/oracle/rsmi_classes.py).
///
/// Таблица ниже выучена на корпусе (алгоритм в `tests/oracle/rsmi_classes.py`,
/// вывод — `tests/oracle/rsmi_classes.json`, генерируется `--emit-rust`).
pub const RSMI_CLASS_K6: [u8; 256] = [
    4, 4, 4, 4, 4, 4, 4, 4, 4, 3, 5, 4, 4, 0, 4, 4,
    4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4,
    5, 2, 3, 5, 1, 5, 5, 3, 3, 3, 2, 1, 5, 1, 1, 5,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 5, 5, 1, 5, 3,
    0, 3, 3, 3, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 5,
    3, 3, 3, 3, 1, 3, 3, 3, 5, 3, 5, 5, 5, 3, 5, 5,
    2, 0, 2, 2, 2, 0, 2, 2, 2, 0, 2, 2, 2, 2, 2, 0,
    2, 2, 2, 2, 2, 0, 2, 2, 2, 5, 2, 5, 1, 3, 4, 5,
    4, 4, 4, 4, 4, 5, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4,
    4, 4, 4, 4, 5, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4,
    4, 4, 4, 4, 4, 4, 4, 1, 4, 4, 4, 4, 4, 4, 4, 4,
    4, 4, 4, 4, 4, 4, 4, 4, 4, 1, 4, 4, 4, 4, 4, 4,
    4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4,
    4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4,
    4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4,
    4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4,
];

#[inline(always)]
pub fn byte_class(b: u8) -> u8 {
    // ВЫКЛЮЧЕНО: RSMI_CLASS_K6 (docs/PHYSICS.md §3, P1). Замер: как контекст
    // 13-го эксперта −0.03% (в пределах шума), как гейт микшера +0.86%.
    // Причина в §3.4: RSMI максимизирует информацию о следующем байте, а гейт
    // микшера решает другую задачу — разбиение обучающей нагрузки по весам.
    // Включать только с новым замером; таблица и оракул оставлены намеренно.
    byte_class_manual(b)
}

const fn manual_class(b: u8) -> u8 {
    match b {
        b' ' | b'\n' | b'\t' | b'\r' | 0x0b | 0x0c => 0,
        b'0'..=b'9' => 1,
        b'a'..=b'z' => 2,
        b'A'..=b'Z' => 3,
        0..=31 | 127..=255 => 4,
        _ => 5,
    }
}

/// Таблица классов, собранная на этапе компиляции.
const CLASS_TABLE: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        t[i] = manual_class(i as u8);
        i += 1;
    }
    t
};

/// Ручное разбиение — базовая линия для абляций (P1 отвергается, если не бьёт её).
pub fn byte_class_manual(b: u8) -> u8 {
    match b {
        b' ' | b'\n' | b'\t' | b'\r' | 0x0b | 0x0c => 0,
        b'0'..=b'9' => 1,
        b'a'..=b'z' => 2,
        b'A'..=b'Z' => 3,
        0..=31 | 127..=255 => 4,
        _ => 5,
    }
}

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
    sparse13_tab: HashTable,
    o0: Vec<S16>,
    obase: [u64; NORDER],
    word_base: u64,
    /// PR-035: длина текущего токена, насыщенная на 3
    tok_pos_prev: u32,
    sparse_base: u64,
    sparse13_base: u64,
    class_base: u64,
    far_class: usize,
    /// Классы двух последних байтов, посчитанные один раз за байт (в `start_byte`).
    /// Раньше гейт микшера считал `byte_class(hist & 0xFF)` в predict() на КАЖДОМ
    /// бите, то есть 8 раз за байт вместо одного раза (`class_base` — уже 1 раз).
    cls1: usize,
    cls2: usize,
    class_tab: HashTable,
    far_class_tab: Vec<S16>,
    word_hash: u64,

    match_tab: Vec<u32>,
    m_ptr: usize,
    m_len: u32,
    m_valid: bool,
    /// B2: кэш последних расстояний (rep0..rep3), MATH §7
    rep: [usize; NREP],
    /// «бит rep0 совпал» — контекст (c0, значение бита кандидата)
    rep_bit: Vec<S16>,
    /// контекст (bucket расстояния, c0)
    rep_tab: HashTable,

    inputs: [i32; NIN],
    mix: Vec<i32>,
    mctx: usize,

    apm1: Apm,
    apm2: Apm,
    /// PR-033: третья APM — контекст «слово» (хэш токена × c0):
    /// второй уровень SSE, но по ДРУГОМУ контексту, а не по продолжению первого.
    apm3: Apm,
    /// PR-032: второй слой микшера — учится, кому верить: микшеру (pmix),
    /// APM по c0 (pa) или APM по (прошлый байт, c0) (pb). Раньше смешивание
    /// было фиксированным (1:1:2), то есть одна и та же доля доверия для всех
    /// данных; SSE в lpaq/paq именно этот слой и добавляет.
    w2: Vec<i32>,
    m2ctx: usize,
    s2: [i32; 5],
    pfinal: i32,
    pmix: i32,
    lr: i32,
    /// сколько бит уже обработано (для расписания шага, M1)
    nbits: u64,
    estimator: Estimator,

    /// счётчики флага «байт совпал с предсказанием» (SPEC §14.1)
    flag: Vec<S16>,
}

impl Model {
    pub fn new() -> Self {
        Self::from_config(Config::default())
    }

    /// Единственный конструктор: параметры уже провалидированы в `Config` (SPEC §1).
    pub fn from_config(cfg: Config) -> Self {
        Self::from_config_size(cfg, u64::MAX)
    }

    /// Конструктор с water-filling по размеру входа (M2, MATH §5).
    pub fn from_config_size(cfg: Config, _size: u64) -> Self {
        // M2 (water-filling) реализован в Config::table_bits_for_size, но ОТКЛЮЧЁН:
        // на 12 КиБ…4 МиБ эффект в пределах шума (замер: 333 214 → 333 218 Б).
        // Включать при работе с файлами < 8 КиБ, где теория предсказывает выигрыш.
        let d = |b: u32| cfg.table_bits(b);
        let sizes = [d(16), d(18), d(20), d(21), d(21), d(21)];
        let orders: Vec<HashTable> = sizes.iter().map(|&b| HashTable::new(b)).collect();
        let mut mix = vec![0i32; MIXSETS * NIN];
        for s in 0..MIXSETS {
            let base = s * NIN;
            // Keep the previous 14 experts' initial mixture byte-for-byte
            // equivalent; the new sparse expert starts gated off and learns
            // only if its online gradient improves the coding loss.
            for i in 0..14 {
                mix[base + i] = 65536 / 14;
            }
            mix[base + 14] = 0;
        }
        let tables = Box::new(Tables::new());
        let apm1 = Apm::new(256, &tables);
        let apm2 = Apm::new(16384, &tables);
        let apm3 = Apm::new(1 << 16, &tables);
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
            // PAQ-style sparse pair at offsets 1 and 3, skipping the byte at -2.
            sparse13_tab: HashTable::new(d(19)),
            o0: vec![S16::init(); 256],
            obase: [0; NORDER],
            word_base: 0,
            tok_pos_prev: 0,
            sparse_base: 0,
            sparse13_base: 0,
            class_base: 0,
            far_class: 0,
            // ВАЖНО: не 0, а класс нулевого байта (4). Ноль — валидный байт,
            // и его класс не совпадает с классом «ничего не было» (нашёл отладочный
            // тест: до первого байта гистограмма = 0, значит класс = 4).
            cls1: CLASS_TABLE[0] as usize,
            cls2: CLASS_TABLE[0] as usize,
            class_tab: HashTable::new(d(16)),
            far_class_tab: vec![S16::init(); 12 * 256],
            word_hash: 0,
            match_tab: vec![0u32; 1 << d(21)],
            m_ptr: 0,
            m_len: 0,
            m_valid: false,
            rep: [0; NREP],
            rep_bit: vec![S16::init(); 1024],
            rep_tab: HashTable::new(d(16)),
            inputs: [0; NIN],
            mix,
            mctx: 0,

            apm1,
            apm2,
            apm3,

            w2: {
                // старт ровно в прежнем отношении (1:1:2): пока веса не выучились,
                // поток совпадает с эталоном по смыслу, а не «примерно»
                let mut v = vec![0i32; MIXSETS * 12 * 5];
                for m in v.chunks_exact_mut(5) {
                    m[0] = 8192;
                    m[1] = 8192;
                    m[2] = 16384;
                    // Новые дальний-контекст эксперт и третий APM начинают с нуля:
                    // их гейт обучается только если снижает фактический log-loss.
                    m[3] = 0;
                    m[4] = 0;
                }
                v
            },
            m2ctx: 0,
            s2: [0; 5],
            pfinal: 2048,
            pmix: 2048,
            lr: cfg.lr() as i32,
            nbits: 0,
            estimator: cfg.estimator(),

            flag: vec![S16::init(); 128],
        }
    }

    /// Диагностика: прогнать байт через модель (predict+update на 8 битах).
    /// Только для замеров, в кодовом пути не используется.
    pub fn train_byte_for_diag(&mut self, byte: u8) {
        for i in (0..8).rev() {
            self.predict();
            self.update((byte >> i) & 1);
        }
    }

    /// Доля занятых слотов по таблицам контекстов (PHYSICS §5.3).
    pub fn occupancy(&self) -> Vec<(&'static str, f64)> {
        let mut v = Vec::new();
        let names = ["order0", "order1", "order2", "order3", "order4", "order5"];
        for (k, t) in self.orders.iter().enumerate() {
            v.push((names[k], t.occupancy()));
        }
        v.push(("word", self.word_tab.occupancy()));
        v.push(("sparse_2_4", self.sparse_tab.occupancy()));
        v.push(("sparse_1_3", self.sparse13_tab.occupancy()));
        v.push(("class", self.class_tab.occupancy()));
        v.push(("rep", self.rep_tab.occupancy()));
        v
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
        self.tok_pos_prev = if b.is_ascii_alphanumeric() || b == b'_' {
            (self.tok_pos_prev + 1).min(3)
        } else {
            0
        };

        // sparse: байты на расстояниях 2 и 4
        let s = ((h >> 8) & 0xFF) | (((h >> 24) & 0xFF) << 8) | 0x1_0000;
        self.sparse_base = s.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x5555_5555;

        // PAQ-style sparse context (1,3): retain the most recent and third
        // most recent byte while skipping the byte between them.
        let s13 = (h & 0xFF) | (((h >> 16) & 0xFF) << 8) | 0x1_0000;
        self.sparse13_base = s13.wrapping_mul(0xD6E8_FEB8_6659_FD93) ^ 0x1313_1313;

        // B7 (MATH2 §5): класс двух предыдущих байтов как отдельный контекст
        // (аналог UTF8-режима brotli, но без таблиц: 6 классов × 6 = 36 значений).
        self.cls1 = CLASS_TABLE[(h & 0xFF) as usize] as usize;
        self.cls2 = CLASS_TABLE[((h >> 8) & 0xFF) as usize] as usize;
        let c1 = self.cls1 as u64;
        let c2 = self.cls2 as u64;
        // PR-035: длина текущего токена (0…3) как третий уровень того же эксперта.
        // Морфемный словарь в чистом виде не окупился (см. PR-035), но этот
        // единственный компонент сигнала дал −87 Б без новых таблиц.
        let pos = self.tok_pos_prev.min(3) as u64;
        self.class_base = ((c1 * 6 + c2) * 4 + pos).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xC1A5_5E5E;

        // P4 (RG-inspired): far class of b[-6..-3], conditioned later by c0.
        // The class is a compact 12-way projection measured in rg_cascade.py.
        let c3 = CLASS_TABLE[((h >> 16) & 0xFF) as usize] as u64;
        let c4 = CLASS_TABLE[((h >> 24) & 0xFF) as usize] as u64;
        let c5 = CLASS_TABLE[((h >> 32) & 0xFF) as usize] as u64;
        let c6 = CLASS_TABLE[((h >> 40) & 0xFF) as usize] as u64;
        let far = (c6 * 216 + c5 * 36 + c4 * 6 + c3) % 12;
        self.far_class = far as usize;

        self.match_update_byte();

        // B2 (MATH §7.3): если обычная match-модель молчит, пробуем rep0 —
        // именно так LZMA/zstd получают выигрыш на логах (h4 ≈ 49%).
        if !self.m_valid {
            self.try_rep_match();
        }
    }

    /// Попытка начать совпадение по последнему расстоянию (rep0).
    fn try_rep_match(&mut self) {
        let d = self.rep[0];
        if d == 0 || d > self.pos {
            return;
        }
        let cand = self.pos - d;
        if cand >= MATCH_MIN as usize && self.verify(cand, self.pos) {
            self.m_ptr = cand;
            self.m_valid = true;
            self.m_len = MATCH_MIN;
        }
    }

    /// Запомнить расстояние нового совпадения в кэш rep (LRU).
    fn push_rep(&mut self, dist: usize) {
        if dist == 0 {
            return;
        }
        if self.rep[0] == dist {
            return;
        }
        let mut i = NREP - 1;
        while i > 0 {
            self.rep[i] = self.rep[i - 1];
            i -= 1;
        }
        self.rep[0] = dist;
    }

    /// Предсказанный байт по rep0 (для эксперта «бит rep0»), если расстояние валидно.
    #[inline(always)]
    fn rep0_byte(&self) -> Option<u8> {
        let d = self.rep[0];
        if d == 0 || d > self.pos {
            return None;
        }
        self.buf.get(self.pos - d).copied()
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
            self.push_rep(pos - cand);
        }
        self.match_tab[h] = pos as u32;
    }

    fn verify(&self, cand: usize, pos: usize) -> bool {
        let n = MATCH_MIN as usize;
        self.buf[cand - n..cand] == self.buf[pos - n..pos]
    }

    /// Предсказание серии на текущей границе байта (SPEC §14.1).
    ///
    /// `Some((байт, индекс_контекста_флага))`, если режим серий доступен.
    /// Вызывать только при `bitpos() == 0`.
    pub fn predicted_byte(&self) -> Option<(u8, usize)> {
        if !self.m_valid || self.m_ptr >= self.pos || self.m_len < SERIES_MIN {
            return None;
        }
        let predicted = self.buf[self.m_ptr];
        let bucket = ((self.m_len / 8).min(15)) as usize;
        Some((predicted, bucket * 8 + (predicted >> 5) as usize))
    }

    /// Вероятность «байт совпадёт с предсказанием» в домене 2^22.
    pub fn flag_p(&self, ctx: usize) -> i32 {
        self.flag[ctx % self.flag.len()].p_wide()
    }

    /// Обновить счётчик флага. Вызывается **до** `skip_byte`/`update`.
    pub fn update_flag(&mut self, ctx: usize, same: bool) {
        let i = ctx % self.flag.len();
        self.flag[i].update(same as u8);
    }

    /// Учесть байт, который был предсказан верно и не проходил через побитовые модели.
    ///
    /// Инвариант: `byte == predicted_byte().0` (проверяется отладочно в тестах).
    /// Побитовые счётчики не обновляются — это часть контракта SPEC §14.1.
    pub fn skip_byte(&mut self, byte: u8) {
        self.buf.push(byte);
        self.pos += 1;
        self.hist = (self.hist << 8) | byte as u64;
        self.c0 = 1;
        self.bitpos = 0;
        // продолжение совпадения учитывается в start_byte -> match_update_byte
        self.start_byte();
    }

    pub fn bitpos(&self) -> u32 {
        self.bitpos
    }

    /// P(бит=1) для следующего бита, домен 2^22.
    pub fn predict(&mut self) -> i32 {
        let c0 = self.c0;
        let bitpos = self.bitpos;
        let tab = &self.tables;

        let snml = self.estimator == Estimator::Snml;
        let pv = |s: &S16| if snml { s.p_snml() } else { s.p() };

        self.inputs[0] = tab.stretch[(pv(&self.o0[c0 as usize]) >> 10) as usize] as i32;

        for k in 0..NORDER {
            let cx = combine(self.obase[k], c0);
            let p = pv(self.orders[k].get(cx));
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

        let p = {
            let cx = combine(self.class_base, c0);
            self.class_tab.get(cx).p()
        };
        self.inputs[12] = tab.stretch[(p >> 10) as usize] as i32;

        let far_ix = self.far_class * 256 + c0 as usize;
        let p = self.far_class_tab[far_ix].p();
        self.inputs[13] = tab.stretch[(p >> 10) as usize] as i32;

        let p = {
            let cx = combine(self.sparse13_base, c0);
            self.sparse13_tab.get(cx).p()
        };
        self.inputs[14] = tab.stretch[(p >> 10) as usize] as i32;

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

        // B2: эксперт «бит по rep0» — прямая проверка «продолжается ли расстояние»
        let mut xr = 0i32;
        if let Some(rb) = self.rep0_byte() {
            let expected = rb as u32;
            let prefix = (expected | 0x100) >> (8 - bitpos);
            if prefix == c0 {
                let bit = (expected >> (7 - bitpos)) & 1;
                let idx = ((c0 as usize) << 1) | bit as usize;
                let p = self.rep_bit[idx % self.rep_bit.len()].p();
                xr = tab.stretch[(p >> 10) as usize] as i32;
            }
        }
        self.inputs[10] = xr;

        // B2: эксперт «контекст расстояния» — модель по bucket(rep0) и неполному байту
        let dist = self.rep[0].min(1 << 20);
        let bucket = (dist.leading_zeros() as u64) * 512 + (dist as u64 & 511);
        let cx = combine(bucket.wrapping_mul(0x9E37_79B9_7F4A_7C15), c0);
        let p = self.rep_tab.get(cx).p();
        self.inputs[11] = tab.stretch[(p >> 10) as usize] as i32;

        // M5: гейтинг по классу предыдущего байта (пробел/цифра/строчная/заглавная/
        // управляющий/прочее). Больше специализации — быстрее реакция на смену режима.
        // P1 (RSMI): класс берём из выученного разбиения RSMI_CLASS_K6, а не из
        // ручного match — расхождение было источником тихой ошибки: обучение
        // шло по одной функции, гейтирование — по другой.
        let cls = self.cls1;
        let set = cls * MIX0 + (((bitpos as usize) << 3) | mstate);
        self.mctx = set.min(MIXSETS - 1);
        self.m2ctx = self.mctx * 12 + self.far_class;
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

        // SPEC §4 п.2: вероятность всегда внутри [P_FINAL_MIN, P_FINAL_MAX].
        // 12-битный домен не даёт нужного разрешения, поэтому переводим в 2^22
        // до ограничения и добавляем «уверенный» хвост.
        // PR-032: второй слой микшера в логитах (как финальный миксер paq).
        // Входы: logit(pmix), logit(pa), logit(pb). Веса — по (класс байта × бит),
        // стартуют в прежнем отношении 1:1:2.
        let s0 = tab.stretch[clamp12(pmix) as usize] as i32;
        let s1 = tab.stretch[clamp12(pa) as usize] as i32;
        let s2 = tab.stretch[clamp12(pb) as usize] as i32;
        // PR-033: APM по контексту слова — тот же приём, но контекст другой
        // (хэш текущего токена × c0), поэтому ошибка первого APM на «словах»
        // калибруется отдельно от общей.
        let h3 = ((self.word_hash ^ (c0 as u64).wrapping_mul(0x2545_F491_4F6C_DD1D))
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            >> 20) as usize
            & 0xFFFF;
        let h3 = h3 & 0xFFFF; // PR-033: 2^16 насыщает (12 бит = 308 238, 16 бит = 307 623)
        let p3 = self.apm3.pp(pmix, h3, tab);
        let s3 = tab.stretch[clamp12(p3) as usize] as i32;
        let s4 = self.inputs[13];
        self.s2 = [s0, s1, s2, s3, s4];
        let w2o = self.m2ctx * 5;
        let mut acc: i64 = 0;
        for i in 0..5 {
            acc += (self.s2[i] as i64) * (self.w2[w2o + i] as i64);
        }
        let z = (acc >> 15).clamp(-2047, 2047) as i32;
        let pfin = tab.squash[(z + 2047) as usize] as i32;
        self.pfinal = pfin;
        let base = clamp12(pfin) << (PBITS - 12);
        let p = if base < P_FINAL_MIN {
            P_FINAL_MIN
        } else if base > P_FINAL_MAX {
            P_FINAL_MAX
        } else {
            base
        };
        p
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
        let cx = combine(self.sparse13_base, c0);
        self.sparse13_tab.get(cx).update(bit);
        let cx = combine(self.class_base, c0);
        self.class_tab.get(cx).update(bit);
        let far_ix = self.far_class * 256 + c0 as usize;
        self.far_class_tab[far_ix].update(bit);

        // B2: обновление rep-экспертов
        if let Some(rb) = self.rep0_byte() {
            let expected = rb as u32;
            let prefix = (expected | 0x100) >> (8 - self.bitpos);
            if prefix == c0 {
                let b = (expected >> (7 - self.bitpos)) & 1;
                let idx = ((c0 as usize) << 1) | b as usize;
                let i = idx % self.rep_bit.len();
                self.rep_bit[i].update(bit);
            }
        }
        let dist = self.rep[0].min(1 << 20);
        let bucket = (dist.leading_zeros() as u64) * 512 + (dist as u64 & 511);
        let cx = combine(bucket.wrapping_mul(0x9E37_79B9_7F4A_7C15), c0);
        self.rep_tab.get(cx).update(bit);


        self.apm1.update(bit);
        self.apm2.update(bit);
        self.apm3.update(bit);

        // PR-032: обучение второго слоя по той же логистической ошибке.
        // Шаг меньше первого слоя: здесь всего три входа на набор.
        let err2 = ((bit as i32) << 12) - self.pfinal;
        let w2o = self.m2ctx * 5;
        for i in 0..5 {
            let delta = ((err2 as i64) * (self.s2[i] as i64) * (self.lr as i64)) >> 22;
            let idx = w2o + i;
            self.w2[idx] = (self.w2[idx] + delta.clamp(-(1 << 16), 1 << 16) as i32)
                .clamp(-(1 << 20), 1 << 20);
        }

        let err = ((bit as i32) << 12) - self.pmix;
        let wo = self.mctx * NIN;
        // M1 (MATH §3.2, теорема Зинкевича): при неизвестном горизонте оптимален
        // затухающий шаг η_t ∝ 1/√t; в целых числах это сдвиг на ⌊log₂t/2⌋.
        self.nbits += 1;
        // M1 отклонён замером (MATH2 §4): на кусочно-стационарных данных фиксированный шаг
        // даёт O(s√T) и выигрывает у затухающего O(√T); цена затухания измерена: +6.2%.
        let lr = self.lr;
        const WMAX: i32 = 1 << 20;
        for i in 0..NIN {
            // M10 (AdaGrad-подобный): шаг делится на √накопленного квадрата градиента
            let idx = wo + i;
            // M10 (AdaGrad) отклонён замером: +1.5% (MATH2 §5).
            let delta = ((err as i64) * (self.inputs[i] as i64) * (lr as i64)) >> 16;
            // M4: клип весов (MATH §9.2) — защита от дрейфа и переполнения
            self.mix[idx] = (self.mix[idx] + delta.clamp(-(1 << 20), 1 << 20) as i32).clamp(-WMAX, WMAX);
        }

        // M11: детектор смены режима — при систематической ошибке веса «встряхиваются»
        // M11 (сброс весов при смене режима) отклонён: детектор по накопленной
        // ошибке не срабатывает на наших данных (замер: 0 изменений).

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
