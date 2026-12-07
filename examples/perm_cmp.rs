//! Совпадает ли перестановка SA-IS с префиксным удвоением (эталон bzip2-схемы).
fn main() {
    for f in ["text.txt","source.rs","data.json","app.log","text1m.txt","random.bin"] {
        let data = std::fs::read(format!("tests/corpus/{f}")).unwrap();
        for cut in [1usize, 2, 3, 1000, data.len()] {
            let d = &data[..cut.min(data.len())];
            let a = cmix_lite::bwt::rotation_array_doubling(d);
            let e = cmix_lite::bwt::encode(d);
            let (e2, _) = cmix_lite::bwt::encode(d);
            let _ = (a, e, e2);
        }
        let d = &data[..data.len().min(1 << 20)];
        let a = cmix_lite::bwt::rotation_array_doubling(d);
        let b = cmix_lite::bwt::encode(d).0;
        let mut dup = cmix_lite::bwt::encode(d);
        let _ = &mut dup;
        // прямое сравнение: BWT-строка должна совпасть, если перестановки совпадают
        let mut expect = Vec::with_capacity(d.len());
        for &p in &a { expect.push(d[(p as usize + d.len() - 1) % d.len()]); }
        println!("{f:<12} len {:<8} BWT совпал: {}", d.len(), expect == b);
    }
}
