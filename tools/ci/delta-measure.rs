// FastCDC-like chunking (gear hash, normalized), sizes min/avg/max.
// Usage: cdc <avg_kib> <old> <new>  -> prints reuse stats.
use std::collections::HashMap;
use std::io::Read;

fn gear() -> [u64; 256] {
    let mut t = [0u64; 256];
    let mut x: u64 = 0x9E3779B97F4A7C15;
    for v in t.iter_mut() {
        x ^= x << 13; x ^= x >> 7; x ^= x << 17;
        *v = x;
    }
    t
}

fn chunks(data: &[u8], avg: usize, g: &[u64; 256]) -> Vec<(usize, usize)> {
    let min = avg / 4; let max = avg * 4;
    let bits = avg.trailing_zeros();
    let mask_s: u64 = ((1u64 << (bits + 2)) - 1) << (64 - bits - 2); // harder before avg
    let mask_l: u64 = ((1u64 << (bits - 2)) - 1) << (64 - bits + 2); // easier after avg
    let mut out = Vec::new();
    let mut start = 0;
    while start < data.len() {
        let rem = data.len() - start;
        if rem <= min { out.push((start, rem)); break; }
        let end = rem.min(max);
        let mut h: u64 = 0; let mut i = min; let mut cut = end;
        while i < end {
            h = (h << 1).wrapping_add(g[data[start + i] as usize]);
            let m = if i < avg { mask_s } else { mask_l };
            if h & m == 0 { cut = i + 1; break; }
            i += 1;
        }
        out.push((start, cut)); start += cut;
    }
    out
}

fn h64(b: &[u8]) -> u128 { // fast non-crypto fingerprint (two FNV variants)
    let mut a: u64 = 0xcbf29ce484222325; let mut c: u64 = 0x84222325cbf29ce4;
    for &x in b { a = (a ^ x as u64).wrapping_mul(0x100000001b3); c = (c ^ x as u64).wrapping_mul(0x100000001b5).rotate_left(5); }
    ((a as u128) << 64) | c as u128
}

fn read(p: &str) -> Vec<u8> { let mut v = Vec::new(); std::fs::File::open(p).unwrap().read_to_end(&mut v).unwrap(); v }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let avg: usize = a[1].parse::<usize>().unwrap() * 1024;
    let g = gear();
    let old = read(&a[2]);
    let mut have: HashMap<u128, ()> = HashMap::new();
    for (s, l) in chunks(&old, avg, &g) { have.insert(h64(&old[s..s + l]), ()); }
    drop(old);
    let new = read(&a[3]);
    let cs = chunks(&new, avg, &g);
    let (mut reused, mut miss, mut nmiss) = (0usize, 0usize, 0usize);
    let mut missing = Vec::new();
    for (s, l) in &cs {
        if have.contains_key(&h64(&new[*s..*s + *l])) { reused += l } else { miss += l; nmiss += 1; missing.extend_from_slice(&new[*s..*s + *l]); }
    }
    std::fs::write("missing.bin", &missing).unwrap();
    println!("avg={}KiB chunks={} new_size={} reused={} ({:.1}%) missing={} MiB in {} chunks",
        a[1], cs.len(), new.len(), reused, 100.0 * reused as f64 / new.len() as f64, miss >> 20, nmiss);
}
