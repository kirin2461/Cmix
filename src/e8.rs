//! E8E9-фильтр для x86-кода (PR-028, подход zpaq / lpaq).
//!
//! Зачем: в x86 команды `CALL` (0xE8) и `JMP` (0xE9) хранят СМЕЩЕНИЕ от текущей
//! позиции, а не абсолютный адрес. Одна и та же подпрограмма, вызванная из разных
//! мест, даёт разные 4 байта — модель не видит повтора. Фильтр заменяет смещение
//! на абсолютную величину (позиция + смещение), и одинаковые цели вызова
//! начинают выглядеть одинаково.
//!
//! Обратимость: размер адреса не меняется, меняются только 3 средних байта.
//! Прямой проход ИДЁТ С КОНЦА блока (i от n-5 вниз), обратный — с начала:
//! байт, который в прямом проходе ещё не обработан (он левее, i меньше), в
//! обратном проходе уже восстановлен. Поэтому обе стороны видят один и тот же
//! шаблон и одно и то же смещение `i`.
//!
//! Безопасность для не-x86 данных: шаблон требует `buf[i+4]` ∈ {0x00, 0xFF},
//! вероятность в случайных данных 2^-14, а в ASCII/UTF-8 байтов 0xE8/0xE9/0xFF
//! почти нет. Замер examples/e8_measure.rs: на четырёх текстовых файлах корпуса
//! ноль совпадений. Всё равно применяем только если фильтр уменьшил поток —
//! решение принимается по факту, как и с режимами.

/// Прямой фильтр: смещения → абсолютные адреса. Читает блок с конца.
pub fn encode(buf: &mut [u8]) {
    let n = buf.len();
    if n < 5 {
        return;
    }
    for i in (0..=n - 5).rev() {
        if (buf[i] & 254) == 0xe8 && ((buf[i + 4].wrapping_add(1)) & 254) == 0 {
            let x = u32::from_le_bytes([buf[i + 1], buf[i + 2], buf[i + 3], 0]);
            let v = x.wrapping_add(i as u32) & 0x00ff_ffff;
            buf[i + 1..i + 4].copy_from_slice(&v.to_le_bytes()[..3]);
        }
    }
}

/// Обратный фильтр: абсолютные адреса → смещения. Читает блок с начала.
pub fn decode(buf: &mut [u8]) {
    let n = buf.len();
    if n < 5 {
        return;
    }
    for i in 0..=n - 5 {
        if (buf[i] & 254) == 0xe8 && ((buf[i + 4].wrapping_add(1)) & 254) == 0 {
            let x = u32::from_le_bytes([buf[i + 1], buf[i + 2], buf[i + 3], 0]);
            let v = x.wrapping_sub(i as u32) & 0x00ff_ffff;
            buf[i + 1..i + 4].copy_from_slice(&v.to_le_bytes()[..3]);
        }
    }
}

/// Сколько раз шаблон встречается в данных. Дешёвый тест «стоит ли пробовать
/// фильтр»: ноль означает, что фильтр ничего не изменит.
pub fn count_patterns(buf: &[u8]) -> usize {
    let n = buf.len();
    if n < 5 {
        return 0;
    }
    let mut c = 0;
    for i in 0..=n - 5 {
        if (buf[i] & 254) == 0xe8 && ((buf[i + 4].wrapping_add(1)) & 254) == 0 {
            c += 1;
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(data: &[u8]) {
        let mut f = data.to_vec();
        encode(&mut f);
        let mut b = f.clone();
        decode(&mut b);
        assert_eq!(b, data, "E8E9 обязан быть обратимым");
    }

    #[test]
    fn roundtrip_on_patterns() {
        // плотная набивка шаблонами: E8/E9 xx xx xx 00/FF, в том числе
        // перекрывающиеся и в самом конце блока
        let mut d = Vec::new();
        for i in 0..500u32 {
            d.extend_from_slice(&[0xe8, (i % 251) as u8, (i / 7) as u8, (i / 13) as u8, if i % 2 == 0 { 0 } else { 0xff }]);
            d.push((i % 256) as u8);
        }
        roundtrip(&d);
        roundtrip(&d[..5]);
        roundtrip(&d[..4]);
        roundtrip(&[]);
    }

    #[test]
    fn roundtrip_on_real_elf() {
        let Ok(data) = std::fs::read("tests/corpus/exe.bin") else { return };
        assert!(count_patterns(&data) > 100, "в ELF обязаны быть шаблоны CALL/JMP");
        roundtrip(&data);
    }

    #[test]
    fn roundtrip_on_text() {
        let data = std::fs::read("tests/corpus/text.txt").expect("корпус");
        roundtrip(&data);
    }

    /// Три вызова одной цели из разных мест: до фильтра три разных 4-байтных
    /// смещения, после — одинаковые абсолютные адреса (признак того, что фильтр
    /// делает своё дело).
    #[test]
    fn same_target_becomes_identical_bytes() {
        let mut d = vec![0x90u8; 5000];
        let target = 0x2000u32;
        let sites = [100usize, 2000, 4000];
        for &at in &sites {
            d[at] = 0xe8;
            let disp = target.wrapping_sub(at as u32 + 5);
            d[at + 1..at + 5].copy_from_slice(&disp.to_le_bytes());
        }
        // шаблон требует байт 4 == 0x00 (для адресов < 2^24 это старший байт)
        let before: Vec<[u8; 4]> = sites.iter().map(|&at| d[at + 1..at + 5].try_into().unwrap()).collect();
        let mut f = d.clone();
        encode(&mut f);
        let after: Vec<[u8; 4]> = sites.iter().map(|&at| f[at + 1..at + 5].try_into().unwrap()).collect();
        assert_eq!(count_patterns(&d), sites.len(), "все три вызова обязаны попасть под шаблон");
        assert_ne!(before[0], before[1], "смещения до фильтра разные");
        assert_eq!(after[0], after[1], "адреса после фильтра совпадают");
        assert_eq!(after[1], after[2], "адреса после фильтра совпадают");
        roundtrip(&d);
    }
}
