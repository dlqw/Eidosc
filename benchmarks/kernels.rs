#[unsafe(no_mangle)]
pub extern "C" fn ed_repeatTwice(n: i32, mut seed: u32) -> u32 {
    let add = |x: u32| x.wrapping_add(1);
    for _ in 0..n {
        seed = add(add(seed))
            .wrapping_mul(1664525)
            .wrapping_add(1013904223);
    }
    seed
}

#[unsafe(no_mangle)]
pub extern "C" fn ed_readings(n: i32, seed: u32) -> u32 {
    let mut xs: Vec<u32> = (0..n as u32).collect();
    for x in &mut xs {
        *x = x.wrapping_add(seed);
    }
    xs.into_iter().fold(0, u32::wrapping_add)
}
unsafe extern "C" {
    fn bench_main() -> i32;
}
fn main() {
    // SAFETY: the separately compiled C driver takes no parameters.
    std::process::exit(unsafe { bench_main() })
}

#[unsafe(no_mangle)]
pub extern "C" fn ed_repeatLocal(n: i32, mut seed: u32) -> u32 {
    for i in (1..=n as u32).rev() {
        let step = |a: u32, b: u32| a.wrapping_mul(b).wrapping_add(i);
        let update = |b| step(seed, b);
        seed = update(seed).wrapping_add(update(3));
    }
    seed
}

#[unsafe(no_mangle)]
pub extern "C" fn ed_readingsDirect(n: i32, seed: u32) -> u32 {
    (0..n as u32).fold(0, |acc: u32, i| acc.wrapping_add(i.wrapping_add(seed)))
}

#[unsafe(no_mangle)]
pub extern "C" fn ed_rangeChecksum(n: i32, seed: u32) -> u32 {
    (0..n as u32).fold(seed, |acc, i| acc.wrapping_mul(31).wrapping_add(i))
}
