//! Whole-converter mutation fuzzing: synthetic ACS, ACF + ACA, Agent 1.5 OLE and ACT sources
//! (and an MS ADPCM and a PCM sound inside an ACS) are mutated and converted on the path of
//! `bentwire convert`, into memory. A panic fails, and so does a case slower than 2 s. A
//! targeted pass sets every aligned u16 and u32 of the first bytes to 0, 1, 0xFFFF and
//! 0xFFFFFFFF. Run it under a memory cap so that allocation blow-ups show, for example
//! `systemd-run --user --scope -p MemoryMax=2G -p MemorySwapMax=0 cargo test ...`.
//! `BENTWIRE_FUZZ_ROUNDS` (default 40) raises the mutations per input and widens the targeted
//! pass to that many bytes.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agent_fixtures::common::Compression;
use agent_fixtures::fuzz::{Rng, mutate, rounds};
use bentwire_convert::{ConvertOptions, convert_to_package_with};

const SLOWEST: Duration = Duration::from_secs(2);

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("bentwire-cfuzz-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Write `data` to `path`, convert `src` and write the package into memory.
fn convert(path: &Path, data: &[u8], src: &Path, opts: &ConvertOptions) {
    std::fs::write(path, data).unwrap();
    if let Ok(pkg) = convert_to_package_with(src, opts) {
        let _ = pkg.to_bwc();
    }
}

/// Converts the original, `rounds(40)` truncations (at a stride) and mutants of `data`, and
/// every aligned u16 (u32) of the first `rounds(40)` bytes set to each extreme value in turn.
/// A panic names its case, and so does a case slower than [`SLOWEST`] twice in a row (once
/// may be a busy machine).
fn run(name: &str, data: &[u8], load: &dyn Fn(&[u8])) {
    let n = rounds(40);
    let mut cases = 0;
    let mut check = |what: &dyn Fn() -> String, d: &[u8]| {
        cases += 1;
        for _ in 0..2 {
            let t = Instant::now();
            if catch_unwind(AssertUnwindSafe(|| load(d))).is_err() {
                panic!("{name}: panic on {}", what());
            }
            if t.elapsed() < SLOWEST {
                return;
            }
        }
        panic!("{name}: {} took longer than {SLOWEST:?}", what());
    };
    check(&|| "the original".into(), data);
    for k in (0..data.len()).step_by((data.len() / n).max(1)) {
        check(&|| format!("truncation to {k}"), &data[..k]);
    }
    let mut rng = Rng(data.len() as u64 ^ 0x5EED);
    for round in 0..n {
        let d = mutate(data, round, &mut rng);
        check(&|| format!("mutation round {round}"), &d);
    }
    let end = data.len().min(n);
    for (width, values) in [
        (2, &[0u32, 1, 0xFFFF][..]),
        (4, &[0, 1, 0xFFFF, 0xFFFF_FFFF]),
    ] {
        for at in (0..end.saturating_sub(width - 1)).step_by(width) {
            for &v in values {
                let mut d = data.to_vec();
                d[at..at + width].copy_from_slice(&v.to_le_bytes()[..width]);
                check(&|| format!("{v:#x} at {at}"), &d);
            }
        }
    }
    eprintln!("{name}: {cases} cases");
}

fn acs() -> agent_fixtures::acs::Acs {
    let mut f = agent_fixtures::acs::sample();
    for a in &mut f.animations {
        let n = a.frames.len();
        for fr in &mut a.frames {
            fr.branches.retain(|&(t, p)| (t as usize) < n && p > 0);
            if fr.branches.iter().map(|b| b.1 as u32).sum::<u32>() > 100 {
                fr.branches.clear();
            }
            if fr.exit >= n as i16 || fr.exit < -2 {
                fr.exit = -2;
            }
        }
    }
    for i in &mut f.images {
        (i.pixels, i.region) = (Compression::Raw, Compression::Raw);
    }
    f
}

fn web(version: u32) -> agent_fixtures::acf::Acf {
    let mut f = agent_fixtures::acf::sample(version);
    for a in &mut f.animations {
        a.compression = Compression::Raw;
        for fr in &mut a.frames {
            fr.offset = (0, 0);
        }
    }
    f
}

#[test]
fn acs_conversion_fuzz() {
    let d = tmp("acs");
    let p = d.join("a.acs");
    let opts = ConvertOptions::default();
    run("acs", &acs().write(), &|b| convert(&p, b, &p, &opts));
}

/// MS ADPCM, mono, 64-byte blocks (116 samples), the standard coefficients, three blocks.
fn adpcm_wav() -> Vec<u8> {
    let coefs: [(i16, i16); 7] = [
        (256, 0),
        (512, -256),
        (0, 0),
        (192, 64),
        (240, 0),
        (460, -208),
        (392, -232),
    ];
    let mut fmt = Vec::new();
    for v in [2u16, 1] {
        fmt.extend_from_slice(&v.to_le_bytes());
    }
    fmt.extend_from_slice(&11025u32.to_le_bytes());
    fmt.extend_from_slice(&5644u32.to_le_bytes());
    for v in [64u16, 4, 32, 116, 7] {
        fmt.extend_from_slice(&v.to_le_bytes());
    }
    for (a, b) in coefs {
        fmt.extend_from_slice(&a.to_le_bytes());
        fmt.extend_from_slice(&b.to_le_bytes());
    }
    let mut data = Vec::new();
    for blk in 0..3u8 {
        data.push(blk * 2); // predictor
        data.extend_from_slice(&[16, 0, 0x10, 0x01, 0x20, 0x02]); // delta, sample 1, sample 2
        data.extend((0..57u8).map(|i| i.wrapping_mul(37).wrapping_add(blk)));
    }
    let mut w = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    w.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
    w.extend_from_slice(&fmt);
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(data.len() as u32).to_le_bytes());
    w.extend_from_slice(&data);
    let n = w.len() as u32 - 8;
    w[4..8].copy_from_slice(&n.to_le_bytes());
    w
}

