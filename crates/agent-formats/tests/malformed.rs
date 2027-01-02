//! Malformed input yields `Err`, never a panic: a deterministic mutation loop (truncation,
//! bit flips, extreme values, insertions) over every fixture kind, and a sweep that sets the
//! u16 or u32 at each offset of the structure-dense inputs to an extreme value. A case that
//! takes longer than [`CASE_LIMIT`] fails too.

use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use agent_fixtures::common::Compression;
use agent_formats::acf::{Aca, AcaAnimation, Acf, AcfCharacter};
use agent_formats::acs::Acs;
use agent_formats::agent15::OleAcs;
use agent_formats::lz;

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

/// Longest time one case may take (the fixtures parse in milliseconds); a slower case points
/// at work that grows faster than the input.
const CASE_LIMIT: Duration = Duration::from_secs(2);

/// Runs `parse` on `d`; fails if it panics or takes longer than [`CASE_LIMIT`].
fn check(name: &str, what: &str, d: &[u8], parse: &dyn Fn(&[u8])) {
    let t = Instant::now();
    if catch_unwind(AssertUnwindSafe(|| parse(d))).is_err() {
        panic!("{name}: panic on {what}");
    }
    let took = t.elapsed();
    assert!(took < CASE_LIMIT, "{name}: {what} took {took:?}");
}

/// Sets the little-endian u16 or u32 at each offset in `range` of `data` to 0, 1, 0xFFFF or
/// 0xFFFFFFFF in turn, so that every count, size and offset field there meets those values.
fn sweep(name: &str, data: &[u8], range: Range<usize>, parse: &dyn Fn(&[u8])) {
    const VALUES: [&[u8]; 4] = [&[0, 0], &[1, 0], &[0xFF, 0xFF], &[0xFF; 4]];
    let mut d = data.to_vec();
    for i in range {
        for v in VALUES {
            let n = v.len().min(d.len() - i);
            d[i..i + n].copy_from_slice(&v[..n]);
            check(name, &format!("{v:02x?} at offset {i}"), &d, parse);
            d[i..i + n].copy_from_slice(&data[i..i + n]);
        }
    }
}

