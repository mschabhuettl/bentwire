//! Converter input accounting on synthetic sources: sizes and counts in a source file that the
//! converter cannot turn into a loadable character are errors, found before the work or the
//! memory they would ask for.

use std::path::{Path, PathBuf};
use std::time::Instant;

use agent_fixtures::act::{PayloadSpec, WmfBuilder, wmf_actor};
use bentwire_convert::{ConvertOptions, convert_to_package_with};

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("bentwire-limits-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn convert(p: &Path) -> Result<bentwire_convert::PackageData, bentwire_convert::Error> {
    convert_to_package_with(p, &ConvertOptions::default())
}

#[test]
fn act_display_limit() {
    let d = tmp("display");
    for px in [(32767, 32767), (16384, 1025)] {
        let mut a = wmf_actor();
        a.default_px = px;
        let p = d.join("a.act");
        std::fs::write(&p, a.to_bytes()).unwrap();
        assert!(convert(&p).is_err(), "{px:?}");
    }
}

#[test]
fn act_pose_count_limit() {
    // 20 distinct poses at 4096 x 4096 (the largest display area the format accepts) would
    // keep 1.6 GB of pictures; the 2x sheet takes four of them.
    let d = tmp("poses");
    let mut a = wmf_actor();
    a.default_px = (4096, 4096);
    a.payloads = (0..20)
        .map(|i| {
            PayloadSpec::Wmf(
                WmfBuilder::new([0, 0, 100, 100])
                    .brush(0, [0x20, 0x40, 0xC0])
                    .select(0)
                    .ellipse([i, i, i + 2, i + 2])
                    .build(),
            )
        })
        .collect();
    a.rest_pose = 0;
    a.transitions.clear();
    a.animations = vec![(1, vec![(0..20).map(|i| (0, i, 100)).collect()])];
    a.sounds.clear();
    let p = d.join("a.act");
    std::fs::write(&p, a.to_bytes()).unwrap();
    let e = convert(&p).err().expect("an error");
    assert!(e.to_string().contains("sheet"), "{e}");
}

#[test]
fn source_pcm_format() {
    // A PCM sound with 0 bits per sample in an ACS.
    let d = tmp("pcm");
    let mut f = agent_fixtures::acs::sample();
    for a in &mut f.animations {
        for fr in &mut a.frames {
            fr.branches.clear();
            fr.exit = -2;
        }
    }
    f.sounds[0][34] = 0;
    f.sounds[0][35] = 0;
    let p = d.join("a.acs");
    std::fs::write(&p, f.write()).unwrap();
    assert!(convert(&p).is_err());
}

#[test]
fn acf_replace_base_overlays() {
    // A 300 x 300 character with 60 frames of 255 overlays: converting it takes about as long
    // when every overlay replaces the base picture as when only the first does (the base is
    // converted once per frame, not once per overlay).
    use agent_fixtures::acf::Base;
    use agent_fixtures::common::{Compression, Picture};
    let time = |replacing: usize| {
        let d = tmp(&format!("acf{replacing}"));
        let big = |seed| Picture::pattern(300, 300, seed, 10);
        let mut f = agent_fixtures::acf::sample(0x2_0001);
        (f.width, f.height) = (300, 300);
        for a in &mut f.animations {
            a.compression = Compression::Raw;
            for (k, i) in a.images.iter_mut().enumerate() {
                if i.is_some() {
                    *i = Some(big(k as u32));
                }
            }
            for fr in &mut a.frames {
                fr.offset = (0, 0);
                if let Base::Picture(_) = fr.base {
                    fr.base = Base::Picture(big(9));
                }
            }
        }
        let a = &mut f.animations[0];
        let mut fr = a.frames[4].clone();
        let o = fr.overlays[0].clone();
        fr.overlays = (0..255)
            .map(|i| {
                let mut o = o.clone();
                o.mouth = (i % 7) as u8;
                o.replace_base = u8::from(i < replacing);
                o
            })
            .collect();
        a.frames.extend(std::iter::repeat_n(fr, 60));
        std::fs::write(d.join("a.acf"), f.write_acf()).unwrap();
        for (i, a) in f.animations.iter().enumerate() {
            std::fs::write(d.join(&a.file_name), f.write_aca(i)).unwrap();
        }
        let t = Instant::now();
        let pkg = convert(&d.join("a.acf")).unwrap();
        let s = t.elapsed();
        let show = pkg.manifest.animations.iter().find(|a| a.name == "Show");
        assert_eq!(show.unwrap().frames[5].mouths.len(), 7);
        s
    };
    let (one, all) = (time(1), time(255));
    assert!(all < one * 3, "{all:?} against {one:?}");
}
