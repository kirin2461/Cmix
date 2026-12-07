//! Внешняя проверка SA-IS против наивной сортировки суффиксов.
use cmix_lite::sais;

fn naive(s: &[u32]) -> Vec<u32> {
    let mut idx: Vec<u32> = (0..s.len() as u32).collect();
    idx.sort_by(|&a, &b| s[a as usize..].cmp(&s[b as usize..]));
    idx
}

fn main() {
    let mut st: u64 = 12345;
    let mut rnd = move || { st ^= st << 13; st ^= st >> 7; st ^= st << 17; st };
    let mut cases = 0u64;
    for alpha in [1u32, 2, 3, 4, 5, 256] {
        for n in [1usize, 2, 3, 4, 5, 7, 8, 16, 31, 32, 33, 40, 63, 64, 65, 100, 257, 1000, 4096, 20000] {
            for _ in 0..20 {
                let s: Vec<u32> = (0..n).map(|_| rnd() as u32 % alpha).collect();
                assert_eq!(sais::suffix_array(&s, alpha - 1), naive(&s), "alpha={alpha} n={n}");
                cases += 1;
            }
        }
    }
    for n in [10usize, 100, 1000, 5000] {
        for (name, s, k) in [
            ("const", vec![0u32; n], 0u32),
            ("periodic", (0..n).map(|i| (i % 3) as u32).collect(), 2),
            ("ramp", (0..n).map(|i| (i % 256) as u32).collect(), 255),
            ("asc", (0..n).map(|i| i as u32).collect(), n as u32),
        ] {
            assert_eq!(sais::suffix_array(&s, k), naive(&s), "{name} n={n}");
            cases += 1;
        }
    }
    println!("SA-IS: {cases} случаев (alpha 1..256, n 1..20000, константа/периодика/пила/возрастание) — совпало с наивной сортировкой");
}
