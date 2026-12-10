//! Blink, bentwire's fifth own CC0 character (architecture A-CHAR-1): a text cursor with a
//! face, described once as a vector rig ([`rig`]) and rendered by the shared code of
//! [`crate::own`] as `blink` (modern) and `blink-retro` (12-colour indexed sheets: 11
//! colours and transparent). Its own touches on Wire's animation table: it blinks (the block
//! goes hollow and comes back) when idle, flashes on Alert like a visual bell, types a short
//! line while it writes (one key click a character), turns into an I-beam while it searches
//! and shows a text spinner while it processes.

pub mod rig;

use bentwire_character::{Info, Pcm};

use crate::own::pose::{Brows, Eyes, Mouth, Prop, REST};
use crate::own::{self, Anim, Design, Seq, Style, pose, rest};

pub const BLINK: Design = Design {
    id: "blink",
    name: "Blink",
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
        "Hi, I'm Blink, a text cursor. I wait where you type and blink while you think.~~Still typing...",
        "Hallo, ich bin Blink, eine Schreibmarke. Ich warte dort, wo du tippst, und blinke, während du nachdenkst.~~Ich tippe noch...",
    ];
    match style {
        Style::Modern => own::info(
            [
                "Blink",
                "A text cursor with a face: it blinks while it waits, types along when it writes and turns into an I-beam when it searches. Drawn by code (CC0).",
                intro[0],
            ],
            [
                "Blink",
                "Eine Schreibmarke mit Gesicht: Sie blinkt, während sie wartet, tippt mit, wenn sie schreibt, und wird beim Suchen zum I-Balken. Per Code gezeichnet (CC0).",
                intro[1],
            ],
        ),
        Style::Retro => own::info(
            [
                "Blink (retro)",
                "Blink as in 1997: 12 colours, hard edges, drawn by code (CC0).",
                intro[0],
            ],
            [
                "Blink (retro)",
                "Blink wie 1997: 12 Farben, harte Kanten, per Code gezeichnet (CC0).",
                intro[1],
            ],
        ),
    }
}

/// A text cursor's blink: on and off this long each.
const BLINK_MS: u32 = 530;

/// The typing arms: both hands in front, one up and one down.
const TYPE_UP: (f64, f64) = (12.0, -92.0);
const TYPE_DOWN: (f64, f64) = (12.0, -118.0);

/// Idle1_3 blinks the block off and on twice; Alert flashes it (a visual bell); the writing
/// animations type (the paper's lines are typed characters, a key click each, the cursor
/// moving on); the searching ones turn the block into an I-beam (no magnifier); the gear of
/// processing is a spinner (drawn by the rig).
fn adapt(anims: &mut [Anim]) {
    let off = pose(|p| p.blank = 1.0);
    let blinking = rest(BLINK_MS)
        .then(Seq::at(off, BLINK_MS))
        .then(rest(BLINK_MS))
        .then(Seq::at(off, BLINK_MS))
        .then(rest(300));
    let flash = |i: usize| {
        pose(|p| {
            p.eyes = Eyes::Wide;
            p.brows = Brows::Up;
            p.mouth = Mouth::O;
            p.prop = Prop::Exclaim;
            p.blank = if i.is_multiple_of(2) { 1.0 } else { 0.0 };
            p.dy = -1.5;
        })
    };
    let mut alert = rest(60);
    for i in 0..4 {
        alert = alert.then(Seq::at(flash(i), 110));
    }
    let alert = alert.hold(400).to(REST, 2, 100);
    for a in anims.iter_mut() {
        let sound = a.sound;
        match a.name.as_str() {
            "Alert" => *a = Anim::plain("Alert", alert.0.clone()),
            "Idle1_3" => *a = Anim::plain("Idle1_3", blinking.0.clone()),
            _ => {}
        }
        let mut typed = 0;
        for (i, (p, _)) in a.frames.iter_mut().enumerate() {
            match p.prop {
                Prop::Paper(n) => {
                    // Writing: the line starts two characters left of the rest place, and
                    // the cursor moves one character on with each.
                    let t = (p.arms[1].0 - REST.arms[1].0) / (own::A_WRITE.0 - REST.arms[1].0);
                    p.dx = rig::ADVANCE * (n as f64 - 2.0 * t);
                    let up = p.arms[1].1 > own::A_WRITE.1;
                    p.arms = if up {
                        [TYPE_UP, TYPE_DOWN]
                    } else {
                        [TYPE_DOWN, TYPE_UP]
                    };
                    p.look = (-0.8, 0.6);
                    p.lean = -1.0;
                    p.tilt = -3.0;
                    if n > typed {
                        a.frame_sounds.push((i, "key"));
                    }
                    typed = n;
                }
                Prop::Lens => {
                    p.beam = 1.0;
                    p.arms = REST.arms;
                    p.mouth = Mouth::Flat;
                }
                _ => typed = 0,
            }
        }
        if matches!(
            a.name.as_str(),
            "Search" | "Searching" | "CheckingSomething"
        ) {
            // On the way to and from the I-beam: half way there, arms down.
            for (p, _) in &mut a.frames {
                if p.prop != Prop::Lens && p.arms != REST.arms {
                    p.beam = 0.5;
                    p.arms = REST.arms;
                    p.mouth = Mouth::Flat;
                }
            }
        }
        a.sound = match a.name.as_str() {
            "Alert" | "GetAttention" => Some("bell"),
            _ => sound,
        };
    }
}

