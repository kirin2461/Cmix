//! SA-IS: построение суффиксного массива за O(n) (Nong, Zhang, Chan, 2009).
//!
//! Зачем: префиксное удвоение даёт O(n log² n) и на блоке 1 МиБ стоило 2.33 с
//! (440 КиБ/с, examples/bwt_speed.rs). SA-IS линеен — единственный способ вернуть
//! скорость, потерянную на BWT, не теряя сжатия.
//!
//! Реализация с сентинелом: строка переводится в `t[i] = s[i]+1`, в конец
//! добавляется единственный ноль. Сентинел делает три вещи, без которых схема
//! ломается (проверено на контрпримерах):
//!   * все LMS-бакеты разложены в правильном порядке (без него S-проход пишет
//!     ниже начала бакета — падало на `index out of bounds` для alpha=2, n=64);
//!   * пустой суффикс всегда участвует в индуцировании как обычный L-суффикс;
//!   * LMS-позиция всегда существует (последняя позиция строки), поэтому нет
//!     отдельной ветки «LMS нет» — она была неверна: `[0,1,0]` LMS не имеет,
//!     но невозрастающей не является.
//! После построения индексы сентинела отбрасываются, остальные сдвигаются на −1.

const EMPTY: u32 = u32::MAX;

/// Суффиксный массив строки `s` над алфавитом `0..=k`.
pub fn suffix_array(s: &[u32], k: u32) -> Vec<u32> {
    let n = s.len();
    match n {
        0 => return Vec::new(),
        1 => return vec![0],
        _ => {}
    }
    let mut t: Vec<u32> = Vec::with_capacity(n + 1);
    t.extend(s.iter().map(|&c| c + 1));
    t.push(0);
    let mut sa = core(&t, k + 1);
    sa.retain(|&i| (i as usize) < n);
    sa
}

/// SA для уже подготовленной строки: `t` заканчивается единственным нулём-сентинелом,
/// все прочие элементы ≥ 1, алфавит `0..=upper`. Индекс сентинела в результат НЕ входит.
///
/// Нужен, чтобы не копировать данные дважды: `suffix_array` добавляет сентинел
/// копией, а BWT строит подготовленную строку сразу из `s+s`.
pub fn suffix_array_of_prepared(t: &mut Vec<u32>, upper: u32) -> Vec<u32> {
    let n = t.len() - 1; // без сентинела
    let mut sa = core(t, upper);
    sa.retain(|&i| (i as usize) < n);
    sa
}

/// Наивная сортировка суффиксов: базовый случай рекурсии и эталон в тестах.
fn naive(s: &[u32]) -> Vec<u32> {
    let mut idx: Vec<u32> = (0..s.len() as u32).collect();
    idx.sort_by(|&a, &b| s[a as usize..].cmp(&s[b as usize..]));
    idx
}

