//! P2 (суперстатистика): стационарен ли оптимальный шаг микшера по файлу?
//! Если оптимальный `lr` систематически различается по участкам, «температура
//! обучения» флуктуирует ⇒ по теории суперстатистики оптимальный шаг задаётся
//! не числом, а распределением (q-экспоненциальная смесь).
use cmix_lite::cm::compress;
use cmix_lite::config::Config;

fn main() {
    let data = std::fs::read("tests/corpus/text1m.txt").expect("корпус");
    let band = 131_072;
    let lrs = [96u8, 128, 160, 192, 224, 255];
    let bands: Vec<&[u8]> = data.chunks(band).collect();
    println!("участков: {}, по {} Б", bands.len(), band);
    let mut best_per_band = Vec::new();
    for (bi, b) in bands.iter().enumerate() {
        let mut row = Vec::new();
        for &lr in &lrs {
            let cfg = Config::new(0, lr).expect("cfg");
            row.push(compress(b, cfg).len());
        }
        let best = (0..lrs.len()).min_by_key(|&i| row[i]).unwrap_or(0);
        best_per_band.push(lrs[best]);
        println!("участок {bi}: {:?}  → лучший lr={}", row, lrs[best]);
    }
    println!("\nлучший lr по участкам: {best_per_band:?}");
    let mut uniq: Vec<u8> = best_per_band.clone();
    uniq.sort_unstable();
    uniq.dedup();
    println!("различных оптимальных lr: {} ({:?})", uniq.len(), uniq);
}
