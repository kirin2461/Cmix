//! Микро-бенчмарк горячих операций модели: сколько стоит одна хэш-запись и
//! сколько таких записей делает модель на байт. Это честнее таймеров внутри цикла.
use cmix_lite::segment::{HashTable, S16};
use std::time::Instant;

fn black_box<T>(x: T) -> T { std::hint::black_box(x) }

fn main() {
    let cfg = cmix_lite::config::Config::default();
    let mut t = HashTable::new(1 << 16);
    let n = 20_000_000u64;
    // 1) get + p(): как в predict, контексты идут потоком
    let t0 = Instant::now();
    let mut acc = 0i64;
    for i in 0..n {
        let cx = i.wrapping_mul(0x9E3779B97F4A7C15) ^ (i >> 7);
        acc += black_box(t.get(cx).p()) as i64;
    }
    let ns_get = t0.elapsed().as_nanos() as f64 / n as f64;
    // 2) get + update(): как в update по биту
    let t1 = Instant::now();
    for i in 0..n {
        let cx = i.wrapping_mul(0xD6E8FEB86659FD93) ^ (i >> 11);
        t.get(cx).update((i & 1) as u8);
    }
    let ns_upd = t1.elapsed().as_nanos() as f64 / n as f64;
    // 3) S16 напрямую (o0, rep_bit лежат в массивах — без хэша)
    let mut s = vec![S16::init(); 1 << 16];
    let t2 = Instant::now();
    for i in 0..n {
        let j = (i as usize) & ((1 << 16) - 1);
        s[j].update((i & 1) as u8);
        acc += black_box(s[j].p()) as i64;
    }
    let ns_direct = t2.elapsed().as_nanos() as f64 / n as f64;

    let _ = acc;
    let _ = cfg;
    println!("одна хэш-запись: get+p {ns_get:.2} нс, get+update {ns_upd:.2} нс, S16 в массиве (update+p) {ns_direct:.2} нс");
    // бюджет: 7 хэш-таблиц (o0 + 6 порядков) и ещё 2 (word, sparse, class, rep_dist) на бит
    let per_bit = 7.0 * (ns_get + ns_upd) / 2.0;
    println!("оценка снизу на бит (7 хэше��): {per_bit:.1} нс → на байт {:.2} мкс", per_bit * 8.0 / 1000.0);
}
