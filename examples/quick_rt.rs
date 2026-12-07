fn main() {
    for f in ["text.txt", "source.rs", "data.json", "app.log", "text4m.txt"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        for cut in [1000usize, 5000, data.len()] {
            if cut > data.len() { continue; }
            let d = &data[..cut];
            let (enc, prim) = cmix_lite::bwt::encode(d);
            match cmix_lite::bwt::decode(&enc, prim) {
                Ok(back) => println!("{f} {cut}: {}", if back == d { "ok" } else { "MISMATCH" }),
                Err(e) => println!("{f} {cut}: ошибка {e:?}"),
            }
        }
    }
}
