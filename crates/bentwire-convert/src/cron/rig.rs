//! Cron's vector rig: a twin-bell alarm clock seen from the front. A round case holds the
//! dial, which carries the face (eyes and brows on its upper half, the mouth below) and the
//! two hands, pivoting between them; two bells sit on top with the hammer between them; two
//! little legs stand on round feet; two thin arms end in white gloves. The pose's hands turn
//! the clock hands (minute hand by `hands` degrees, hour hand a twelfth of that), its curl
//! swings the hammer and shakes the bells, its droop lets the bells hang, its coil sets the
//! legs, and the whole clock can rock about the ground point. Every measure is in canvas
//! units of the 128 x 128 canvas, y down, before [`ZOOM`].

use crate::own::parts::{self, Body, EDGE};
use crate::own::pose::{Mouth, Pose, Prop, REST, arc, dir};
use crate::own::raster::{P, Role, Shape};

const CX: f64 = 64.0;
const GROUND: f64 = 118.0;
/// Case radius and the dial inside it.
const R: f64 = 21.0;
const DIAL: f64 = 17.0;
/// Leg length (times the pose's coil) from the bottom of the case to the feet.
const LEGS: f64 = 6.0;
const FOOT: f64 = 3.0;
/// Bells: angle of each from straight up, their radius and how far out they sit.
const BELL_AT: f64 = 42.0;
const BELL_R: f64 = 9.0;
const BELL_OUT: f64 = R + 3.0;
/// Head frame (eyes, brows, mouth) above the dial centre.
const HEAD_DY: f64 = -4.0;
/// Mouth centre below the head centre (head-local).
const MOUTH_Y: f64 = 15.0;
/// The hands' pivot below the dial centre, and their lengths.
const PIVOT_DY: f64 = 1.5;
const MINUTE: f64 = 7.5;
const HOUR: f64 = 5.5;
/// Arm widths and lengths.
const ARM: f64 = 2.4;
const UPPER: f64 = 10.0;
const FORE: f64 = 9.0;
/// Where the "!" and "?" (and the z's of sleep) sit, from the head centre.
const PROP_AT: (f64, f64) = (12.0, -4.0);
const ZZZ_AT: (f64, f64) = (4.0, -8.0);
/// Mouth picture cell (mouth sheet).
pub const MOUTH: [u32; 2] = [16, 12];
/// The whole figure is drawn this much larger than the measures above.
const ZOOM: f64 = 1.32;

/// Cron's colours; the retro palette is this list in order, after the transparent index 0.
pub const ROLES: [Role; 15] = [
    Role::Ink,
    Role::CaseDark,
    Role::Case,
    Role::CaseLight,
    Role::Face,
    Role::White,
    Role::MouthDark,
    Role::Tongue,
    Role::Yellow,
    Role::Blue,
    Role::Grey,
    Role::BrassDark,
    Role::Brass,
    Role::BrassLight,
    Role::Hands,
];

/// Placement of a pose: figure transform, the case centre and the head frame.
struct Rig {
    p: Pose,
    ws: f64,
    body: P,
    head: P,
    rot: (f64, f64),
    rock: (f64, f64),
}

impl Body for Rig {
    fn pose(&self) -> &Pose {
        &self.p
    }

    fn ws(&self) -> f64 {
        self.ws
    }

    fn t(&self, q: P) -> P {
        let (x, y) = (
            (q.0 - CX) * self.p.sx * ZOOM,
            (q.1 - GROUND) * self.p.sy * ZOOM,
        );
        let (c, s) = self.rock;
        (
            CX + x * c - y * s + self.p.dx,
            GROUND + x * s + y * c + self.p.dy,
        )
    }

    fn h(&self, u: f64, v: f64) -> P {
        self.t(self.hf(u, v))
    }

    /// The anchor of the props beside the head, moved up and out so that they clear the
    /// right bell.
    fn head(&self) -> P {
        let (du, dv) = match self.p.prop {
            Prop::Exclaim | Prop::Question => PROP_AT,
            Prop::Zzz(_) => ZZZ_AT,
            _ => (0.0, 0.0),
        };
        self.t((self.head.0 + du, self.head.1 + dv))
    }

