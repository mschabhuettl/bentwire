//! Floppy, bentwire's seventh own CC0 character (architecture A-CHAR-1): a 3.5 inch floppy
//! disk with a face, described once as a vector rig ([`rig`]) and rendered by the shared code
//! of [`crate::own`] as `floppy` (modern) and `floppy-retro` (16-colour indexed sheets: 15
//! colours and transparent). Its own touches on Wire's animation table: the writing
//! animations (Save among them) slide the metal shutter open and step the drive head across
//! the disc with a seek sound per line, Idle1_3 opens the shutter for a quick check, and the
//! label carries a line of text.

pub mod rig;

use bentwire_character::{Info, Pcm};

use crate::own::pose::{Eyes, Prop, REST};
use crate::own::{self, Anim, Design, Style, pose, rest};

pub const FLOPPY: Design = Design {
    id: "floppy",
    name: "Floppy",
    shapes: rig::shapes,
    mouth_at: rig::mouth_at,
    mouth_shapes: rig::mouth_shapes,
    mouth: rig::MOUTH,
    icon_view: rig::icon_view,
    roles: &rig::ROLES,
    info,
    sounds,
    adapt,
    provenance: &own::OWN,
};

fn info(style: Style) -> Vec<Info> {
    let intro = [
        "Hi, I'm Floppy, a 3.5 inch floppy disk. I hold 1.44 megabytes and every one of them counts.~~Did you make a backup?",
        "Hallo, ich bin Floppy, eine 3,5-Zoll-Diskette. Ich fasse 1,44 Megabyte, und jedes davon zählt.~~Hast du ein Backup gemacht?",
    ];
    match style {
        Style::Modern => own::info(
            [
                "Floppy",
                "A 3.5 inch floppy disk with a face: it slides its shutter open and seeks when it saves, and keeps its label tidy. Drawn by code (CC0).",
                intro[0],
            ],
            [
                "Floppy",
                "Eine 3,5-Zoll-Diskette mit Gesicht: Beim Speichern schiebt sie ihre Metallklappe auf und der Kopf rattert, ihr Etikett hält sie ordentlich. Per Code gezeichnet (CC0).",
                intro[1],
            ],
        ),
        Style::Retro => own::info(
            [
                "Floppy (retro)",
                "Floppy as in 1997: 16 colours, hard edges, drawn by code (CC0).",
                intro[0],
            ],
            [
                "Floppy (retro)",
                "Floppy wie 1997: 16 Farben, harte Kanten, per Code gezeichnet (CC0).",
                intro[1],
            ],
        ),
    }
}

/// While the shutter is open: both hands on the shell's sides, looking up at the shutter.
const HOLD: [(f64, f64); 2] = [(30.0, -70.0), (30.0, -70.0)];

/// The writing animations (the paper's lines) slide the shutter open on the way in and shut
/// on the way out, the drive head stepping one place per line with a seek; Idle1_3 opens the
/// shutter, seeks once and closes it again.
fn adapt(anims: &mut [Anim]) {
    let open = |eyes: Eyes| {
        pose(|p| {
            p.shutter = 1.0;
            p.arms = HOLD;
            p.look = (0.3, -1.0);
            p.eyes = eyes;
        })
    };
    let check = rest(200)
        .to(open(Eyes::Open), 2, 110)
        .hold(500)
        .to(open(Eyes::Half), 1, 400)
        .to(open(Eyes::Happy), 1, 500)
        .to(REST, 2, 110);
    for a in anims.iter_mut() {
        if a.name == "Idle1_3" {
            *a = Anim::plain("Idle1_3", check.0.clone());
            a.frame_sounds.push((2, "seek"));
            continue;
        }
        if !a
            .frames
            .iter()
            .any(|(p, _)| matches!(p.prop, Prop::Paper(_)))
        {
            continue;
        }
        let mut written = None;
        for (i, (p, _)) in a.frames.iter_mut().enumerate() {
            // How far the writing arm is on its way: the shutter follows it.
            let t = (p.arms[1].0 - REST.arms[1].0) / (own::A_WRITE.0 - REST.arms[1].0);
            p.shutter = t.clamp(0.0, 1.0);
            p.arms = [0, 1].map(|s| {
                (
                    REST.arms[s].0 + (HOLD[s].0 - REST.arms[s].0) * p.shutter,
                    REST.arms[s].1 + (HOLD[s].1 - REST.arms[s].1) * p.shutter,
                )
            });
            p.look = (0.3 * p.shutter, -p.shutter);
            // Upright, so the label's text keeps its whole pixels.
            p.tilt = 0.0;
            p.lean = 0.0;
            match p.prop {
                Prop::Paper(n) => {
                    if written.is_some_and(|w| n > w) {
                        a.frame_sounds.push((i, "seek"));
                    }
                    written = Some(n);
                }
                _ => written = None,
            }
        }
    }
}

