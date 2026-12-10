//! Greybeard, bentwire's sixth own CC0 character (architecture A-CHAR-1): an old sysadmin
//! with a long grey beard, round glasses and a cardigan, described once as a vector rig
//! ([`rig`]) and rendered by the shared code of [`crate::own`] as `greybeard` (modern) and
//! `greybeard-retro` (16-colour indexed sheets: 15 colours and transparent). His own touches
//! on Wire's animation table: he sips from a mug when idle, strokes his beard while he
//! thinks, peers over his glasses while he searches and lets them slip while he sleeps.

pub mod rig;

use bentwire_character::{Info, Pcm};

use crate::own::pose::{Brows, Eyes, Mouth, Pose, Prop, REST};
use crate::own::{self, Anim, Design, Style, pose, rest};

pub const GREYBEARD: Design = Design {
    id: "greybeard",
    name: "Greybeard",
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
        "Hi, I'm Greybeard. I have kept servers running since before you were born.~~Have you tried reading the log?",
        "Hallo, ich bin Greybeard. Ich halte Server am Laufen, seit es dich gibt, und schon davor.~~Hast du schon ins Log geschaut?",
    ];
    match style {
        Style::Modern => own::info(
            [
                "Greybeard",
                "An old sysadmin with a long grey beard: he sips his coffee while he waits, strokes his beard while he thinks and peers over his glasses when he searches. Drawn by code (CC0).",
                intro[0],
            ],
            [
                "Greybeard",
                "Ein alter Sysadmin mit langem grauem Bart: Er nippt am Kaffee, während er wartet, streicht sich beim Nachdenken den Bart und schaut beim Suchen über die Brille. Per Code gezeichnet (CC0).",
                intro[1],
            ],
        ),
        Style::Retro => own::info(
            [
                "Greybeard (retro)",
                "Greybeard as in 1997: 16 colours, hard edges, drawn by code (CC0).",
                intro[0],
            ],
            [
                "Greybeard (retro)",
                "Greybeard wie 1997: 16 Farben, harte Kanten, per Code gezeichnet (CC0).",
                intro[1],
            ],
        ),
    }
}

/// The screen-left arm with the mug: held low before the chest, and up at the lips.
const MUG_LOW: (f64, f64) = (40.0, -121.0);
const MUG_UP: (f64, f64) = (-63.0, -144.0);
/// The mug's tilt at the lips.
const SIP: f64 = 45.0;
/// The right hand on the beard (Think): high and low on a stroke.
const STROKE_HI: (f64, f64) = (0.0, -120.0);
const STROKE_LO: (f64, f64) = (5.0, -95.0);

/// Idle1_3 sips from a mug; the thinking animations stroke the beard where the shared table
/// puts a hand to the chin; the searching ones peer over the glasses (slid down the nose)
/// instead of a magnifier; asleep, the glasses slip.
fn adapt(anims: &mut [Anim]) {
    let holding = |eyes: Eyes| {
        pose(|p| {
            p.arms[0] = MUG_LOW;
            p.prop = Prop::Mug(0.0);
            p.eyes = eyes;
            p.look = (0.3, 0.4);
        })
    };
    let sip = pose(|p| {
        p.arms[0] = MUG_UP;
        p.prop = Prop::Mug(SIP);
        p.eyes = Eyes::Closed;
        p.mouth = Mouth::O;
        p.tilt = -3.0;
        p.nod = -1.0;
    });
    let sipping = rest(100)
        .to(holding(Eyes::Open), 2, 120)
        .hold(500)
        .to(sip, 2, 130)
        .hold(700)
        .to(holding(Eyes::Happy), 1, 220)
        .hold(900)
        .to(REST, 2, 120);
    let stroke = |lo: bool, x: f64, q: Prop| {
        pose(|p| {
            p.arms[1] = if lo { STROKE_LO } else { STROKE_HI };
            p.look = (x, -1.0);
            p.tilt = -4.0 * x;
            p.lean = -1.0;
            p.prop = q;
        })
    };
    let think = |q: Prop| {
        rest(60)
            .to(stroke(false, 0.4, Prop::None), 2, 100)
            .hold(200)
            .to(stroke(true, 0.5, Prop::None), 1, 260)
            .to(stroke(false, 0.6, q), 1, 260)
            .to(stroke(true, 0.6, q), 1, 260)
            .to(stroke(false, 0.6, q), 1, 260)
            .hold(300)
            .to(REST, 2, 100)
    };
    for a in anims.iter_mut() {
        match a.name.as_str() {
            "Idle1_3" => {
                *a = Anim::plain("Idle1_3", sipping.0.clone());
                let at = a
                    .frames
                    .iter()
                    .position(|(p, _)| p.prop == Prop::Mug(SIP))
                    .unwrap();
                a.frame_sounds.push((at, "sip"));
            }
            "Think" => *a = Anim::plain("Think", think(Prop::Question).0),
            "GetWizardy" => *a = Anim::plain("GetWizardy", think(Prop::Sparkle(0)).0),
            "Thinking" => {
                // In place (its branches count frames): the hand to the beard, then up and
                // down it from one held frame to the next.
                let mut lo = false;
                for (p, _) in &mut a.frames {
                    let t = (p.arms[1].0 - REST.arms[1].0) / (own::A_CHIN.0 - REST.arms[1].0);
                    if t >= 1.0 {
                        p.arms[1] = if lo { STROKE_LO } else { STROKE_HI };
                        lo = !lo;
                    } else {
                        p.arms[1] = towards(REST.arms[1], STROKE_HI, t);
                    }
                }
            }
            _ => {}
        }
        let search = matches!(
            a.name.as_str(),
            "Search" | "Searching" | "CheckingSomething"
        );
        for (p, _) in &mut a.frames {
            match p.prop {
                Prop::Lens => peer(p, 1.0),
                // On the way to and from peering: the glasses half way down.
                _ if search && p.arms != REST.arms => peer(p, 0.5),
                Prop::Zzz(_) => p.specs = 0.6,
                _ => {}
            }
        }
    }
}

