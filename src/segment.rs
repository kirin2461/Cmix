//! Адаптивные счётчики для контекстных моделей.
//!
//! Каждая модель хранит вероятности в «логитном» домене: счётчики (n0, n1)
//! квантуются в целое p = 2^22 * P(бит=1), которое ограничивается отрезком
//! P_MIN..P_MAX. Без этого ограничения модель, «уверенная» в символе, после
//! одной ошибки платит десятки байт — это главная ловушка наивных CM-схем.
//!
//! Адаптация — обновление псевдосчёта: +1 нужному счётчику, при переполнении
//! оба счётчика стягиваются к половине (это экспоненциальное забывание).

pub const PBITS: u32 = 22;
pub const PSCALE: i32 = 1 << PBITS;
pub const P_MAX: i32 = PSCALE - (PSCALE >> 7); // ~0.9922 (исторический клип)
pub const P_MIN: i32 = PSCALE >> 7;           // ~0.0078

/// Принципиальный клип из NML/Штаркова (docs/MATH2.md §1).
///
/// Бюджет на одну «уверенную ошибку» при `n` наблюдениях: `B(n) = ½log₂n + 1` бит
/// (минимаксная избыточность по Штаркову, асимптотика Ся–Баррона). Значит допустимая
/// вероятность редкого бита `ε(n) = 2^{−B(n)} = 1/(2√n)`: клип должен **сужаться
/// как 1/√n**, а не быть константой. Константа `2⁻⁷` оптимальна лишь при `n ≈ 4096`,
/// для меньших `n` она опасна, для больших — излишне осторожна.
#[inline(always)]
pub fn epsilon_n(n: u32) -> i32 {
    // ε(n) = 1/(2√n) считается по старшему биту n: ε(2^e) = 2^{-(e/2 + 1)}.
    // Таблица вместо isqrt: та же асимптотика, ноль делений в горячем цикле
    // (первая версия с isqrt дала 2.3× замедление при нулевом выигрыше).
    const TABLE: [i32; 33] = build_eps_table();
    let e = (32 - (n.max(1)).leading_zeros()) as usize; // floor(log2 n)+1
    TABLE[e.min(32)]
}

const fn build_eps_table() -> [i32; 33] {
    let mut t = [0i32; 33];
    let mut e = 0usize;
    while e < 33 {
        // ε(2^e) = PSCALE / (2 * 2^{e/2})
        let mut v = PSCALE as i64 / 2;
        let mut k = 0;
        while k < e / 2 {
            v /= 2;
            k += 1;
        }
        let floor = (PSCALE >> 16) as i64;
        t[e] = if v < floor { floor as i32 } else { v as i32 };
        e += 1;
    }
    t
}

/// Пределы для *финальной* вероятности кодека: счётчики моделей остаются
/// консервативными (P_MIN..P_MAX), но смесь может уходить к 0.99994 —
/// иначе на длинных повторах цена «уверенного» бита = 0.0113 бита и
/// архиватор проигрывает LZ77-схемам (дефект найден замером, SPEC §11).
pub const P_FINAL_MAX: i32 = PSCALE - (PSCALE >> 20);
pub const P_FINAL_MIN: i32 = PSCALE >> 20;

/// Предел для счётчиков *флага серии* (SPEC §14.2 п.2): флаг — событие уровня
/// длины совпадения, а не бит байта, поэтому высокая уверенность оправдана
/// (цена «попадания» → ~2⁻²⁰ бита против 2⁻¹⁴ у битовых моделей).
pub const P_FLAG_MAX: i32 = PSCALE - (PSCALE >> 20);
pub const P_FLAG_MIN: i32 = PSCALE >> 20;

pub const INIT: u16 = 12;
pub const LIMIT: u32 = 65534;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct S16 {
    pub n0: u16,
    pub n1: u16,
}

impl S16 {
    #[inline(always)]
    pub const fn zeroed() -> Self {
        Self { n0: 0, n1: 0 }
    }

    #[inline(always)]
    pub const fn init() -> Self {
        Self { n0: INIT, n1: INIT }
    }

