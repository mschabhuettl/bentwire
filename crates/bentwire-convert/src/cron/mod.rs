//! Cron, bentwire's fourth own CC0 character (architecture A-CHAR-1): a twin-bell alarm
//! clock with a face, described once as a vector rig ([`rig`]) and rendered by the shared
//! code of [`crate::own`] as `cron` (modern) and `cron-retro` (16-colour indexed sheets: 15
//! colours and transparent). Its own touches on Wire's animation table: its hands spin while
//! it processes and searches, it rings (bells shaking, the hammer a blur) on Alert and
//! GetAttention, its minute hand ticks on when idle, and its bells droop while it sleeps.

pub mod rig;

use bentwire_character::{Info, Pcm};

use crate::own::pose::{Brows, Eyes, Mouth, Prop, REST};
use crate::own::{self, Anim, Design, Seq, Style, pose, rest};

pub const CRON: Design = Design {
    id: "cron",
    name: "Cron",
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
        "Hi, I'm Cron, an alarm clock. I keep an eye on your jobs and ring when one needs you.~~Tick, tock! Your job runs at 03:00.",
        "Hallo, ich bin Cron, ein Wecker. Ich behalte deine Jobs im Blick und klingle, wenn einer dich braucht.~~Tick, tack! Dein Job läuft um 03:00.",
    ];
    match style {
        Style::Modern => own::info(
            [
                "Cron",
                "A twin-bell alarm clock with a face: its hands spin while it works and it rings when something needs you. Drawn by code (CC0).",
                intro[0],
            ],
            [
                "Cron",
                "Ein Wecker mit zwei Glocken und Gesicht: Seine Zeiger drehen sich, wenn er arbeitet, und er klingelt, wenn etwas dich braucht. Per Code gezeichnet (CC0).",
                intro[1],
            ],
        ),
        Style::Retro => own::info(
            [
                "Cron (retro)",
                "Cron as in 1997: 16 colours, hard edges, drawn by code (CC0).",
                intro[0],
            ],
            [
                "Cron (retro)",
                "Cron wie 1997: 16 Farben, harte Kanten, per Code gezeichnet (CC0).",
                intro[1],
            ],
        ),
    }
}

/// The right arm at the chin (Think): the upper arm down and in, the glove under the mouth.
const CHIN: (f64, f64) = (-19.0, -63.0);

/// The minute hand's turn per frame while it spins (processing, searching).
const SPIN: f64 = 90.0;