    fn left_hand(&self) -> P {
        self.arm(0).2
    }
}

impl Rig {
    fn new(p: &Pose) -> Rig {
        let body = (CX, GROUND - FOOT - LEGS * p.coil - R);
        Rig {
            p: *p,
            ws: (p.sx + p.sy) / 2.0 * ZOOM,
            body,
            head: (CX + 0.5 * p.lean, body.1 + HEAD_DY + 0.6 * p.nod),
            rot: dir(p.tilt),
            rock: dir(p.rock),
        }
    }

    /// Head-local coordinates (origin at the head centre, tilted) to figure coordinates.
    fn hf(&self, u: f64, v: f64) -> P {
        let (c, s) = self.rot;
        (self.head.0 + u * c - v * s, self.head.1 + u * s + v * c)
    }

    /// A point at `a` degrees clockwise from straight up, `r` from the case centre.
    fn on_case(&self, a: f64, r: f64) -> P {
        let (c, s) = dir(a);
        (self.body.0 + r * s, self.body.1 - r * c)
    }

    /// Shoulder, elbow, hand and hand direction (degrees) of an arm, figure coordinates.
    fn arm(&self, side: usize) -> (P, P, P, f64) {
        let s = if side == 0 { -1.0 } else { 1.0 };
        let (a, b) = self.p.arms[side];
        let sh = (self.body.0 + s * (R - 1.5), self.body.1 + 4.0);
        let (ca, sa) = dir(a);
        let e = (sh.0 + s * UPPER * sa, sh.1 + UPPER * ca);
        let (cb, sb) = dir(a + b);
        let hand = (e.0 + s * FORE * sb, e.1 + FORE * cb);
        (sh, e, hand, if side == 0 { -(a + b) } else { a + b })
    }

    /// An ink-edged stroke along figure points.
    fn stroke(&self, out: &mut Vec<Shape>, pts: &[P], w: f64, core: Role) {
        let pts: Vec<P> = pts.iter().map(|&q| self.t(q)).collect();
        out.push(Shape::Stroke(
            pts.clone(),
            (w + 2.0 * EDGE) * self.ws,
            Role::Ink,
        ));
        out.push(Shape::Stroke(pts, w * self.ws, core));
    }

    /// A circle of figure points.
    fn circle(&self, c: P, r: f64, n: usize) -> Vec<P> {
        arc(c, r, 0.0, 360.0, n)
            .into_iter()
            .map(|q| self.t(q))
            .collect()
    }
}

/// `pts` filled with `fill`, edged in ink `w` wide.
fn filled(out: &mut Vec<Shape>, pts: Vec<P>, fill: Role, w: f64) {
    let mut closed = pts.clone();
    closed.push(pts[0]);
    out.push(Shape::Polygon(pts, fill));
    out.push(Shape::Stroke(closed, w, Role::Ink));
}