/// Runs `parse` on `rounds` mutants of `data` (plus every prefix at a stride) and fails with
/// the mutation that panicked or took too long.
fn fuzz(name: &str, data: &[u8], rounds: usize, parse: &dyn Fn(&[u8])) {
    let run = |what: String, d: &[u8]| check(name, &what, d, parse);
    run("original".into(), data);
    let step = (data.len() / 300).max(1);
    for n in (0..data.len()).step_by(step) {
        run(format!("truncation to {n}"), &data[..n]);
    }
    let mut rng = Rng(data.len() as u64 ^ 0x5EED);
    for round in 0..rounds {
        let mut d = data.to_vec();
        let kind = round % 5;
        for _ in 0..1 + rng.below(4) {
            if d.is_empty() {
                break;
            }
            let i = rng.below(d.len());
            match kind {
                0 => d[i] ^= 1 << rng.below(8),
                1 => d[i] = rng.next() as u8,
                2 => {
                    // an extreme little-endian u32 / u16 at a random spot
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
        run(format!("mutation round {round}"), &d);
    }
}

/// Mutations per fixture; `BENTWIRE_FUZZ_ROUNDS` raises it for longer runs.
fn rounds() -> usize {
    std::env::var("BENTWIRE_FUZZ_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1500)
}

#[test]
fn acs_malformed_never_panics() {
    let mut s = agent_fixtures::acs::sample();
    s.images[4].picture = None; // include a kind-0 record
    let bytes = s.write();
    fuzz("acs", &bytes, rounds(), &|d| {
        let _ = Acs::parse(d);
    });
    // a small character so that mutations hit structure more often than pixels
    s.width = 8;
    s.height = 6;
    for img in &mut s.images {
        if let Some(p) = &mut img.picture {
            *p = agent_fixtures::common::Picture::pattern(5, 4, p.width as u32, s.transparent);
        }
    }
    s.palette.truncate(4);
    let small = s.write();
    fuzz("acs small", &small, rounds() * 3, &|d| {
        let _ = Acs::parse(d);
    });
    sweep("acs small", &small, 0..small.len(), &|d| {
        let _ = Acs::parse(d);
    });
}

#[test]
fn acf_and_aca_malformed_never_panic() {
    for v in agent_formats::acf::VERSIONS {
        let mut s = agent_fixtures::acf::sample(v);
        s.palette.truncate(8);
        let acf = s.write_acf();
        fuzz("acf file", &acf, rounds() / 3, &|d| {
            let _ = Acf::parse(d);
        });
        sweep("acf file", &acf, 0..16, &|d| {
            let _ = Acf::parse(d);
        });
        let body = s.body();
        fuzz("acf body", &body, rounds(), &|d| {
            let _ = AcfCharacter::parse_body(d);
        });
        sweep("acf body", &body, 0..body.len(), &|d| {
            let _ = AcfCharacter::parse_body(d);
        });
        let c = Acf::parse(&acf).unwrap().character;
        for i in 0..s.animations.len() {
            let body = s.aca_body(i);
            fuzz("aca body", &body, rounds(), &|d| {
                let _ = AcaAnimation::parse_body(d, &c);
            });
            sweep("aca body", &body, 0..body.len(), &|d| {
                let _ = AcaAnimation::parse_body(d, &c);
            });
            s.animations[i].compression = Compression::Raw;
            fuzz("aca raw file", &s.write_aca(i), rounds() / 3, &|d| {
                let _ = Aca::parse(d, &c);
            });
            s.animations[i].compression = Compression::Lz;
            let file = s.write_aca(i);
            fuzz("aca compressed file", &file, rounds() / 3, &|d| {
                let _ = Aca::parse(d, &c);
            });
            sweep("aca compressed file", &file, 0..20, &|d| {
                let _ = Aca::parse(d, &c);
            });
        }
    }
}

#[test]
fn ole_malformed_never_panics() {
    for v in [0x1_001F, 0x1_001E, 0x1_001C] {
        let bytes = agent_fixtures::agent15::write_ole(&agent_fixtures::agent15::sample(v));
        fuzz("ole", &bytes, rounds(), &|d| {
            let _ = OleAcs::parse(d);
        });
        // mutations restricted to the header and directory sectors, where the container
        // structure lives
        let mut rng = Rng(v as u64);
        let dir_start = u32::from_le_bytes(bytes[0x30..0x34].try_into().unwrap()) as usize;
        let ranges = [
            0..512,
            (dir_start + 1) * 512..(dir_start + 2) * 512,
            bytes.len() - 512..bytes.len(),
        ];
        if v == 0x1_001F {
            // header fields, start of the FAT, each directory entry's fields after its name
            let (dir, fat) = (ranges[1].start, ranges[2].start);
            let mut fields = vec![0..0x50, fat..fat + 64];
            fields.extend((0..4).map(|k| dir + 128 * k + 64..dir + 128 * (k + 1)));
            for r in fields {
                sweep("ole", &bytes, r, &|d| {
                    let _ = OleAcs::parse(d);
                });
            }
        }
        for round in 0..rounds() {
            let mut d = bytes.clone();
            let r = &ranges[round % ranges.len()];
            for _ in 0..1 + rng.below(3) {
                let i = r.start + rng.below(r.end - r.start);
                d[i] = if round % 2 == 0 {
                    rng.next() as u8
                } else {
                    0xFF
                };
            }
            check(
                &format!("ole {v:#x}"),
                &format!("structured round {round}"),
                &d,
                &|d| {
                    let _ = OleAcs::parse(d);
                },
            );
        }
    }
}

#[test]
fn lz_malformed_never_panics() {
    let data: Vec<u8> = (0..3000u32).map(|i| (i * i % 7) as u8).collect();
    let z = agent_fixtures::common::lz_compress(&data, true);
    assert_eq!(lz::decompress_exact(&z, data.len()).unwrap(), data);
    fuzz("lz", &z, rounds() * 2, &|d| {
        let _ = lz::decompress(d, 4000);
        let _ = lz::decompress(d, 0);
    });
}

/// A-FMT-1: list entries that all point at the same large block cannot multiply memory.
/// 40,000 audio entries each covering the whole file would copy more than 1 GiB.
#[test]
fn aliased_entries_hit_the_total_budget() {
    let mut d = agent_fixtures::acs::sample().write();
    let len = d.len() as u32;
    let n = (agent_formats::common::MAX_TOTAL / len as usize + 1) as u32;
    let list = d.len() as u32;
    d.extend_from_slice(&n.to_le_bytes());
    for _ in 0..n {
        for v in [0, len, 0] {
            d.extend_from_slice(&v.to_le_bytes());
        }
    }
    let size = d.len() as u32 - list;
    d[0x1C..0x20].copy_from_slice(&list.to_le_bytes());
    d[0x20..0x24].copy_from_slice(&size.to_le_bytes());
    let e = Acs::parse(&d).unwrap_err();
    assert!(e.to_string().contains("in total"), "{e}");
}

/// Looking up the animation streams of an Agent 1.5 file takes time linear in the number of
/// table entries and streams: 65,535 entries against 40,000 streams, names of equal length.
#[test]
fn ole_stream_lookup_time() {
    let mut s = agent_fixtures::agent15::sample(0x1_001F);
    let mut a = s.animations[0].clone();
    (a.sounds, a.images, a.frames) = (Vec::new(), Vec::new(), Vec::new());
    a.file_name = "stream-missing".into();
    s.animations = vec![a; 65_535];
    let mut streams = vec![(
        "char.acf".to_string(),
        agent_fixtures::agent15::char_acf(&s),
    )];
    streams.extend((0..40_000).map(|i| (format!("stream-{i:07}"), Vec::new())));
    let d = agent_fixtures::agent15::compound_file(&streams, [0; 16]);
    let t = std::time::Instant::now();
    let o = OleAcs::parse(&d).unwrap();
    let took = t.elapsed();
    assert_eq!(o.animations.len(), 65_535);
    assert!(took.as_secs_f64() < 5.0, "took {took:?}");
    eprintln!("ole_stream_lookup_time: {took:?}");
}