/// The hands spin where a gear turned (Processing and the animations like it, whose gear
/// angle steps 11.25 degrees a frame) and while searching; Alert and GetAttention ring;
/// Idle1_3 ticks the minute hand on; the bells droop while asleep.
fn adapt(anims: &mut [Anim]) {
    let ring = |i: usize| {
        pose(|p| {
            let s = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
            p.eyes = Eyes::Wide;
            p.brows = Brows::Up;
            p.mouth = Mouth::O;
            p.prop = Prop::Exclaim;
            p.curl = 32.0 * s;
            p.rock = 2.5 * s;
            p.dy = -1.5;
        })
    };
    let mut alert = rest(60);
    for i in 0..6 {
        alert = alert.then(Seq::at(ring(i), 70));
    }
    let alert = alert
        .to(
            pose(|p| {
                *p = ring(0);
                p.curl = 0.0;
                p.rock = 0.0;
                p.dy = 0.0;
            }),
            1,
            90,
        )
        .hold(400)
        .to(REST, 2, 100);
    let tick = |n: f64, rock: f64| {
        pose(|p| {
            p.hands = 6.0 * n;
            p.rock = rock;
            p.look = (0.0, 0.6);
        })
    };
    let ticking = rest(100)
        .to(tick(0.0, 0.0), 1, 200)
        .to(tick(1.0, 1.2), 1, 140)
        .to(tick(1.0, 0.0), 1, 360)
        .to(tick(2.0, -1.2), 1, 140)
        .to(tick(2.0, 0.0), 1, 360)
        .to(tick(3.0, 1.2), 1, 140)
        .to(tick(3.0, 0.0), 1, 360)
        .to(REST, 1, 200);
    for a in anims.iter_mut() {
        let sound = a.sound;
        match a.name.as_str() {
            "Alert" => *a = Anim::plain("Alert", alert.0.clone()),
            "Idle1_3" => *a = Anim::plain("Idle1_3", ticking.0.clone()),
            "GetAttention" => {
                for (i, (p, _)) in a.frames.iter_mut().enumerate() {
                    if p.prop == Prop::Exclaim {
                        let s = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
                        p.curl = 32.0 * s;
                        p.rock = 2.0 * s;
                    }
                }
            }
            "Think" | "Thinking" | "GetWizardy" => {
                // The short arm reaches the chin: the shared chin pose and the way to it,
                // mapped onto Cron's own.
                for (p, _) in &mut a.frames {
                    let (r, c) = (REST.arms[1], own::A_CHIN);
                    let t = (p.arms[1].0 - r.0) / (c.0 - r.0);
                    p.arms[1] = (r.0 + (CHIN.0 - r.0) * t, r.1 + (CHIN.1 - r.1) * t);
                }
            }
            _ => {}
        }
        let mut spin = 0.0;
        for (p, _) in &mut a.frames {
            match p.prop {
                Prop::Gear(g) => {
                    // The gear's 11.25 degrees a frame become a quarter turn of the hands.
                    p.hands = g * SPIN / 11.25;
                    p.prop = Prop::None;
                    p.look = (0.0, 0.7);
                    p.mouth = Mouth::Flat;
                    p.arms = REST.arms;
                }
                Prop::Lens => {
                    spin += SPIN;
                    p.hands = spin;
                    p.mouth = Mouth::Flat;
                    // The way up to the lens pose: the forearm already points up, so the
                    // lens stays inside the picture.
                    let (a, b) = p.arms[1];
                    p.arms[1].1 = b.max(160.0 - a);
                }
                Prop::Zzz(_) => p.droop = 1.0,
                _ => {}
            }
        }
        a.sound = match a.name.as_str() {
            "Alert" | "GetAttention" => Some("ring"),
            "Idle1_3" => Some("tick"),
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
    // Show: a rising chime; Hide: a falling one; ring: the hammer between the two bells, 16
    // strikes in about half a second; tick: tick, tock, tick on the minute hand's steps of
    // Idle1_3 (at 300, 800 and 1300 ms).
    let ring: Vec<(u64, u64, i64)> = (0u64..16)
        .map(|i| (i * 34, if i.is_multiple_of(2) { 1400 } else { 1570 }, 2600))
        .collect();
    vec![
        (
            "show",
            pcm(bells(&[(0, 1320, 4200), (150, 1760, 4200)], 600, 150)),
        ),
        (
            "hide",
            pcm(bells(&[(0, 1760, 4200), (150, 1320, 4200)], 600, 150)),
        ),
        ("ring", pcm(bells(&ring, 580, 40))),
        (
            "tick",
            pcm(bells(
                &[(300, 3200, 3600), (800, 2400, 3600), (1300, 3200, 3600)],
                1400,
                6,
            )),
        ),
    ]
}

const RATE: u32 = 22050;

/// Struck bells: each (start ms, pitch Hz, peak) a triangle tone with a softer fifth above
/// its octave, halving every `half` ms; `ms` long in all, faded out over the last 40 ms.
/// Integer arithmetic only.
fn bells(hits: &[(u64, u64, i64)], ms: u64, half: u64) -> Vec<i16> {
    let n = (ms * RATE as u64 / 1000) as usize;
    let fade = (40 * RATE / 1000) as usize;
    // Per-sample factor in 1/65536: 1 - ln 2 / (samples per half-life), close enough.
    let decay = 65536 - (45426 * 1000 / (half * RATE as u64)) as i64;
    let mut out = vec![0i64; n];
    let tri = |ph: u64| ((ph & 0xFFFF) as i64 - 32768).abs() - 16384;
    for &(start, f, peak) in hits {
        let s0 = (start * RATE as u64 / 1000) as usize;
        let mut env = peak << 16;
        let (mut a, mut b) = (0u64, 0u64);
        for v in out.iter_mut().skip(s0) {
            a += f * 65536 / RATE as u64;
            b += f * 3 * 65536 / RATE as u64;
            let wave = tri(a) + tri(b) / 4;
            *v += wave * (env >> 16) / 16384;
            env = env * decay / 65536;
        }
    }
    let len = out.len();
    out.into_iter()
        .enumerate()
        .map(|(i, v)| {
            let v = if i + fade > len {
                v * (len - i) as i64 / fade as i64
            } else {
                v
            };
            v.clamp(i16::MIN as i64, i16::MAX as i64) as i16
        })
        .collect()
}