/// The shapes of `p`, back to front. `retro` adapts line widths to hard pixels and leaves out
/// the translucent shadow.
pub fn shapes(p: &Pose, retro: bool) -> Vec<Shape> {
    let r = Rig::new(p);
    let ws = r.ws;
    let ink = |w: f64| if retro { w.max(1.2) } else { w } * ws;
    let mut out = Vec::new();
    out.push(Shape::Shadow(
        (CX + p.dx, GROUND - 1.0 + p.dy),
        20.0 * ZOOM * p.sx,
        3.0 * ZOOM * p.sx,
        0.22,
    ));
    let b = r.body;
    // Legs and feet.
    for s in [-1.0, 1.0] {
        let top = r.on_case(s * 150.0, R - 2.0);
        let foot = (CX + s * 12.0, GROUND - FOOT + 0.5);
        r.stroke(&mut out, &[top, foot], 3.0, Role::BrassDark);
        let f = r.t(foot);
        out.push(Shape::Ellipse(
            f,
            (4.2 + EDGE) * ws,
            (2.6 + EDGE) * ws,
            Role::Ink,
        ));
        out.push(Shape::Ellipse(f, 4.2 * ws, 2.6 * ws, Role::Brass));
    }
    // Hammer between the bells: a stem up from the top of the case, swung by the curl.
    let base = r.on_case(0.0, R - 1.0);
    let (hc, hs) = dir(p.curl);
    let ball = (base.0 + 10.0 * hs, base.1 - 10.0 * hc);
    r.stroke(&mut out, &[base, ball], 1.8, Role::Grey);
    out.push(Shape::Disc(r.t(ball), (2.6 + EDGE) * ws, Role::Ink));
    out.push(Shape::Disc(r.t(ball), 2.6 * ws, Role::BrassDark));
    if matches!(p.prop, Prop::Exclaim) && p.curl != 0.0 {
        // Ringing: the hammer's blur, little arcs either side of its head.
        let bc = r.t(ball);
        for side in [-1.0, 1.0] {
            let a0 = if side < 0.0 { 150.0 } else { -30.0 };
            out.push(Shape::Stroke(
                arc(bc, 5.0 * ws, a0, a0 + 60.0, 6),
                ink(1.1),
                Role::Ink,
            ));
        }
    }
    // Bells: a dome each on a short post, shaken by the curl and hanging by the droop.
    for s in [-1.0, 1.0] {
        let a = s * (BELL_AT + 24.0 * p.droop) + 0.25 * p.curl;
        let post = r.on_case(a, R - 1.0);
        let rim = r.on_case(a, BELL_OUT);
        r.stroke(&mut out, &[post, rim], 2.2, Role::Grey);
        // Bell-local: u across the rim, v out along the bell's axis.
        let (ac, as_) = dir(a);
        let bl = |u: f64, v: f64| (rim.0 + u * ac + v * as_, rim.1 + u * as_ - v * ac);
        let dome = |k: f64, du: f64, dv: f64| -> Vec<P> {
            (0..=16)
                .map(|i| {
                    let (c, si) = dir(180.0 * i as f64 / 16.0);
                    r.t(bl(du + BELL_R * k * c, dv + BELL_R * 0.95 * k * si))
                })
                .collect()
        };
        filled(
            &mut out,
            dome(1.0, 0.0, 0.0),
            Role::BrassDark,
            2.0 * EDGE * ws,
        );
        out.push(Shape::Polygon(dome(0.8, -0.8 * s, 0.8), Role::Brass));
        out.push(Shape::Disc(r.t(bl(-3.5, 5.5)), 1.5 * ws, Role::BrassLight));
        r.stroke(
            &mut out,
            &[bl(-BELL_R - 1.0, 0.0), bl(BELL_R + 1.0, 0.0)],
            1.6,
            Role::BrassDark,
        );
        let knob = r.t(bl(0.0, BELL_R + 1.2));
        out.push(Shape::Disc(knob, (1.6 + EDGE) * ws, Role::Ink));
        out.push(Shape::Disc(knob, 1.6 * ws, Role::Brass));
        if matches!(p.prop, Prop::Exclaim) && p.curl != 0.0 {
            // Ringing lines beside each bell.
            for (k, l) in [(0.0, 4.0), (1.0, 3.0)] {
                let o = BELL_R + 3.0 + 2.5 * k;
                out.push(Shape::Stroke(
                    vec![
                        r.t(bl(s * o, 2.0 + 3.0 * k)),
                        r.t(bl(s * (o + l), 3.5 + 4.0 * k)),
                    ],
                    ink(1.2),
                    Role::Ink,
                ));
            }
        }
    }
    // Case: dark, lit from the top left, a highlight, the edge.
    let case = r.circle(b, R, 48);
    out.push(Shape::Polygon(case.clone(), Role::CaseDark));
    out.push(Shape::Polygon(
        r.circle((b.0 - 1.0, b.1 - 1.5), R - 2.0, 48),
        Role::Case,
    ));
    out.push(Shape::Stroke(
        arc((b.0, b.1), R - 2.2, 200.0, 250.0, 8)
            .into_iter()
            .map(|q| r.t(q))
            .collect(),
        ink(1.6),
        Role::CaseLight,
    ));
    let mut edge = case;
    edge.push(edge[0]);
    out.push(Shape::Stroke(edge, 2.0 * EDGE * ws, Role::Ink));
    // Dial with its hour marks (none at 12 and 6, where the brows and the mouth are).
    let dial = r.circle(b, DIAL, 48);
    out.push(Shape::Polygon(dial.clone(), Role::Face));
    let mut edge = dial;
    edge.push(edge[0]);
    out.push(Shape::Stroke(edge, ink(1.2), Role::Ink));
    for h in [2, 3, 4, 8, 9, 10] {
        let (o, i) = if h % 3 == 0 {
            (DIAL - 1.6, DIAL - 4.0)
        } else {
            (DIAL - 1.8, DIAL - 2.8)
        };
        out.push(Shape::Stroke(
            vec![
                r.t(r.on_case(h as f64 * 30.0, o)),
                r.t(r.on_case(h as f64 * 30.0, i)),
            ],
            ink(if h % 3 == 0 { 1.4 } else { 1.1 }),
            Role::Grey,
        ));
    }
    // Hands: the minute hand up at rest, the hour hand at three.
    let pivot = (b.0, b.1 + PIVOT_DY);
    for (len, a, w) in [(HOUR, 90.0 + p.hands / 12.0, 1.8), (MINUTE, p.hands, 1.3)] {
        let (c, s) = dir(a);
        let tip = (pivot.0 + len * s, pivot.1 - len * c);
        out.push(Shape::Stroke(
            vec![r.t(pivot), r.t(tip)],
            ink(w),
            Role::Hands,
        ));
    }
    out.push(Shape::Disc(r.t(pivot), 1.6 * ws, Role::Hands));
    face(&r, &mut out, retro);
    parts::paper(&r, &mut out, CX + 22.0, 92.0);
    // Arms with gloves.
    for side in 0..2 {
        let (s, e, hand, hd) = r.arm(side);
        r.stroke(&mut out, &[s, e, hand], ARM, Role::CaseDark);
        let (hc, hs) = dir(hd);
        let glove = (hand.0 + 1.6 * hs, hand.1 + 1.6 * hc);
        out.push(Shape::Disc(r.t(glove), (2.9 + EDGE) * ws, Role::Ink));
        out.push(Shape::Disc(r.t(glove), 2.9 * ws, Role::White));
        if side == 1 {
            parts::hand_prop(&r, &mut out, glove, hd, 2.4, retro);
        }
    }
    parts::head_prop(&r, &mut out);
    out
}

