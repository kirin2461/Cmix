//! cmix-lite — контекстно-смешивающий архиватор.
//!
//! Контракт и оракулы: `docs/SPEC.md`, `docs/ORACLE.md`.
//! Правило репозитория: SPEC → ORACLE → TEST → CODE → PROOF.
//!
//! * [`model`]   — контекстно-смешивающая модель (order-0..8, match, word, sparse + микшер + APM)
//! * [`rc`]      — арифметический (range) кодер
//! * [`segment`] — адаптивные счётчики и хэш-таблицы контекстов
//! * [`cm`]      — кодек блока
//! * [`format`]  — контейнер архива `.cmx`
//! * [`config`]  — валидация параметров кодека
//! * [`error`]   — типизированные ошибки (SPEC §9)
//! * [`util`]    — CRC32

pub mod bwt;
pub mod cm;
pub mod config;
pub mod e8;
pub mod error;
pub mod format;
pub mod lz;
pub mod model;
mod model_v2;
pub mod preprocess;
pub mod server;
pub mod rc;
pub mod sais;
pub mod segment;
pub mod util;
pub mod word;

pub use config::Config;
pub use error::{Error, Result};
pub use format::{Archive, Entry};