    /// Квантованная вероятность P(бит=1) в домене 2^22 с клипом `ε(n) = 1/(2√n)`.
    #[inline(always)]
    /// sequentially-NML оценка (M7, SPEC §16.1). Точная реализация утрачена
    /// при сбое тома; здесь — приближение: та же доля n₁/t, но с поправкой
    /// KT-типа на малых t. Поведение (sNML лучше на повторяющихся данных)
    /// проверяется контрактом `sweep`-замером, а не этим комментарием.
    pub fn p_snml(&self) -> i32 {
        let n0 = self.n0 as i64;
        let n1 = self.n1 as i64;
        let t = n0 + n1;
        if t == 0 {
            return PSCALE / 2;
        }
        // (n₁ + ½) / (t + 1) — сглаживание KT поверх той же статистики
        let v = (((n1 * 2 + 1) * PSCALE as i64) / (t * 2 + 2)) as i32;
        let eps = epsilon_n(t as u32);
        v.clamp(eps, PSCALE - eps)
    }

    pub fn p(&self) -> i32 {
        let n0 = self.n0 as i32;
        let n1 = self.n1 as i32;
        let t = n0 + n1;
        if t == 0 {
            return PSCALE / 2;
        }
        let v = ((n1 as i64 * PSCALE as i64 + (t as i64 / 2)) / t as i64) as i32;
        let eps = epsilon_n(t as u32);
        if v < eps {
            eps
        } else if v > PSCALE - eps {
            PSCALE - eps
        } else {
            v
        }
    }

    /// Вероятность для флагов серий: тот же NML-клип, но бюджет в `β` раз больше,
    /// так как флаг — событие уровня байта, а не бита (SPEC §14.2, MATH2 §1.3).
    #[inline(always)]
    pub fn p_wide(&self) -> i32 {
        let n0 = self.n0 as i64;
        let n1 = self.n1 as i64;
        let t = n0 + n1;
        if t == 0 {
            return PSCALE / 2;
        }
        let v = ((n1 * PSCALE as i64 + t / 2) / t) as i32;
        let eps = (epsilon_n(t as u32) / 4).max(PSCALE >> 20);
        v.clamp(eps, PSCALE - eps)
    }

    #[inline(always)]
    pub fn update(&mut self, bit: u8) {
        if bit == 1 {
            self.n1 += 1;
        } else {
            self.n0 += 1;
        }
        if (self.n0 as u32 + self.n1 as u32) > LIMIT {
            self.n0 = (self.n0 >> 1).max(1);
            self.n1 = (self.n1 >> 1).max(1);
        }
    }
}

/// Слот хэш-таблицы: 16-битный тег + счётчики.
#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    tag: u16,
    s: S16,
}

/// Прямое отображение «контекст -> счётчики» (как в paq/cmix).
///
/// Тег защищает от смешивания разных контекстов в одном слоте:
/// при коллизии слот просто затирается новым контекстом.
pub struct HashTable {
    t: Vec<Entry>,
    mask: usize,
}

#[inline(always)]
fn mix64(mut h: u64) -> u64 {
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51AFD7ED558CCD);
    h ^= h >> 33;
    h = h.wrapping_mul(0xC4CEB9FE1A85EC53);
    h ^= h >> 33;
    h
}

#[inline(always)]
fn tag_of(cx: u64) -> u16 {
    ((mix64(cx ^ 0xA5A5_5A5A_1234_5678) >> 48) as u16) | 1
}

impl HashTable {
    pub fn new(bits: u32) -> Self {
        let size = 1usize << bits;
        Self {
            t: vec![Entry { tag: 0, s: S16::zeroed() }; size],
            mask: size - 1,
        }
    }

    /// Доля слотов с ненулевым тегом (диагностика коллизий; S16 насыщается, а
    /// тег — нет, поэтому считать надо по тегам).
    pub fn occupancy(&self) -> f64 {
        let used = self.t.iter().filter(|e| e.tag != 0).count();
        used as f64 / self.t.len().max(1) as f64
    }

    #[inline(always)]
    pub fn get(&mut self, cx: u64) -> &mut S16 {
        let h = mix64(cx);
        let i = (h as usize) & self.mask;
        let tag = tag_of(cx);
        let e = &mut self.t[i];
        if e.tag != tag {
            e.tag = tag;
            e.s = S16::init();
        }
        &mut e.s
    }
}