/// Peering over the glasses, slid `specs` down the nose: head down, eyes up over the rims,
/// the hands back at rest (no magnifier).
fn peer(p: &mut Pose, specs: f64) {
    p.specs = specs;
    p.prop = Prop::None;
    p.arms = REST.arms;
    p.nod = 2.0 * specs;
    p.look = (p.look.0, -0.7);
    p.brows = Brows::Up;
    p.mouth = Mouth::Flat;
}

/// An arm angle pair `t` of the way from `a` to `b`.
fn towards(a: (f64, f64), b: (f64, f64), t: f64) -> (f64, f64) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn sounds() -> Vec<(&'static str, Pcm)> {
    let pcm = |data: Vec<i16>| Pcm {
        channels: 1,
        rate: RATE,
        bits: 16,
        data: data.iter().flat_map(|v| v.to_le_bytes()).collect(),
    };
    // Show: a low, contented "hm-hm" up; hide: down; sip: a short soft slurp.
    vec![
        (
            "show",
            pcm(hums(&[(0, 196, 150, 3800), (190, 262, 220, 3800)], 440)),
        ),
        (
            "hide",
            pcm(hums(&[(0, 262, 150, 3800), (190, 196, 220, 3800)], 440)),
        ),
        ("sip", pcm(slurp(380))),
    ]
}

const RATE: u32 = 22050;

/// Hums: each (start ms, pitch Hz, length ms, peak) a triangle tone with a softer octave and
/// a slight wobble, 30 ms in and out; `ms` long in all. Integer arithmetic only.
fn hums(tones: &[(u64, u64, u64, i64)], ms: u64) -> Vec<i16> {
    let rate = RATE as u64;
    let n = (ms * rate / 1000) as usize;
    let mut out = vec![0i64; n];
    let tri = |ph: u64| ((ph & 0xFFFF) as i64 - 32768).abs() - 16384;
    let ramp = (30 * rate / 1000) as i64;
    for &(start, f, len, peak) in tones {
        let s0 = (start * rate / 1000) as usize;
        let l = (len * rate / 1000) as i64;
        let (mut a, mut b, mut w) = (0u64, 0u64, 0u64);
        for (i, v) in out.iter_mut().skip(s0).take(l as usize).enumerate() {
            let i = i as i64;
            // A wobble of 6 Hz, +-2 % of the pitch.
            w += 6 * 65536 / rate;
            let fw = (f as i64 * 65536 + f as i64 * 65536 * tri(w) / 16384 / 50) as u64;
            a += fw / rate;
            b += 2 * fw / rate;
            let env = peak * i.min(ramp).min(l - 1 - i) / ramp;
            *v += (tri(a) + tri(b) / 5) * env / 16384;
        }
    }
    out.into_iter()
        .map(|v| v.clamp(i16::MIN as i64, i16::MAX as i64) as i16)
        .collect()
}

/// A slurp `ms` long: soft noise, low-passed less and less (the pitch of the air rises),
/// swelling and dying away. Integer arithmetic only; the noise is a fixed linear
/// congruential sequence.
fn slurp(ms: u64) -> Vec<i16> {
    let rate = RATE as u64;
    let n = (ms * rate / 1000) as i64;
    let mut seed: u32 = 0x1234_5678;
    let (mut lp, mut lp2) = (0i64, 0i64);
    (0..n)
        .map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 16) as i64 - 32768;
            // Filter strength from 1/12 to 1/3 of the way each sample.
            let k = 12 - 9 * i / n;
            lp += (noise - lp) / k;
            lp2 += (lp - lp2) / k;
            // Envelope: up over the first quarter, down over the rest.
            let env = if i < n / 4 {
                i * 4 * 2600 / n
            } else {
                (n - i) * 4 * 2600 / (3 * n)
            };
            (lp2 * env / 8192).clamp(-32768, 32767) as i16
        })
        .collect()
}
