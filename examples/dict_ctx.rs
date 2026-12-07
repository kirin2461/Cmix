//! Кандидат 2 (словарный контекст): верхняя оценка. Сколько стоит байт, если
//! известен контекст в виде (а) суффикса текущего токена — это то, что у модели
//! УЖЕ есть (word_hash по 8 последним символам), (б) ID предыдущего токена
//! (словарь токенов), (в) позиция внутри токена, (г) словарь «предыдущий+позиция».
//! Стоимость считается плагином со сглаживанием 258 — как в PR-006.
use std::collections::HashMap;

fn cost(data: &[u8], ctx: &[usize], alpha: usize) -> f64 {
    let mut tab: HashMap<u64, Vec<u32>> = HashMap::new();
    let mut bits = 0.0;
    for (i, &b) in data.iter().enumerate() {
        let key = ctx[i] as u64;
        let e = tab.entry(key).or_insert_with(|| vec![0u32; alpha]);
        let total: u32 = e.iter().sum();
        let c = e[b as usize] as f64;
        bits += -((c + 1.0) / (total as f64 + alpha as f64 + 1.0)).log2();
        e[b as usize] += 1;
    }
    bits
}

fn main() {
    println!("{:<12} {:>7} {:>9} {:>9} {:>9} {:>9} {:>9}  вердикт", "файл", "байт", "порядок6", "суф.токена", "токен-1", "позиция", "ток-1+поз");
    for f in ["source.py", "source.rs", "text1m.txt", "app.log", "data.json"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        let d = &data[..(192 << 10).min(data.len())];
        let n = d.len();
        // разметка токенов
        let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        let mut tok_start = vec![0usize; n];
        let mut tok_id = vec![0usize; n];
        let mut pos_in_tok = vec![0usize; n];
        let mut ids: HashMap<&[u8], usize> = HashMap::new();
        let mut i = 0;
        while i < n {
            if is_word(d[i]) {
                let s = i;
                while i < n && is_word(d[i]) { i += 1; }
                let next = ids.len() + 1;
                let id = *ids.entry(&d[s..i]).or_insert(next);
                for k in s..i { tok_start[k] = s; tok_id[k] = id; pos_in_tok[k] = k - s; }
            } else { tok_start[i] = i; tok_id[i] = 0; pos_in_tok[i] = 0; i += 1; }
        }
        // (а) порядок 6
        let mut ctx6 = vec![0usize; n];
        for k in 0..n { ctx6[k] = if k < 6 { 0 } else { (1usize << 48) | (d[k-6] as usize) << 40 | (d[k-5] as usize) << 32 | (d[k-4] as usize) << 24 | (d[k-3] as usize) << 16 | (d[k-2] as usize) << 8 | d[k-1] as usize }; }
        // (б) суффикс текущего токена до 8 символов
        let mut ctx_suf = vec![0usize; n];
        for k in 0..n {
            let s = tok_start[k].max(k.saturating_sub(8));
            let mut h = 1usize;
            for j in s..k { h = h.wrapping_mul(257).wrapping_add(d[j] as usize + 1); }
            ctx_suf[k] = h & 0xFFFFF;
        }
        // (в) ID предыдущего токена
        let mut ctx_prev = vec![0usize; n];
        for k in 0..n {
            let mut j = k;
            while j > 0 && tok_id[j] == tok_id[k] && tok_id[k] != 0 { j -= 1; }
            ctx_prev[k] = if j == 0 { 0 } else { tok_id[j - 1] };
        }
        // (г) позиция внутри токена
        let ctx_pos: Vec<usize> = pos_in_tok.iter().map(|&p| p.min(7)).collect();
        // (д) предыдущий токен + позиция
        let ctx_both: Vec<usize> = (0..n).map(|k| ctx_prev[k] * 8 + ctx_pos[k].min(7)).collect();
        let c6 = cost(d, &ctx6, 256) / n as f64;
        let cs = cost(d, &ctx_suf, 256) / n as f64;
        let cp = cost(d, &ctx_prev, 256) / n as f64;
        let cpos = cost(d, &ctx_pos, 256) / n as f64;
        let cb = cost(d, &ctx_both, 256) / n as f64;
        let best = c6.min(cs).min(cp).min(cpos).min(cb);
        println!("{f:<12} {n:>7} {c6:>9.3} {cs:>9.3} {cp:>9.3} {cpos:>9.3} {cb:>9.3}  {}",
            if (c6 - best) / c6 > 0.03 { format!("резерв {:.1}% от порядка6", (c6 - best) / c6 * 100.0) } else { "резерва нет (<3%)".into() });
    }
    println!("\nб/б; «суф.токена» — то, что модель уже видит через word_hash; остальные столбцы — то, что дал бы словарь");
}
