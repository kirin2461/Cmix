//! Параметры кодека (SPEC §1). Единственная точка валидации.
//!
//! Важно: параметры обязаны быть восстановимы из архива, иначе распаковка
//! «чужим» конфигом молча выдаст мусор. Поэтому `Config` пишется в заголовок.

use crate::error::{Error, Result};

pub const MIN_MEM_DELTA: u8 = 0;
pub const MAX_MEM_DELTA: u8 = 8;
pub const MIN_LR: u8 = 1;
pub const MAX_LR: u8 = 255;
pub const DEFAULT_MEM_DELTA: u8 = 0;
/// Текущая настройка по контрольному корпусу: lr=128 дал 306 896 Б против
/// 307 549 Б при lr=192 на 1 911 358 Б, а медианное время снизилось с 7.18 до
/// 6.78 с на release-сборке Linux (`CARGO_PROFILE_RELEASE_LTO=false`).
/// Сравнение и мотивация зафиксированы в docs/BENCHMARKS.md.
pub const DEFAULT_LR: u8 = 128;

/// `mem_delta` — на сколько двоичных порядков урезать таблицы моделей,
/// `lr` — скорость обучения микшера.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    mem_delta: u8,
    lr: u8,
    estimator: Estimator,
}

/// Оценщик вероятности в счётчиках (MATH2 §5, M7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estimator {
    /// KT: `(n₁+½)/(n+1)` — асимптотически оптимален для стационарного источника.
    Kt,
    /// sequentially-NML: `(n₁+1)H(n₁)/[…]` — лучше на структурных/повторяющихся данных.
    Snml,
}

impl Estimator {
    pub fn as_u8(self) -> u8 {
        match self {
            Estimator::Kt => 0,
            Estimator::Snml => 1,
        }
    }
    pub fn from_u8(v: u8) -> Result<Self> {
        match v {
            0 => Ok(Estimator::Kt),
            1 => Ok(Estimator::Snml),
            _ => Err(Error::InvalidConfig("estimator must be 0 (KT) or 1 (sNML)")),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self { mem_delta: DEFAULT_MEM_DELTA, lr: DEFAULT_LR, estimator: Estimator::Kt }
    }
}

impl Config {
    /// Валидировать параметры. Никаких «подстановок по умолчанию» — SPEC §1.
    pub fn new(mem_delta: u8, lr: u8) -> Result<Self> {
        Self::with_estimator(mem_delta, lr, Estimator::Kt)
    }

    pub fn with_estimator(mem_delta: u8, lr: u8, estimator: Estimator) -> Result<Self> {
        if mem_delta > MAX_MEM_DELTA {
            return Err(Error::InvalidConfig("mem_delta must be in 0..=8"));
        }
        if lr < MIN_LR || lr > MAX_LR {
            return Err(Error::InvalidConfig("lr must be in 1..=255"));
        }
        Ok(Self { mem_delta, lr, estimator })
    }

    pub fn estimator(&self) -> Estimator {
        self.estimator
    }

    pub fn mem_delta(&self) -> u8 {
        self.mem_delta
    }

    pub fn lr(&self) -> u8 {
        self.lr
    }

    /// M4/M10: скорость адаптации зависит от порядка модели (MATH §6).
    /// Высокие порядки видят мало наблюдений ⇒ нужен больший шаг.
    pub fn lr_for_order(&self, k: usize) -> i32 {
        let base = self.lr as i32;
        match k {
            0 | 1 => base,
            2 | 3 => base,
            _ => (base * 3) / 2,
        }
    }

    /// Размер таблиц в битах после урезания (минимум 2^12 слотов).
    pub fn table_bits(&self, base: u32) -> u32 {
        base.saturating_sub(self.mem_delta as u32).max(12)
    }

    /// Water-filling по размеру файла (docs/MATH.md §5, M2).
    ///
    /// Минимизация `Σ n_j c_j 2^{−b_j}` при `Σ b_j = B` даёт `b_j* ∝ ½·log n`.
    /// Поэтому на файле меньшем 64 КиБ таблицы урезаются на `⌊log₂(65536/N)/2⌋`
    /// бит: параметров меньше, значит платим меньше за их оценку (THEORY §2.3).
    pub fn table_bits_for_size(&self, base: u32, size: u64) -> u32 {
        let cut = if size >= 65536 {
            0
        } else {
            let ratio = (65536 / size.max(1)).next_power_of_two();
            (63 - ratio.leading_zeros()) / 2
        };
        self.table_bits(base.saturating_sub(cut)).max(12)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // oracle:     SPEC §1 — таблица границ 0/8/9 и 0/1/255/256
    // invariant:  принятый Config возвращает ровно те значения, что подали
    // negative:   mem_delta=9, lr=0 отвергаются с InvalidConfig
    // mutation:   config_max_delta_off_by_one, config_no_validation
    #[test]
    fn config_boundaries_match_spec() {
        for d in [0u8, 1, 4, 8] {
            for lr in [1u8, 192, 255] {
                let c = Config::new(d, lr).expect("валидные параметры отвергнуты");
                assert_eq!(c.mem_delta(), d);
                assert_eq!(c.lr(), lr);
            }
        }
        assert!(matches!(Config::new(9, 8), Err(Error::InvalidConfig(_))));
        assert!(matches!(Config::new(0, 0), Err(Error::InvalidConfig(_))));
    }

    // oracle:     SPEC §1 п.1 — каждая таблица урезается, но не ниже 2^12
    // invariant:  table_bits(base) >= 12 для любых base, delta
    // negative:   n/a
    // mutation:   table_bits_min12 (убрать .max(12))
    #[test]
    fn table_bits_never_below_12() {
        for d in MIN_MEM_DELTA..=MAX_MEM_DELTA {
            let c = Config::new(d, 8).unwrap_or_default();
            assert_eq!(c.table_bits(16), (16u32).saturating_sub(d as u32).max(12));
            assert!(c.table_bits(13) >= 12);
            assert_eq!(c.table_bits(64), 64 - d as u32); // насыщение только снизу
        }
    }
}
