//! M2 (water-filling / меньшие таблицы) — перепроверка после замера заполнения.
//!
//! PHYSICS §5.3: на малых файлах занято 4…16% слотов, то есть модель держит
//! состояние, которое не используется («ностальгия» Стилла). Теория предсказывает,
//! что уменьшение таблиц должно помогать именно на МАЛЫХ файлах.
//! Ранее M2 был отклонён как шум — но замер шёл на corpus целиком, где крупные
//! файлы доминируют. Здесь смотрим каждый файл отдельно по mem_delta.
use cmix_lite::cm::compress;
use cmix_lite::config::Config;

fn main() {
    let names = ["text.txt", "source.rs", "data.json", "app.log", "source.py", "text1m.txt"];
    println!("{:<12} {:>8} {:>8} {:>8} {:>8} {:>8}", "файл", "delta=0", "1", "2", "3", "4");
    for n in names {
        let data = std::fs::read(format!("tests/corpus/{n}")).expect("корпус");
        let mut row = Vec::new();
        for d in 0..5u8 {
            let cfg = Config::new(d, 192).expect("cfg");
            row.push(compress(&data, cfg).len());
        }
        let best = *row.iter().min().unwrap_or(&0);
        let marks: Vec<String> = row
            .iter()
            .map(|&v| if v == best { format!("{v}*") } else { format!("{v}") })
            .collect();
        println!("{:<12} {:>8} {:>8} {:>8} {:>8} {:>8}   ({} Б)", n,
                 marks[0], marks[1], marks[2], marks[3], marks[4], data.len());
    }
}
