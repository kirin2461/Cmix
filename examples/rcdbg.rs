use cmix_lite::rc::{Decoder, Encoder, PSCALE};

fn main() {
    for nbits in [1usize, 2, 3, 5, 8, 16, 40, 400] {
        for seed in 0..20u64 {
            let bits: Vec<u8> = (0..nbits).map(|i| (((i as u64 * 7 + seed * 13) % 3) == 0) as u8).collect();
            let probs: Vec<i32> = (0..nbits).map(|i| if bits[i] == 1 { PSCALE * 2 / 3 } else { PSCALE / 3 }).collect();
            let mut e = Encoder::new();
            for i in 0..nbits { e.encode(probs[i], bits[i]); }
            let data = e.finish();
            let mut d = Decoder::new(&data);
            for i in 0..nbits {
                let got = d.decode(probs[i]);
                if got != bits[i] {
                    println!("MISMATCH nbits={nbits} seed={seed} bit#{i} expected {} got {} enc={:02x?}", bits[i], got, data);
                    return;
                }
            }
        }
    }
    println!("all ok");
}
