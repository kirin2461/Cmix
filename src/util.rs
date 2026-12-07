//! CRC32 (IEEE, как в PNG/zip) — свой, без зависимостей.

const fn make_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}

static TABLE: [u32; 256] = make_table();

pub fn crc32(data: &[u8]) -> u32 {
    let mut c: u32 = 0xFFFF_FFFF;
    for &b in data {
        c = TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_vectors() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b"The quick brown fox jumps over the lazy dog"), 0x414F_A339);
    }
}

#[cfg(test)]
mod vector_tests {
    use super::*;

    fn load() -> Vec<(Vec<u8>, u32)> {
        let raw = include_str!("../tests/golden/crc_oracle.txt");
        let mut out = Vec::new();
        for line in raw.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let mut f = line.split_whitespace();
            let (Some(hex), Some(crc)) = (f.next(), f.next()) else { panic!("битая строка") };
            let data = if hex == "EMPTY" {
                Vec::new()
            } else {
                (0..hex.len() / 2)
                    .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).expect("hex"))
                    .collect()
            };
            out.push((data, u32::from_str_radix(crc, 16).expect("crc")));
        }
        out
    }

    // oracle:     tests/golden/crc_oracle.txt (zlib.crc32, независимый оракул по SPEC §5)
    // invariant:  CRC32 совпадает с zlib на 23 векторах, включая пустой вход
    // negative:   пустые данные (EMPTY)
    // mutation:   crc_init_value_wrong, crc_no_final_xor
    #[test]
    fn crc_matches_zlib_oracle() {
        let vectors = load();
        assert!(vectors.len() >= 23);
        for (data, expected) in vectors {
            assert_eq!(crc32(&data), expected, "data len={}", data.len());
        }
    }

    // oracle:     SPEC §5 — независимость от разбиения на куски (свойство линейности)
    // invariant:  crc(a++b) считается последовательно, без скрытого состояния
    // negative:   n/a
    // mutation:   crc_state_not_reset (глобальное состояние между вызовами)
    #[test]
    fn crc_is_independent_across_calls() {
        let a = b"first chunk".to_vec();
        let b = b"second chunk".to_vec();
        let c1 = crc32(&a);
        let _ = crc32(&b);
        assert_eq!(crc32(&a), c1);
        let mut both = a.clone();
        both.extend_from_slice(&b);
        assert_ne!(crc32(&both), c1 ^ crc32(&b));
    }
}
