//! Из чего состоит время пробы: по шагам, cfg по умолчанию.
use cmix_lite::{bwt, cm, preprocess};
use cmix_lite::config::Config;
use std::time::Instant;
fn main() {
    let cfg = Config::default();
    let data = std::fs::read("tests/corpus/app.log").unwrap();
    let h = &data[..128 << 10];
    let t = Instant::now(); let raw = cm::compress(h, cfg); let t_raw = t.elapsed();
    let t = Instant::now(); let b = bwt::encode_blocks(h); let t_bwt = t.elapsed();
    let c_mtf = bwt::rle2_encode(&bwt::mtf_encode(&b));
    let c_pl = bwt::rle2_encode(&b);
    let t = Instant::now(); let _ = cm::compress(&c_mtf, cfg); let t_m1 = t.elapsed();
    let t = Instant::now(); let _ = cm::compress(&c_pl, cfg); let t_m2 = t.elapsed();
    let t = Instant::now(); let model = preprocess::learn(h); let t_learn = t.elapsed();
    let t = Instant::now(); let coded = preprocess::encode(&model, h); let t_bpe_enc = t.elapsed();
    let t = Instant::now(); let tc = cm::compress(&preprocess::serialize(&model), cfg); let t_tab = t.elapsed();
    let t = Instant::now(); let bc = cm::compress(&coded, cfg); let t_bpe_cm = t.elapsed();
    // BPE на 32 КиБ голове
    let h32 = &data[..32 << 10];
    let t = Instant::now();
    let m32 = preprocess::learn(h32);
    let _ = cm::compress(&preprocess::serialize(&m32), cfg);
    let _ = cm::compress(&preprocess::encode(&m32, h32), cfg);
    let t_bpe32 = t.elapsed();
    println!("raw 128К          {:6.1} мс", t_raw.as_secs_f64()*1e3);
    println!("BWT+цепь (SA-IS)  {:6.1} мс", t_bwt.as_secs_f64()*1e3);
    println!("модель цепь+MTF   {:6.1} мс", t_m1.as_secs_f64()*1e3);
    println!("модель цепь       {:6.1} мс", t_m2.as_secs_f64()*1e3);
    println!("BPE learn         {:6.1} мс (правил {})", t_learn.as_secs_f64()*1e3, model.rules.len());
    println!("BPE encode        {:6.1} мс", t_bpe_enc.as_secs_f64()*1e3);
    println!("BPE модель табл.  {:6.1} мс", t_tab.as_secs_f64()*1e3);
    println!("BPE модель данные {:6.1} мс", t_bpe_cm.as_secs_f64()*1e3);
    println!("--- итого BPE 128К {:6.1} мс; BPE 32К {:6.1} мс", (t_learn+t_bpe_enc+t_tab+t_bpe_cm).as_secs_f64()*1e3, t_bpe32.as_secs_f64()*1e3);
    println!("raw {} Б, mtf {} Б", raw.len(), tc.len()+bc.len());
    let _ = (c_mtf, c_pl);
}