/// Ядро SA-IS для строки с единственным минимальным элементом в конце.
fn core(t: &[u32], upper: u32) -> Vec<u32> {
    let n = t.len();
    if n == 1 {
        return vec![0];
    }
    if n < 48 {
        return naive(t);
    }
    let u = upper as usize + 2;

    // ls[i] = true => суффикс i S-типа. ls[n-1] = true: сентинел меньше всего.
    let mut ls = vec![false; n];
    ls[n - 1] = true;
    for i in (0..n - 1).rev() {
        ls[i] = if t[i] == t[i + 1] { ls[i + 1] } else { t[i] < t[i + 1] };
    }

    // start[c] — начало бакета c, cnt[c] — его размер.
    let mut cnt = vec![0u32; u];
    for &c in t {
        cnt[c as usize] += 1;
    }
    let mut start = vec![0u32; u];
    let mut acc = 0u32;
    for c in 0..u {
        start[c] = acc;
        acc += cnt[c];
    }

    let mut lms_index = vec![EMPTY; n];
    let mut lms: Vec<u32> = Vec::new();
    for i in 1..n {
        if !ls[i - 1] && ls[i] {
            lms_index[i] = lms.len() as u32;
            lms.push(i as u32);
        }
    }
    let m = lms.len();

    let mut sa = vec![EMPTY; n];
    induce(&mut sa, t, &ls, &start, &cnt, &lms);

    // Порядок LMS-подстрок, вычитанный из первого прохода.
    let mut sorted_lms: Vec<u32> = Vec::with_capacity(m);
    for &v in sa.iter() {
        if v != EMPTY && lms_index[v as usize] != EMPTY {
            sorted_lms.push(v);
        }
    }

    // Именуем LMS-подстроки: сравнение идёт до следующей LMS-позиции включительно.
    let mut rec = vec![0u32; m];
    let mut rec_upper = 0u32;
    for i in 1..m {
        let l0 = sorted_lms[i - 1] as usize;
        let r0 = sorted_lms[i] as usize;
        let end_l = {
            let nx = lms_index[l0] + 1;
            if nx < m as u32 { lms[nx as usize] as usize } else { n }
        };
        let end_r = {
            let nx = lms_index[r0] + 1;
            if nx < m as u32 { lms[nx as usize] as usize } else { n }
        };
        let mut same = end_l - l0 == end_r - r0;
        if same {
            let (mut a, mut b) = (l0, r0);
            while a < end_l {
                if t[a] != t[b] || ls[a] != ls[b] {
                    same = false;
                    break;
                }
                a += 1;
                b += 1;
            }
        }
        if !same {
            rec_upper += 1;
        }
        rec[lms_index[r0] as usize] = rec_upper;
    }

    let rec_sa = if m > 1 { core(&rec, rec_upper) } else { vec![0] };
    let ordered: Vec<u32> = rec_sa.iter().map(|&i| lms[i as usize]).collect();

    induce(&mut sa, t, &ls, &start, &cnt, &ordered);
    sa
}

/// Три прохода индуцирования: LMS в хвосты бакетов, L слева направо, S справа налево.
fn induce(sa: &mut [u32], t: &[u32], ls: &[bool], start: &[u32], cnt: &[u32], pre: &[u32]) {
    let n = t.len();
    sa.fill(EMPTY);

    // 1. LMS-суффиксы в хвосты бакетов, в обратном текстовом порядке.
    let mut cur = start.to_vec();
    for &d in pre.iter().rev() {
        let c = t[d as usize] as usize;
        cur[c + 1] -= 1;
        sa[cur[c + 1] as usize] = d;
    }

    // 2. L-тип слева направо: дописываем в начало бакета.
    let mut cur = start.to_vec();
    for i in 0..n {
        let v = sa[i];
        if v != EMPTY && v > 0 && !ls[v as usize - 1] {
            let c = t[v as usize - 1] as usize;
            sa[cur[c] as usize] = v - 1;
            cur[c] += 1;
        }
    }

    // 3. S-тип справа налево: дописываем в конец бакета.
    let mut cur: Vec<u32> = (0..start.len()).map(|c| start[c] + cnt[c]).collect();
    for i in (0..n).rev() {
        let v = sa[i];
        if v != EMPTY && v > 0 && ls[v as usize - 1] {
            let c = t[v as usize - 1] as usize;
            cur[c] -= 1;
            sa[cur[c] as usize] = v - 1;
        }
    }
}