fn face(r: &Rig, out: &mut Vec<Shape>, retro: bool) {
    let p = &r.p;
    parts::eyes(r, out, retro, Role::Face);
    match p.mouth {
        Mouth::Smile if p.upright() => {}
        m => parts::mouth(out, &|u, v| r.h(u, MOUTH_Y + v), m, r.ws, retro),
    }
}

/// Top-left of the mouth picture on an upright pose (canvas units, whole pixels).
pub fn mouth_at(p: &Pose) -> (i32, i32) {
    let r = Rig::new(p);
    let c = r.h(0.0, MOUTH_Y);
    (
        (c.0 - MOUTH[0] as f64 / 2.0).round() as i32,
        (c.1 - MOUTH[1] as f64 / 2.0).round() as i32,
    )
}

/// The mouth pictures in the cell: [`parts::mouth_picture`] on the dial.
pub fn mouth_shapes(t: u8, retro: bool) -> Vec<Shape> {
    parts::mouth_picture(t, retro, Role::Face, ZOOM, MOUTH)
}

/// The tray icon: the clock with its bells, from `origin` at `k` pixels per unit.
pub fn icon_view(_retro: bool) -> (P, f64) {
    let r = Rig::new(&REST);
    let c = r.t((r.body.0, r.body.1 - 4.5));
    // Wide enough for a margin of about 2 px beside the gloves.
    let side = 70.0 * ZOOM;
    ((c.0 - side / 2.0, c.1 - side / 2.0), 32.0 / side)
}
