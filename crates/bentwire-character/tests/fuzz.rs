//! A-CHAR-4: malformed character files yield errors or broken media, never a panic. The
//! frozen format 1 packages are mutated as `.bwc` archives, as manifest text and file by
//! file (PNG, WAVE, FLAC). `BENTWIRE_FUZZ_ROUNDS` raises the mutations per input.

use std::path::Path;

use agent_fixtures::fuzz::{fuzz, rounds};
use bentwire_character::*;

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/format1")
        .join(name)
}

/// The package's files, manifest first, as (package path, bytes).
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().to_str().unwrap().to_string();
                v.push((rel, std::fs::read(&p).unwrap()));
            }
        }
    }
    v.sort_by_key(|(n, _)| (n != "character.toml", n.clone()));
    v
}

/// Loads a `.bwc` from memory and composes every frame at densities 1 and 2.
fn load_bwc(bytes: &[u8]) {
    let Ok(z) = zip::Archive::new(bytes.to_vec()) else {
        return;
    };
    let Ok(c) = Character::from_package(&Package::Zip(z)) else {
        return;
    };
    for a in &c.manifest.animations {
        for f in &a.frames {
            for d in [1, 2] {
                let _ = c.compose_frame(f, None, d);
            }
        }
    }
}

#[test]
fn bwc_malformed_never_panics() {
    for name in ["agent", "office97"] {
        let fs = files(&fixture(name));
        let entries: Vec<(&str, &[u8], bool)> = fs
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice(), n.ends_with(".toml")))
            .collect();
        let bwc = zip::write(&entries).unwrap();
        fuzz(&format!("{name}.bwc"), &bwc, rounds(400), &load_bwc);
    }
}

#[test]
fn manifest_malformed_never_panics() {
    for name in ["agent", "office97"] {
        let text = std::fs::read(fixture(name).join("character.toml")).unwrap();
        fuzz(
            &format!("{name}/character.toml"),
            &text,
            rounds(1500),
            &|b| {
                if let Ok(m) = parse::parse_manifest(&String::from_utf8_lossy(b)) {
                    let _ = validate(&m);
                }
            },
        );
    }
}

#[test]
fn media_malformed_never_panics() {
    for (name, bytes) in files(&fixture("agent"))
        .into_iter()
        .chain(files(&fixture("office97")))
    {
        if name.ends_with(".png") {
            fuzz(&name, &bytes, rounds(300), &|b| {
                if let Ok(img) = image::decode_png(b) {
                    let _ = img.to_rgba();
                }
            });
        } else if name.ends_with(".wav") {
            fuzz(&name, &bytes, rounds(300), &|b| {
                let _ = audio::decode_sound(b);
            });
            let pcm = audio::decode_sound(&bytes).unwrap();
            let flac = write::encode_flac(&pcm).unwrap();
            fuzz(&format!("{name} as FLAC"), &flac, rounds(300), &|b| {
                let _ = audio::decode_sound(b);
            });
        }
    }
}
