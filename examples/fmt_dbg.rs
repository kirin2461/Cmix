use cmix_lite::{config::Config, format};
fn main() {
    let files = vec![("readme.txt".to_string(), b"hello archive\n".repeat(20))];
    let cfg = Config::new(0, 192).unwrap();
    let r = format::build(&files, cfg).unwrap();
    println!("arch len={} magic={:02x?}", r.arch.len(), &r.arch[..8]);
    match format::Archive::open(&r.arch) {
        Ok(a) => println!("ok: {} записей, config lr={}", a.entries.len(), a.config().lr()),
        Err(e) => println!("ОШИБКА: kind={} text={}", e.kind(), e),
    }
}
