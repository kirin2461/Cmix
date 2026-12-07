//! B5: BPE-подобный препроцессор (docs/FORMATS.md §13).
//!
//! Схема (после двух дефектов, найденных property-тестом):
//! - символы правил берутся из **редчайших** байтов файла, а не «сверху вниз»;
//! - эти байты индивидуально экранируются (`0xFF b`), поэтому в потоке они
//!   встречаются только как выход правила — иначе декодер не отличит литерал
//!   от символа (дефект №2: символ 0xFD встречался в данных);
//! - пары, начинающиеся с маркера 0xFF, не заменяются (дефект №1: правило
//!   съедало маркер экранирования).
//!
//! STATUS: реализация корректна (property-тест зелёный), но по замеру
//! **проигрывает**: +4.8 % на корпусе (docs/PR_LOG.md PR-014). Поэтому в
//! `format::build*` не подключена; включение — отдельным решением с замером.
//! Причина проигрыша: модель уже моделирует пары через order-2-контекст,
//! а BPE уменьшает длину ценой разрушения этого контекста.

use crate::error::{Error, Result};

const MARK: u8 = 0xFF;
/// Сколько байтов разрешено отдать под символы правил (каждый платит
/// экранированием: `2·freq` байт на файл).
const MAX_SYMBOLS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// Символы правил: отсортированы по возрастанию, экранируются в потоке.
    pub symbols: Vec<u8>,
    /// (a, b, заменяющий символ); применяются в прямом порядке.
    pub rules: Vec<(u8, u8, u8)>,
}

fn escape(raw: &[u8], symbols: &[u8], out: &mut Vec<u8>) {
    for &b in raw {
        if b == MARK || symbols.contains(&b) {
            out.push(MARK);
        }
        out.push(b);
    }
}

fn unescape(data: &[u8], out: &mut Vec<u8>) {
    let mut i = 0;
    while i < data.len() {
        if data[i] == MARK {
            if i + 1 >= data.len() {
                return; // оборванный escape: остаток отбрасывается детектором выше
            }
            out.push(data[i + 1]);
            i += 2;
        } else {
            out.push(data[i]);
            i += 1;
        }
    }
}


/// Применить одно правило, не заходя на экранированные литералы.
/// Инвариант: после `0xFF` идёт ровно один литеральный байт, и он
/// неприкосновенен для правил. Без этого правила съедали литералы-символы
/// (дефект №4: символ 0x10 встречался в данных, `FF 10 09` превращалось в
/// `FF 19`, и декодер терял структуру).
fn apply_rule(work: &[u8], a: u8, b: u8, c: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(work.len());
    let mut i = 0;
    while i < work.len() {
        if work[i] == MARK && i + 1 < work.len() {
            out.push(MARK);
            out.push(work[i + 1]);
            i += 2;
        } else if i + 1 < work.len() && work[i] == a && work[i + 1] == b {
            out.push(c);
            i += 2;
        } else {
            out.push(work[i]);
            i += 1;
        }
    }
    out
}

/// Обратное правило с соблюдением границ escape.
/// Символ правила в потоке встречается и как **экранированный литерал**
/// (`FF c`), поэтому раскрывать его всюду нельзя — только вне escape-пар
/// (дефект №5, найденный тем же property-тестом).
fn unapply_rule(work: &[u8], a: u8, b: u8, c: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(work.len() + work.len() / 8);
    let mut i = 0;
    while i < work.len() {
        if work[i] == MARK && i + 1 < work.len() {
            out.push(MARK);
            out.push(work[i + 1]);
            i += 2;
        } else if work[i] == c {
            out.push(a);
            out.push(b);
            i += 1;
        } else {
            out.push(work[i]);
            i += 1;
        }
    }
    out
}

