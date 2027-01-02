//! Malformed ACT input yields `Err`, never a panic (act-format 4): deterministic mutations
//! (truncation, bit flips, extreme values, insertions, deletions) of every ACT fixture, and a
//! sweep that sets the u16 or u32 at each offset to an extreme value. A case that takes longer
//! than [`CASE_LIMIT`] fails too. `BENTWIRE_FUZZ_ROUNDS` raises the number of mutants per
//! fixture (default 1500).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use agent_fixtures::act::{PayloadSpec, bitmap_actor, bob_actor, wmf_actor};
use agent_formats::act;

/// splitmix64
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn mutate(rng: &mut Rng, data: &[u8], kind: usize) -> Vec<u8> {
    let mut d = data.to_vec();
    for _ in 0..1 + rng.below(4) {
        if d.is_empty() {
            break;
        }
        let i = rng.below(d.len());
        match kind % 5 {
            0 => d[i] ^= 1 << rng.below(8),
            1 => d[i] = rng.next() as u8,
            2 => {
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
                let ins: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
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

fn rounds() -> usize {
    std::env::var("BENTWIRE_FUZZ_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1500)
}

/// Longest time one case may take (the fixtures parse in milliseconds).
const CASE_LIMIT: Duration = Duration::from_secs(2);

/// Runs `f`; fails if it panics or takes longer than [`CASE_LIMIT`].
fn timed(what: &str, f: impl FnOnce()) {
    let t = Instant::now();
    if catch_unwind(AssertUnwindSafe(f)).is_err() {
        panic!("panic on {what}");
    }
    let took = t.elapsed();
    assert!(took < CASE_LIMIT, "{what} took {took:?}");
}

fn fuzz(name: &str, data: &[u8]) {
    let run = |what: String, d: &[u8]| {
        let t = Instant::now();
        if catch_unwind(AssertUnwindSafe(|| {
            let _ = act::parse(d);
        }))
        .is_err()
        {
            panic!("{name}: panic on {what}");
        }
        let took = t.elapsed();
        assert!(took < CASE_LIMIT, "{name}: {what} took {took:?}");
    };
    run("original".into(), data);
    for n in (0..data.len()).step_by((data.len() / 300).max(1)) {
        run(format!("truncation to {n}"), &data[..n]);
    }
    // every offset set to a little-endian u16 0, 1, 0xFFFF or u32 0xFFFFFFFF
    let mut d = data.to_vec();
    for i in 0..data.len() {
        for v in [&[0u8, 0][..], &[1, 0], &[0xFF, 0xFF], &[0xFF; 4]] {
            let n = v.len().min(d.len() - i);
            d[i..i + n].copy_from_slice(&v[..n]);
            run(format!("{v:02x?} at offset {i}"), &d);
            d[i..i + n].copy_from_slice(&data[i..i + n]);
        }
    }
    let mut rng = Rng(data.len() as u64 ^ 0xAC7);
    let mut errs = 0;
    for round in 0..rounds() {
        let d = mutate(&mut rng, data, round);
        run(format!("mutation round {round}"), &d);
        errs += usize::from(act::parse(&d).is_err());
    }
    assert!(errs > 0, "{name}: no mutant was rejected");
}

#[test]
fn act_malformed_bitmap_actor_never_panics() {
    fuzz("bitmap actor", &bitmap_actor().to_bytes());
}

#[test]
fn act_malformed_wmf_actor_never_panics() {
    fuzz("wmf actor", &wmf_actor().to_bytes());
}

#[test]
fn act_malformed_bob_actor_never_panics() {
    fuzz("bob actor", &bob_actor().to_bytes());
}

#[test]
fn act_malformed_lz_streams_never_panic() {
    let data: Vec<u8> = (0..5000u32).map(|i| (i * i / 7) as u8).collect();
    let c = agent_fixtures::common::lz_compress(&data, true);
    let mut rng = Rng(7);
    for round in 0..rounds() {
        let d = mutate(&mut rng, &c, round);
        let size = [data.len(), 0, 1 << 20, usize::MAX][round % 4];
        timed(&format!("lz round {round}"), || {
            let _ = act::lz::decompress(&d, size);
        });
    }
}

#[test]
fn act_malformed_mso97_palette_never_panics() {
    // a PE-shaped buffer mutated; must fail cleanly (no Microsoft data involved)
    let mut pe = vec![0u8; 0x400];
    pe[..2].copy_from_slice(b"MZ");
    pe[0x3C] = 0x80;
    pe[0x80..0x84].copy_from_slice(b"PE\0\0");
    pe[0x86] = 1;
    pe[0x94] = 0xE0;
    pe[0x98..0x9A].copy_from_slice(&0x10Bu16.to_le_bytes());
    let mut rng = Rng(9);
    for round in 0..rounds() {
        let d = mutate(&mut rng, &pe, round);
        timed(&format!("palette round {round}"), || {
            let _ = act::office_palette_from_mso97(&d);
        });
    }
}

/// A bitmap larger than the image limit is rejected before its pixels are decoded, even when
/// its RLE data could expand to that size.
#[test]
fn act_bitmap_size_limit() {
    let mut plain = Vec::new();
    for v in [4000u32, 6000, 1] {
        plain.extend_from_slice(&v.to_le_bytes());
    }
    plain.resize(plain.len() + 200_000, 0);
    let mut blob = b"DCIK".to_vec();
    blob.extend_from_slice(&(plain.len() as u32).to_le_bytes());
    blob.extend_from_slice(&agent_fixtures::common::lz_compress(&plain, true));
    let mut a = bitmap_actor();
    a.payloads.push(PayloadSpec::Wmf(blob)); // written verbatim
    let e = act::parse(&a.to_bytes()).unwrap_err().to_string();
    assert!(e.contains("too large"), "{e}");
}

/// Reading a sound's `fmt ` fields takes time linear in its size, however many `fmt ` chunks
/// it has: 131,072 empty ones in 1 MiB.
#[test]
fn act_sound_chunk_scan_time() {
    let mut w = b"RIFF\0\0\0\0WAVE".to_vec();
    while w.len() < 1 << 20 {
        w.extend_from_slice(b"fmt \0\0\0\0");
    }
    w.extend_from_slice(b"fmt \x10\0\0\0");
    for v in [1u16, 1, 11025, 0, 11025, 0, 1, 8] {
        w.extend_from_slice(&v.to_le_bytes());
    }
    let n = w.len() as u32 - 8;
    w[4..8].copy_from_slice(&n.to_le_bytes());
    let mut a = bitmap_actor();
    a.sounds = vec![w.clone(); 2];
    let d = a.to_bytes();
    let t = std::time::Instant::now();
    let f = act::parse(&d).unwrap();
    let took = t.elapsed();
    assert_eq!(f.sounds[1].bytes, w);
    assert_eq!(f.sounds[1].sample_rate, 11025);
    assert!(took.as_secs_f64() < 2.0, "took {took:?}");
}

/// A section whose raw data offset plus the palette's offset in it passes 4 GiB is an error.
#[test]
fn act_mso97_section_offset_range() {
    let mut pe = vec![0u8; 0x400];
    pe[..2].copy_from_slice(b"MZ");
    pe[0x3C] = 0x80;
    pe[0x80..0x84].copy_from_slice(b"PE\0\0");
    pe[0x86] = 1; // one section
    pe[0x94] = 0xE0; // optional header size
    pe[0x98..0x9A].copy_from_slice(&0x10Bu16.to_le_bytes());
    pe[0xB4..0xB8].copy_from_slice(&0x3000_0000u32.to_le_bytes()); // image base
    let sec = 0x98 + 0xE0;
    for (o, v) in [(8, 0x0100_0000u32), (12, 0x009D_0000), (20, 0xFFFF_FFFF)] {
        pe[sec + o..sec + o + 4].copy_from_slice(&v.to_le_bytes());
    }
    assert!(act::office_palette_from_mso97(&pe).is_err());
}

/// Checking the transition table takes time linear in its size: 150,000 transitions against
/// 45,000 animation groups.
#[test]
fn act_transition_check_time() {
    let mut a = bitmap_actor();
    a.animations
        .extend((20_000..65_000).map(|id| (id, Vec::new())));
    a.transitions = vec![(4, 5, 64_999); 150_000];
    let d = a.to_bytes();
    let t = std::time::Instant::now();
    let f = act::parse(&d).unwrap();
    let took = t.elapsed();
    assert_eq!(f.transitions.len(), 150_000);
    assert!(took.as_secs_f64() < 2.0, "took {took:?}");
}

/// A bitmap of width 0 and a huge height is rejected rather than walked row by row.
#[test]
fn act_bitmap_height_limit() {
    let mut plain = Vec::new();
    for v in [0u32, u32::MAX, 2] {
        plain.extend_from_slice(&v.to_le_bytes());
    }
    let mut blob = b"DCIK".to_vec();
    blob.extend_from_slice(&(plain.len() as u32).to_le_bytes());
    blob.extend_from_slice(&agent_fixtures::common::lz_compress(&plain, true));
    let mut a = bitmap_actor();
    a.payloads.push(PayloadSpec::Wmf(blob)); // written verbatim
    let d = a.to_bytes();
    let t = std::time::Instant::now();
    let r = act::parse(&d);
    let took = t.elapsed();
    let e = r.unwrap_err().to_string();
    assert!(e.contains("too large"), "{e}");
    assert!(took.as_secs_f64() < 2.0, "took {took:?}");
}

/// The fields of a bitmap image record (inside LZ output, where the byte sweep cannot reach
/// them) set to extreme values: each case is an error or a bitmap, within the time limit.
#[test]
fn act_image_header_extremes() {
    for field in 0..3 {
        for v in [0, 1, 0xFFFF, u32::MAX] {
            for flags in [1u32, 2] {
                let mut head = [6, 5, flags];
                head[field] = v;
                let mut plain: Vec<u8> = head.iter().flat_map(|x| x.to_le_bytes()).collect();
                plain.extend((0..40u8).map(|i| 0x81 + i % 3));
                let mut blob = b"DCIK".to_vec();
                blob.extend_from_slice(&(plain.len() as u32).to_le_bytes());
                blob.extend_from_slice(&agent_fixtures::common::lz_compress(&plain, true));
                let mut a = bitmap_actor();
                a.payloads.push(PayloadSpec::Wmf(blob)); // written verbatim
                let d = a.to_bytes();
                timed(
                    &format!("image field {field} = {v:#x}, flags {flags}"),
                    || {
                        let _ = act::parse(&d);
                    },
                );
            }
        }
    }
}