#[test]
fn source_sound_conversion_fuzz() {
    let d = tmp("snd");
    let p = d.join("a.acs");
    let opts = ConvertOptions::default();
    let mut f = acs();
    f.sounds.truncate(1);
    for (name, wav) in [
        ("adpcm sound", adpcm_wav()),
        (
            "pcm sound",
            agent_fixtures::common::wav_pcm(11025, 1, 16, 200, 3),
        ),
    ] {
        f.sounds[0] = wav.clone();
        std::fs::write(&p, f.write()).unwrap();
        assert!(convert_to_package_with(&p, &opts).is_ok(), "{name}");
        run(name, &wav, &|b| {
            let mut g = f.clone();
            g.sounds[0] = b.to_vec();
            convert(&p, &g.write(), &p, &opts);
        });
    }
}

/// The ACF and its first animation file (the others are alike).
fn web_fuzz(version: u32) {
    let d = tmp(&format!("web{version:x}"));
    let f = web(version);
    let acf = d.join("a.acf");
    for i in 0..f.animations.len() {
        std::fs::write(d.join(&f.animations[i].file_name), f.write_aca(i)).unwrap();
    }
    let opts = ConvertOptions::default();
    run(&format!("{version:x}.acf"), &f.write_acf(), &|b| {
        convert(&acf, b, &acf, &opts)
    });
    std::fs::write(&acf, f.write_acf()).unwrap();
    let aca = d.join(&f.animations[0].file_name);
    run(&format!("{version:x} animation"), &f.write_aca(0), &|b| {
        convert(&aca, b, &acf, &opts)
    });
}

#[test]
fn web_conversion_fuzz() {
    web_fuzz(0x2_0001);
}

#[test]
fn web15_conversion_fuzz() {
    web_fuzz(0x1_001F);
}

#[test]
fn agent15_conversion_fuzz() {
    let d = tmp("ole");
    let p = d.join("a.acs");
    let opts = ConvertOptions::default();
    let data = agent_fixtures::agent15::write_ole(&web(0x1_001F));
    run("ole", &data, &|b| convert(&p, b, &p, &opts));
}

#[test]
fn act_conversion_fuzz() {
    let d = tmp("act");
    let p = d.join("a.act");
    let opts = ConvertOptions {
        palette: Some(std::array::from_fn(|i| [i as u8, 255 - i as u8, 7])),
        ..Default::default()
    };
    for (name, mut actor) in [
        ("bitmap actor", agent_fixtures::act::bitmap_actor()),
        ("vector actor", agent_fixtures::act::wmf_actor()),
        ("bob actor", agent_fixtures::act::bob_actor()),
    ] {
        if name != "bitmap actor" {
            actor.default_px = (48, 36);
        }
        run(name, &actor.to_bytes(), &|b| convert(&p, b, &p, &opts));
    }
}