fn sounds() -> Vec<(&'static str, Pcm)> {
    let pcm = |data: Vec<i16>| Pcm {
        channels: 1,
        rate: RATE,
        bits: 16,
        data: data.iter().flat_map(|v| v.to_le_bytes()).collect(),
    };
    // Show: two soft beeps up; hide: down; key: one key click; bell: the terminal bell, two
    // short beeps.
    vec![
        (
            "show",
            pcm(beeps(&[(0, 660, 70, 5200), (90, 990, 110, 5200)], 260)),
        ),
        (
            "hide",
            pcm(beeps(&[(0, 990, 70, 5200), (90, 660, 110, 5200)], 260)),
        ),
        ("key", pcm(click(45))),
        (
            "bell",
            pcm(beeps(&[(0, 880, 110, 4600), (170, 880, 110, 4600)], 330)),
        ),
    ]
}

const RATE: u32 = 22050;

/// Beeps: each (start ms, pitch Hz, length ms, peak) a triangle tone with a softer octave,
/// 5 ms in and out; `ms` long in all. Integer arithmetic only.
fn beeps(tones: &[(u64, u64, u64, i64)], ms: u64) -> Vec<i16> {
    let rate = RATE as u64;
    let n = (ms * rate / 1000) as usize;
    let mut out = vec![0i64; n];
    let tri = |ph: u64| ((ph & 0xFFFF) as i64 - 32768).abs() - 16384;
    let ramp = (5 * rate / 1000) as i64;
    for &(start, f, len, peak) in tones {
        let s0 = (start * rate / 1000) as usize;
        let l = (len * rate / 1000) as i64;
        let (mut a, mut b) = (0u64, 0u64);
        for (i, v) in out.iter_mut().skip(s0).take(l as usize).enumerate() {
            let i = i as i64;
            a += f * 65536 / rate;
            b += f * 2 * 65536 / rate;
            let env = peak * i.min(ramp).min(l - 1 - i) / ramp;
            *v += (tri(a) + tri(b) / 4) * env / 16384;
        }
    }
    out.into_iter()
        .map(|v| v.clamp(i16::MIN as i64, i16::MAX as i64) as i16)
        .collect()
}

/// A key click `ms` long: a short burst of soft (low-passed) noise over a low thump, both
/// dying away fast. Integer arithmetic only; the noise is a fixed linear congruential
/// sequence.
fn click(ms: u64) -> Vec<i16> {
    let rate = RATE as u64;
    let n = (ms * rate / 1000) as usize;
    let mut seed: u32 = 0x2545_F491;
    let (mut lp, mut ph) = (0i64, 0u64);
    let tri = |ph: u64| ((ph & 0xFFFF) as i64 - 32768).abs() - 16384;
    (0..n)
        .map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 16) as i64 - 32768;
            lp += (noise - lp) / 3;
            ph += 180 * 65536 / rate;
            let i = i as i64;
            let fall = |k: i64| (n as i64 - i).pow(2) * k / (n as i64).pow(2);
            let tick = if i < 220 { lp * fall(4000) / 32768 } else { 0 };
            let thump = tri(ph) * fall(3000) / 16384;
            (tick * (220 - i).max(0) / 220 + thump).clamp(-32768, 32767) as i16
        })
        .collect()
}
