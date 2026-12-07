//! PHYSICS.md §5.3: «холодная» память — доля состояния, которую модель держит,
//! но не использует. Прямое измерение заполнения таблиц после сжатия 1 МиБ.
use cmix_lite::config::Config;
use cmix_lite::model::Model;

fn main() {
    for name in ["text1m.txt", "source.py", "data.json"] {
        let data = std::fs::read(format!("tests/corpus/{name}")).expect("корпус");
        let slice = &data[..data.len().min(1 << 20)];
        let mut m = Model::from_config(Config::default());
        // прогоняем модель по данным (только обучение, без кодера — нам нужно состояние)
        for &b in slice {
            m.train_byte_for_diag(b);
        }
        println!("\n--- {name} ({}) ---", slice.len());
        println!("{:<8} {:>12}", "таблица", "занято%");
        for (n, frac) in m.occupancy() {
            println!("{:<8} {:>11.1}%", n, 100.0 * frac);
        }
    }
}
