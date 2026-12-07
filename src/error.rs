//! Типизированные ошибки (SPEC §9). Каждый вариант имеет канонический текст-префикс,
//! который проверяется тестами: мутант «вернуть Ok» или «подменить текст» должен падать.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    // --- контейнер
    BadMagic,
    BadVersion { found: u8 },
    HeaderTooSmall { len: usize },
    BadFooter,
    MetaOutOfBounds { offset: u64, len: u64, file_len: u64 },
    MetaCrcMismatch { expected: u32, actual: u32 },
    MetaCorrupt(&'static str),
    MetaNotUtf8,
    BodyTableCorrupt(&'static str),
    UnsafePath(String),
    DuplicatePath(String),
    SizeMismatch { path: String, expected: u64, actual: u64 },
    CrcMismatch { path: String, expected: u32, actual: u32 },
    NoSuchEntry { index: usize, count: usize },
    FileTooLarge { path: String, size: u64 },

    // --- кодек
    BlockCorrupt(&'static str),
    BlockTooLarge { len: u64 },

    // --- параметры
    InvalidConfig(&'static str),

    // --- CLI / ввод-вывод
    PathEscape { path: String },
    Usage(String),
    Io { context: String, message: String },
}

impl Error {
    /// Стабильный идентификатор варианта — используется в тестах и в PROOF.
    pub fn kind(&self) -> &'static str {
        match self {
            Error::BadMagic => "BadMagic",
            Error::BadVersion { .. } => "BadVersion",
            Error::HeaderTooSmall { .. } => "HeaderTooSmall",
            Error::BadFooter => "BadFooter",
            Error::MetaOutOfBounds { .. } => "MetaOutOfBounds",
            Error::MetaCrcMismatch { .. } => "MetaCrcMismatch",
            Error::MetaCorrupt(_) => "MetaCorrupt",
            Error::MetaNotUtf8 => "MetaNotUtf8",
            Error::BodyTableCorrupt(_) => "BodyTableCorrupt",
            Error::UnsafePath(_) => "UnsafePath",
            Error::DuplicatePath(_) => "DuplicatePath",
            Error::SizeMismatch { .. } => "SizeMismatch",
            Error::CrcMismatch { .. } => "CrcMismatch",
            Error::NoSuchEntry { .. } => "NoSuchEntry",
            Error::FileTooLarge { .. } => "FileTooLarge",
            Error::BlockCorrupt(_) => "BlockCorrupt",
            Error::BlockTooLarge { .. } => "BlockTooLarge",
            Error::InvalidConfig(_) => "InvalidConfig",
            Error::PathEscape { .. } => "PathEscape",
            Error::Usage(_) => "Usage",
            Error::Io { .. } => "Io",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::BadMagic => write!(f, "not a .cmx archive: bad magic"),
            Error::BadVersion { found } => {
                write!(f, "unsupported archive version: {found} (expected 2)")
            }
            Error::HeaderTooSmall { len } => {
                write!(f, "file too small to be a .cmx archive: {len} bytes")
            }
            Error::BadFooter => write!(f, "missing ENDLITE signature: archive is truncated"),
            Error::MetaOutOfBounds { offset, len, file_len } => write!(
                f,
                "metadata out of bounds: offset={offset} len={len} file_len={file_len}"
            ),
            Error::MetaCrcMismatch { expected, actual } => write!(
                f,
                "metadata CRC mismatch: expected {expected:08X}, actual {actual:08X}"
            ),
            Error::MetaCorrupt(what) => write!(f, "corrupt metadata: {what}"),
            Error::MetaNotUtf8 => write!(f, "metadata is not valid UTF-8"),
            Error::BodyTableCorrupt(what) => write!(f, "corrupt body table: {what}"),
            Error::UnsafePath(p) => write!(f, "unsafe path in archive: {p}"),
            Error::DuplicatePath(p) => write!(f, "duplicate path: {p}"),
            Error::SizeMismatch { path, expected, actual } => {
                write!(f, "size mismatch for {path}: expected {expected}, got {actual}")
            }
            Error::CrcMismatch { path, expected, actual } => {
                write!(f, "CRC mismatch for {path}: expected {expected:08X}, got {actual:08X}")
            }
            Error::NoSuchEntry { index, count } => {
                write!(f, "no such entry: index {index} of {count}")
            }
            Error::FileTooLarge { path, size } => {
                write!(f, "file too large for this format: {path} ({size} bytes)")
            }
            Error::BlockCorrupt(what) => write!(f, "corrupt block: {what}"),
            Error::BlockTooLarge { len } => write!(f, "implausible block length: {len}"),
            Error::InvalidConfig(what) => write!(f, "invalid codec config: {what}"),
            Error::PathEscape { path } => {
                write!(f, "refusing to write outside destination: {path}")
            }
            Error::Usage(msg) => write!(f, "{msg}"),
            Error::Io { context, message } => write!(f, "io error ({context}): {message}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io { context: "filesystem".into(), message: e.to_string() }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    // oracle:     SPEC §9 — канонические тексты-префиксы
    // invariant:  каждый вариант имеет непустой стабильный kind()
    // negative:   n/a (проверка текстов)
    // mutation:   error_text_prefix ("corrupt block" -> пустая строка), kind_str_same
    #[test]
    fn error_texts_match_spec_prefixes() {
        let cases: Vec<(Error, &str)> = vec![
            (Error::BadMagic, "not a .cmx archive"),
            (Error::BadVersion { found: 1 }, "unsupported archive version: 1"),
            (Error::HeaderTooSmall { len: 3 }, "file too small to be a .cmx archive"),
            (Error::BadFooter, "missing ENDLITE signature"),
            (Error::MetaOutOfBounds { offset: 1, len: 2, file_len: 0 }, "metadata out of bounds"),
            (Error::MetaCrcMismatch { expected: 1, actual: 2 }, "metadata CRC mismatch"),
            (Error::MetaCorrupt("x"), "corrupt metadata"),
            (Error::MetaNotUtf8, "metadata is not valid UTF-8"),
            (Error::BodyTableCorrupt("x"), "corrupt body table"),
            (Error::UnsafePath("../x".into()), "unsafe path in archive"),
            (Error::DuplicatePath("a".into()), "duplicate path"),
            (Error::SizeMismatch { path: "a".into(), expected: 1, actual: 2 }, "size mismatch"),
            (Error::CrcMismatch { path: "a".into(), expected: 1, actual: 2 }, "CRC mismatch"),
            (Error::NoSuchEntry { index: 5, count: 1 }, "no such entry"),
            (Error::FileTooLarge { path: "a".into(), size: 9 }, "file too large"),
            (Error::BlockCorrupt("x"), "corrupt block"),
            (Error::BlockTooLarge { len: 1 }, "implausible block length"),
            (Error::InvalidConfig("mem_delta"), "invalid codec config"),
            (Error::PathEscape { path: "a".into() }, "refusing to write outside destination"),
        ];
        for (err, prefix) in &cases {
            let text = err.to_string();
            assert!(text.starts_with(prefix), "{text:?} не начинается с {prefix:?}");
            assert!(!err.kind().is_empty());
        }
        // коды не должны схлопываться в один: иначе тесты на kind() декоративны
        let kinds: std::collections::BTreeSet<&str> = cases.keys_kinds();
        assert!(kinds.len() >= 18, "kind() слишком часто повторяется: {kinds:?}");
    }

    trait KeysKinds {
        fn keys_kinds(&self) -> std::collections::BTreeSet<&'static str>;
    }
    impl KeysKinds for Vec<(Error, &str)> {
        fn keys_kinds(&self) -> std::collections::BTreeSet<&'static str> {
            self.iter().map(|(e, _)| e.kind()).collect()
        }
    }
}