/// Удобная обёртка для BWT: порядок циклических ротаций `s` (по SA строки `s+s`).
///
/// `sa(ss)` сортирует суффиксы `ss`, а суффикс `ss[i..]` длиной ≥ n начинается с
/// ротации `i`, поэтому индексы `< n` идут в порядке ротаций. Для периодических
/// строк часть ротаций совпадает, и порядок внутри класса равных произволен —
/// для BWT это безопасно: и кодер, и LF-декодер работают на одной перестановке.
pub fn rotation_order(s: &[u32], k: u32) -> Vec<u32> {
    let n = s.len();
    if n <= 1 {
        return (0..n as u32).collect();
    }
    let mut dd = Vec::with_capacity(2 * n);
    dd.extend_from_slice(s);
    dd.extend_from_slice(s);
    suffix_array(&dd, k)
        .into_iter()
        .filter(|&i| (i as usize) < n)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn naive_ref(s: &[u32]) -> Vec<u32> {
        let mut idx: Vec<u32> = (0..s.len() as u32).collect();
        idx.sort_by(|&a, &b| s[a as usize..].cmp(&s[b as usize..]));
        idx
    }

    /// Полный перебор всех строк над алфавитом `alpha` длиной до `maxn`.
    fn exhaustive(alpha: u32, maxn: usize) {
        for n in 1..=maxn {
            let total = (alpha as u64).pow(n as u32);
            let mut code = 0u64;
            while code < total {
                let mut x = code;
                let mut s = Vec::with_capacity(n);
                for _ in 0..n {
                    s.push((x % alpha as u64) as u32);
                    x /= alpha as u64;
                }
                assert_eq!(suffix_array(&s, alpha - 1), naive_ref(&s), "s={s:?}");
                code += 1;
            }
        }
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    #[test]
    fn full_alphabet_2() {
        exhaustive(2, 12);
    }

    #[test]
    fn full_alphabet_1() {
        exhaustive(1, 20);
    }

    #[test]
    fn full_alphabet_3() {
        exhaustive(3, 8);
    }

    #[test]
    fn random_wide() {
        let mut r = Rng(0x9E3779B97F4A7C15);
        for &alpha in &[2u32, 3, 4, 5, 256] {
            for &n in &[47usize, 48, 49, 64, 100, 257, 1000, 4096] {
                for _ in 0..8 {
                    let s: Vec<u32> = (0..n).map(|_| r.next() as u32 % alpha).collect();
                    assert_eq!(suffix_array(&s, alpha - 1), naive_ref(&s), "alpha={alpha} n={n}");
                }
            }
        }
    }

    #[test]
    fn degenerate_shapes() {
        for &n in &[10usize, 47, 100, 1000, 5000] {
            let ones = vec![0u32; n];
            assert_eq!(suffix_array(&ones, 0), naive_ref(&ones), "const n={n}");
            let desc: Vec<u32> = (0..n).map(|i| (n - i) as u32).collect();
            assert_eq!(suffix_array(&desc, n as u32), naive_ref(&desc), "desc n={n}");
            let asc: Vec<u32> = (0..n).map(|i| i as u32).collect();
            assert_eq!(suffix_array(&asc, n as u32), naive_ref(&asc), "asc n={n}");
            let per: Vec<u32> = (0..n).map(|i| (i % 3) as u32).collect();
            assert_eq!(suffix_array(&per, 2), naive_ref(&per), "periodic n={n}");
            let ramp: Vec<u32> = (0..n).map(|i| (i % 256) as u32).collect();
            assert_eq!(suffix_array(&ramp, 255), naive_ref(&ramp), "ramp n={n}");
        }
    }

    /// Свойство, нужное BWT: `rotation_order` совпадает с прямым порядком ротаций
    /// (при равных ротациях порядок внутри класса произволен — сравниваем ротации).
    #[test]
    fn rotations_match() {
        let mut r = Rng(42);
        for &alpha in &[1u32, 2, 3, 4, 256] {
            for &n in &[1usize, 2, 3, 5, 17, 64, 129, 500] {
                for _ in 0..8 {
                    let s: Vec<u32> = (0..n).map(|_| r.next() as u32 % alpha).collect();
                    let got = rotation_order(&s, alpha - 1);
                    let key = |i: u32| -> Vec<u32> {
                        (0..n).map(|k| s[(i as usize + k) % n]).collect()
                    };
                    let mut expect: Vec<u32> = (0..n as u32).collect();
                    expect.sort_by_key(|&i| key(i));
                    let ga: Vec<Vec<u32>> = got.iter().map(|&i| key(i)).collect();
                    let gb: Vec<Vec<u32>> = expect.iter().map(|&i| key(i)).collect();
                    assert_eq!(ga, gb, "alpha={alpha} n={n} s={s:?}");
                }
            }
        }
    }
}
