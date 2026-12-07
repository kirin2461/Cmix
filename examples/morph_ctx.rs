//! Кандидат «морфемный словарь»: сколько информации даёт СТЕМ предыдущего слова
//! сверх того, что модель уже видит из предыдущих байтов?
//!
//! Почему именно так. `word_hash` — это ПРЕФИКС текущего токена, то есть
//! «корень + уже набранное окончание». Отличить морфемы внутри одного токена
//! каузально невозможно: словарь морфем даёт только одно новое — сведения о
//! СЛЕДУЮЩЕМ слове из формы ПРЕДЫДУЩЕГО (после «...ing» ждём одно, после
//! «...tion» другое). Поэтому мерим ровно это:
//!
//!   H(x | prev1)  →  H(x | prev2)  →  H(x | prev2, stem(prev word))
//!
//! где stem — токен со срезанными частыми окончаниями. Если прирост между
//! вторым и третьим столбцом около нуля, морфемный словарь не нужен.
use std::collections::HashMap;

/// Смешанная (backoff) оценка: P(x) = (c_fine + λ·P_coarse) / (n_fine + λ).
/// Так оценивает и сама модель — микшер даёт редкому контексту малый вес.
fn mixed_entropy(data: &[u8], coarse: &[u32], fine: &[u32], lam: f64) -> f64 {
    let mut tc: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut tf: HashMap<u32, Vec<u32>> = HashMap::new();
    let alpha = 256.0;
    let mut bits = 0.0;
    for i in 0..data.len() {
        let b = data[i] as usize;
        // P_coarse по сглаженной KT-подобной оценке
        let ce = tc.entry(coarse[i]).or_insert_with(|| vec![0u32; 256]);
        let cn: u32 = ce.iter().sum();
        let pc = (ce[b] as f64 + 1.0) / (cn as f64 + alpha);
        let fe = tf.entry(fine[i]).or_insert_with(|| vec![0u32; 256]);
        let fn_: u32 = fe.iter().sum();
        let pf = (fe[b] as f64 + lam * pc) / (fn_ as f64 + lam);
        bits += -pf.log2();
        ce[b] += 1;
        fe[b] += 1;
    }
    bits / data.len() as f64
}

fn entropy(data: &[u8], ctx: &[u32], alpha: usize) -> f64 {
    let mut tab: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut bits = 0.0;
    for (i, &b) in data.iter().enumerate() {
        let e = tab.entry(ctx[i]).or_insert_with(|| vec![0u32; alpha]);
        let total: u32 = e.iter().sum();
        let c = e[b as usize] as f64;
        bits += -((c + 1.0) / (total as f64 + alpha as f64 + 1.0)).log2();
        e[b as usize] += 1;
    }
    bits / data.len() as f64
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// Срезать частые окончания — грубая, но честная «морфология без словаря».
fn stem(tok: &[u8]) -> &[u8] {
    const SUF: [&[u8]; 16] = [
        b"ingly", b"tion", b"ment", b"ness", b"able", b"ings", b"ing", b"ies", b"ied", b"est",
        b"ers", b"ed", b"es", b"ly", b"ts", b"ov",
    ];
    for s in SUF {
        if tok.len() > s.len() + 2 && tok.ends_with(s) {
            return &tok[..tok.len() - s.len()];
        }
    }
    tok
}

fn main() {
    println!(
        "{:<12} {:>7} {:>8} {:>8} {:>9} {:>9} {:>9} {:>9}  вердикт",
        "файл", "байт", "H|p1", "H|p2", "H|p3", "+stem", "Δ", "K"
    );
    for f in ["source.py", "source.rs", "app.log", "data.json", "text1m.txt"] {
        let raw = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let d = &raw[..(192 << 10).min(raw.len())];
        let n = d.len();

        // токены: id, stem id
        let mut tok_id = vec![0u32; n];
        let mut stem_id = vec![0u32; n];
        let mut ids: HashMap<&[u8], u32> = HashMap::new();
        let mut sids: HashMap<&[u8], u32> = HashMap::new();
        let mut i = 0;
        while i < n {
            if is_word(d[i]) {
                let s = i;
                while i < n && is_word(d[i]) {
                    i += 1;
                }
                let nid = ids.len() as u32 + 1;
                let id = *ids.entry(&d[s..i]).or_insert(nid);
                let st = stem(&d[s..i]);
                let nsid = sids.len() as u32 + 1;
                let sid = *sids.entry(st).or_insert(nsid);
                for k in s..i {
                    tok_id[k] = id;
                    stem_id[k] = sid;
                }
            } else {
                i += 1;
            }
        }

        // stem предыдущего ЗАВЕРШЁННОГО слова для каждой позиции
        let mut prev_stem = vec![0u32; n];
        let mut prev_src = vec![0u32; n];
        let mut last_done: u32 = 0;
        let mut last_tok: u32 = 0;
        let mut j = 0;
        while j < n {
            prev_stem[j] = last_done;
            prev_src[j] = last_tok;
            let t = tok_id[j];
            if t != 0 {
                let mut k = j;
                while k < n && tok_id[k] == t {
                    prev_stem[k] = last_done;
                    prev_src[k] = last_tok;
                    k += 1;
                }
                last_done = stem_id[j];
                last_tok = t;
                j = k;
            } else {
                j += 1;
            }
        }

        let p1: Vec<u32> = (0..n).map(|k| if k < 1 { 0 } else { d[k - 1] as u32 + 1 }).collect();
        let p2: Vec<u32> = (0..n)
            .map(|k| {
                if k < 2 {
                    0
                } else {
                    ((d[k - 2] as u32 + 1) << 9) | (d[k - 1] as u32 + 1)
                }
            })
            .collect();
        let p3: Vec<u32> = (0..n)
            .map(|k| {
                if k < 3 {
                    0
                } else {
                    ((d[k - 3] as u32 + 1) << 18)
                        | ((d[k - 2] as u32 + 1) << 9)
                        | (d[k - 1] as u32 + 1)
                }
            })
            .collect();
        // лестница: каждый уровень добавляет один уровень детализации
        let e1 = entropy(d, &p1, 256);
        let e2 = mixed_entropy(d, &p1, &p2, 8.0);
        let e3 = mixed_entropy(d, &p2, &p3, 8.0);
        // плюс stem предыдущего слова поверх order-2 и поверх order-3
        let mut best_stem = f64::INFINITY;
        let mut best_k = 0;
        for k in [8usize, 16, 64, 256] {
            let fine: Vec<u32> = (0..n)
                .map(|q| {
                    let base = if q < 2 {
                        0
                    } else {
                        ((d[q - 2] as u32 + 1) << 9) | (d[q - 1] as u32 + 1)
                    };
                    base | (((prev_stem[q] as usize % k) as u32) << 18)
                })
                .collect();
            let v = mixed_entropy(d, &p2, &fine, 8.0);
            if v < best_stem {
                best_stem = v;
                best_k = k;
            }
        }
        let delta = e2 - best_stem;
        println!(
            "{f:<12} {n:>7} {e1:>8.3} {e2:>8.3} {e3:>8.3} {best_stem:>9.3} {delta:>+8.3} {best_k:>7}  {}",
            if delta > 0.005 {
                format!("резерв {:.1}% от order-2", 100.0 * delta / e2)
            } else {
                "резерва нет (<0.005 б/б)".into()
            }
        );
    }
    println!("\nб/б; K — во сколько значений сжимается stem предыдущего слова; Δ — сколько даёт он сверх двух предыдущих байтов");
}
