//! Deterministic mutation fuzzing for loader tests: truncations, bit flips, random bytes,
//! extreme values, insertions and deletions of a valid input. A panic fails the test with the
//! mutation that caused it; memory and time blow-ups show as an OOM kill under a memory cap
//! and as the slowest case, which [`fuzz`] returns.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

/// splitmix64
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

/// Mutations per input: `default`, or `BENTWIRE_FUZZ_ROUNDS` for longer runs.
pub fn rounds(default: usize) -> usize {
    std::env::var("BENTWIRE_FUZZ_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// One mutant of `data`, the `round`-th of its kind.
pub fn mutate(data: &[u8], round: usize, rng: &mut Rng) -> Vec<u8> {
    let mut d = data.to_vec();
    let kind = round % 5;
    for _ in 0..1 + rng.below(4) {
        if d.is_empty() {
            break;
        }
        let i = rng.below(d.len());
        match kind {
            0 => d[i] ^= 1 << rng.below(8),
            1 => d[i] = rng.next_u64() as u8,
            2 => {
                // An extreme u32 or u16 (either byte order) at a random spot.
                let v: [u8; 4] =
                    [[0xFF; 4], [0; 4], [0xFF, 0xFF, 0, 0], [0, 0, 0, 0x80]][rng.below(4)];
                for (k, b) in v.iter().enumerate() {
                    if i + k < d.len() {
                        d[i + k] = *b;
                    }
                }
            }
            3 => {
                let n = 1 + rng.below(8);
                let ins: Vec<u8> = (0..n).map(|_| rng.next_u64() as u8).collect();
                d.splice(i..i, ins);
            }
            _ => {
                let n = rng.below(16).min(d.len() - i);
                d.drain(i..i + n);
            }
        }
    }
    d
}

/// Runs `load` on `data`, every prefix at a stride and `rounds` mutants; panics naming the
/// case that panicked. Returns the number of cases and the slowest one.
pub fn fuzz(name: &str, data: &[u8], rounds: usize, load: &dyn Fn(&[u8])) -> (usize, Duration) {
    let mut slowest = Duration::ZERO;
    let mut cases = 0;
    let mut run = |what: &dyn Fn() -> String, d: &[u8]| {
        let t = Instant::now();
        if catch_unwind(AssertUnwindSafe(|| load(d))).is_err() {
            panic!("{name}: panic on {}", what());
        }
        slowest = slowest.max(t.elapsed());
        cases += 1;
    };
    run(&|| "the original".into(), data);
    let step = (data.len() / 300).max(1);
    for n in (0..data.len()).step_by(step) {
        run(&|| format!("truncation to {n}"), &data[..n]);
    }
    let mut rng = Rng(data.len() as u64 ^ 0x5EED);
    for round in 0..rounds {
        let d = mutate(data, round, &mut rng);
        run(&|| format!("mutation round {round}"), &d);
    }
    eprintln!("{name}: {cases} cases, slowest {slowest:?}");
    (cases, slowest)
}