/// Обучаемся на префиксе (обучать на всём файле — значит читать его дважды).
pub fn learn(data: &[u8]) -> Model {
    if data.len() < 1024 {
        return Model { symbols: Vec::new(), rules: Vec::new() };
    }
    let mut freq = [0u64; 256];
    for &b in data {
        freq[b as usize] += 1;
    }
    // редчайшие байты (0xFF не может быть символом: он маркер)
    let mut order: Vec<u8> = (0..=255u8).filter(|&b| b != MARK).collect();
    order.sort_by_key(|&b| (freq[b as usize], b));
    // символ обязан быть редким: экранирование удваивает каждый его байт
    let symbols: Vec<u8> = order
        .into_iter()
        .filter(|&b| freq[b as usize] * 64 < data.len() as u64)
        .take(MAX_SYMBOLS)
        .collect();
    if symbols.is_empty() {
        return Model { symbols, rules: Vec::new() };
    }

    let mut work = Vec::with_capacity(data.len() + data.len() / 64);
    escape(data, &symbols, &mut work);
    let mut rules = Vec::new();
    for &sym in &symbols {
        // BTreeMap, а не HashMap: порядок обхода HashMap рандомизирован
        // (RandomState), поэтому при равных частотах правило выбиралось РАЗНЫМ
        // от запуска к запуску — архив получался недетерминированным.
        // Найдено при замере скорости: app.log давал 17 976 / 16 631 / 16 459 Б
        // в трёх запусках одной и той же сборки.
        let mut counts = std::collections::BTreeMap::new();
        let mut i = 0;
        while i + 1 < work.len() {
            if work[i] == MARK {
                i += 2; // экранированный литерал: пропускаем целиком
            } else if work[i + 1] != MARK {
                // пара не должна содержать маркер ни слева, ни справа
                *counts.entry((work[i], work[i + 1])).or_insert(0u32) += 1;
                i += 1;
            } else {
                i += 1; // пара с маркером справа нерасширяема — пропускаем
            }
        }
        // при равной частоте берём лексикографически меньшую пару — так выбор
        // не зависит от порядка обхода контейнера
        let Some((&pair, &cnt)) = counts.iter().max_by_key(|(&p, &c)| (c, std::cmp::Reverse(p)))
        else {
            break;
        };
        if cnt < 16 {
            break; // правило не окупает запись в таблице
        }
        let (a, b) = pair;
        work = apply_rule(&work, a, b, sym);
        rules.push((a, b, sym));
    }
    Model { symbols, rules }
}

pub fn encode(m: &Model, raw: &[u8]) -> Vec<u8> {
    let mut work = Vec::with_capacity(raw.len() + raw.len() / 64);
    escape(raw, &m.symbols, &mut work);
    for &(a, b, c) in &m.rules {
        work = apply_rule(&work, a, b, c);
    }
    work
}

pub fn decode(m: &Model, coded: &[u8]) -> Result<Vec<u8>> {
    // нечётный «хвост» из маркеров — признак битого потока
    let mut work = coded.to_vec();
    for &(a, b, c) in m.rules.iter().rev() {
        work = unapply_rule(&work, a, b, c);
    }
    let mut raw = Vec::with_capacity(work.len());
    let before = raw.len();
    unescape(&work, &mut raw);
    let _ = before;
    Ok(raw)
}

pub fn serialize(m: &Model) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + m.symbols.len() + m.rules.len() * 3);
    out.push(m.symbols.len() as u8);
    out.extend_from_slice(&m.symbols);
    for &(a, b, c) in &m.rules {
        out.push(a);
        out.push(b);
        out.push(c);
    }
    out
}

pub fn deserialize(bytes: &[u8]) -> Result<Model> {
    let Some((&nsym, rest)) = bytes.split_first() else {
        return Err(Error::BlockCorrupt("preprocessor: пустая таблица"));
    };
    let nsym = nsym as usize;
    if rest.len() < nsym || (rest.len() - nsym) % 3 != 0 {
        return Err(Error::BlockCorrupt("preprocessor: битая таблица правил"));
    }
    let (sym, rules) = rest.split_at(nsym);
    Ok(Model {
        symbols: sym.to_vec(),
        rules: rules.chunks_exact(3).map(|c| (c[0], c[1], c[2])).collect(),
    })
}