fn sounds() -> Vec<(&'static str, Pcm)> {
    let pcm = |data: Vec<i16>| Pcm {
        channels: 1,
        rate: RATE,
        bits: 16,
        data: data.iter().flat_map(|v| v.to_le_bytes()).collect(),
    };
    // Show: the motor spins up with a click; hide: it spins down; seek: the head steps.
    vec![
        ("show", pcm(motor(120, 260, 320))),
        ("hide", pcm(motor(260, 110, 320))),
        ("seek", pcm(steps(5, 14))),
    ]
}

const RATE: u32 = 22050;

/// A drive motor's hum `ms` long, its pitch gliding from `f0` to `f1` Hz: a triangle with a
/// softer octave, swelling in and dying out, a click at the start. Integer arithmetic only.
fn motor(f0: u64, f1: u64, ms: u64) -> Vec<i16> {
    let rate = RATE as u64;
    let n = (ms * rate / 1000) as i64;
    let tri = |ph: u64| ((ph & 0xFFFF) as i64 - 32768).abs() - 16384;
    let (mut a, mut b) = (0u64, 0u64);
    let ramp = n / 5;
    let tick = steps(1, 20);
    (0..n)
        .map(|i| {
            let f = (f0 as i64 + (f1 as i64 - f0 as i64) * i / n) as u64;
            a += f * 65536 / rate;
            b += 2 * f * 65536 / rate;
            let env = 2600 * i.min(ramp).min(n - 1 - i) / ramp;
            let hum = (tri(a) + tri(b) / 3) * env / 16384;
            let click = tick.get(i as usize).map_or(0, |&v| v as i64);
            (hum + click).clamp(-32768, 32767) as i16
        })
        .collect()
}

/// A head seek: `k` stepper clicks `gap` ms apart, each a short burst of low-passed noise
/// over a low knock, dying away fast. Integer arithmetic only; the noise is a fixed linear
/// congruential sequence.
fn steps(k: u64, gap: u64) -> Vec<i16> {
    let rate = RATE as u64;
    let len = (12 * rate / 1000) as i64;
    let g = (gap * rate / 1000) as usize;
    let n = g * (k as usize - 1) + len as usize;
    let mut out = vec![0i64; n];
    let mut seed: u32 = 0x5EED_F10D;
    let tri = |ph: u64| ((ph & 0xFFFF) as i64 - 32768).abs() - 16384;
    for s in 0..k as usize {
        let (mut lp, mut ph) = (0i64, 0u64);
        for (i, v) in out.iter_mut().skip(s * g).take(len as usize).enumerate() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 16) as i64 - 32768;
            lp += (noise - lp) / 4;
            ph += 220 * 65536 / rate;
            let i = i as i64;
            let fall = (len - i) * (len - i) * 2400 / (len * len);
            *v += lp * fall / 32768 + tri(ph) * fall / 16384;
        }
    }
    out.into_iter()
        .map(|v| v.clamp(i16::MIN as i64, i16::MAX as i64) as i16)
        .collect()
}
