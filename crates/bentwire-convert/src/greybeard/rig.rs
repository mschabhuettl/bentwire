//! Greybeard's vector rig: an old sysadmin seen from the front. A bald round head with a grey
//! fringe at the sides, ears, a round nose and round glasses carries the face; a long grey
//! beard hangs from the cheeks over a knitted cardigan, whose sleeves end in bare hands;
//! short trouser legs stand on brown shoes. The pose's specs slide the glasses down the nose
//! (he peers over them), its `Prop::Mug` puts a mug in the screen-left hand. The mouth sits
//! in the beard, which is one flat colour round it, so the mouth pictures lie on the beard.
//! Every measure is in canvas units of the 128 x 128 canvas, y down, before [`ZOOM`].

use crate::own::parts::{self, Body, EDGE};
use crate::own::pose::{Mouth, Pose, Prop, REST, arc, bezier, dir};
use crate::own::raster::{P, Role, Shape};

const CX: f64 = 64.0;
const GROUND: f64 = 118.0;
/// Shoe height and leg length (times the pose's coil) from the hem to the shoes.
const FOOT: f64 = 2.6;
const LEGS: f64 = 6.0;
/// Torso: height, half its width at the shoulders and at the hem.
const TORSO: f64 = 24.0;
const SHOULDERS: f64 = 14.0;
const HEM: f64 = 12.5;
/// Head radius, and its centre above the top of the torso.
const HEAD_R: f64 = 15.5;
const NECK: f64 = 13.0;
/// Mouth centre below the head centre (head-local).
const MOUTH_Y: f64 = 12.0;
/// The beard's tip below the head centre (head-local).
const BEARD: f64 = 28.0;
/// How far the glasses slide down the nose at specs 1 (head-local).
const SPECS_DROP: f64 = 7.0;
/// Sleeve width, arm lengths and the hand's radius.
const ARM: f64 = 4.0;
const UPPER: f64 = 11.0;
const FORE: f64 = 10.0;
const HAND: f64 = 2.7;
/// Mouth picture cell (mouth sheet).
pub const MOUTH: [u32; 2] = [16, 12];
/// The whole figure is drawn this much larger than the measures above.
const ZOOM: f64 = 1.3;

/// Greybeard's colours; the retro palette is this list in order, after the transparent
/// index 0.
pub const ROLES: [Role; 15] = [
    Role::Ink,
    Role::Skin,
    Role::SkinDark,
    Role::White,
    Role::Beard,
    Role::Grey,
    Role::KnitDark,
    Role::Knit,
    Role::KnitLight,
    Role::Slate,
    Role::Hollow,
    Role::MouthDark,
    Role::Tongue,
    Role::Yellow,
    Role::Blue,
];

/// Placement of a pose: figure transform, the torso and the head frame.
struct Rig {
    p: Pose,
    ws: f64,
    top: f64,
    bottom: f64,
    head: P,
    rot: (f64, f64),
}

impl Body for Rig {
    fn pose(&self) -> &Pose {
        &self.p
    }

    fn ws(&self) -> f64 {
        self.ws
    }

    fn t(&self, q: P) -> P {
        (
            CX + (q.0 - CX) * self.p.sx * ZOOM + self.p.dx,
            GROUND + (q.1 - GROUND) * self.p.sy * ZOOM + self.p.dy,
        )
    }

    fn h(&self, u: f64, v: f64) -> P {
        self.t(self.hf(u, v))
    }

    fn head(&self) -> P {
        self.t(self.head)
    }

    fn left_hand(&self) -> P {
        self.arm(0).2
    }
}

impl Rig {
    fn new(p: &Pose) -> Rig {
        let bottom = GROUND - FOOT - LEGS * p.coil;
        let top = bottom - TORSO;
        Rig {
            p: *p,
            ws: (p.sx + p.sy) / 2.0 * ZOOM,
            top,
            bottom,
            head: (CX + p.lean, top - NECK + p.nod),
            rot: dir(p.tilt),
        }
    }

    /// Head-local coordinates (origin at the head centre, tilted) to figure coordinates.
    fn hf(&self, u: f64, v: f64) -> P {
        let (c, s) = self.rot;
        (self.head.0 + u * c - v * s, self.head.1 + u * s + v * c)
    }

    fn tp(&self, pts: &[P]) -> Vec<P> {
        pts.iter().map(|&q| self.t(q)).collect()
    }

    /// Head-local points to canvas.
    fn hp(&self, pts: &[P]) -> Vec<P> {
        pts.iter().map(|&(u, v)| self.h(u, v)).collect()
    }

    /// Shoulder, elbow, hand and hand direction (degrees) of an arm, figure coordinates.
    fn arm(&self, side: usize) -> (P, P, P, f64) {
        let s = if side == 0 { -1.0 } else { 1.0 };
        let (a, b) = self.p.arms[side];
        let sh = (CX + s * (SHOULDERS - 1.5), self.top + 4.0);
        let (ca, sa) = dir(a);
        let e = (sh.0 + s * UPPER * sa, sh.1 + UPPER * ca);
        let (cb, sb) = dir(a + b);
        let hand = (e.0 + s * FORE * sb, e.1 + FORE * cb);
        (sh, e, hand, if side == 0 { -(a + b) } else { a + b })
    }

    /// The torso's outline in figure points, grown by `g`: round shoulders, a straight hem.
    fn torso(&self, g: f64) -> Vec<P> {
        let (t, b) = (self.top - g, self.bottom + g);
        let (w, h) = (SHOULDERS + g, HEM + g);
        let mut left = bezier(
            (CX - 4.0, t),
            (CX - w + 2.0, t),
            (CX - w, t + 1.0),
            (CX - w, t + 7.0),
            8,
        );
        left.extend(arc((CX - h + 3.0, b - 3.0), 3.0, 180.0, 90.0, 4));
        let right: Vec<P> = left.iter().rev().map(|&(x, y)| (2.0 * CX - x, y)).collect();
        left.extend(right);
        left
    }
}

/// `pts` (canvas) filled with `fill`, edged in ink `w` wide.
fn filled(out: &mut Vec<Shape>, pts: Vec<P>, fill: Role, w: f64) {
    let mut closed = pts.clone();
    closed.push(pts[0]);
    out.push(Shape::Polygon(pts, fill));
    out.push(Shape::Stroke(closed, w, Role::Ink));
}

/// The beard, head-local: from the cheeks under the nose (the moustache's top edge) and down
/// to two tips.
fn beard() -> Vec<P> {
    let half: Vec<P> = [
        (0.0, 5.4),
        (-2.6, 4.6),
        (-6.0, 5.2),
        (-9.6, 2.4),
        (-HEAD_R + 0.4, -1.5),
        (-13.4, 6.0),
        (-13.0, 14.0),
        (-11.0, 21.0),
        (-7.0, 25.5),
        (-3.0, BEARD),
        (0.0, BEARD - 2.0),
    ]
    .into();
    let mut v = half.clone();
    v.extend(half.iter().rev().skip(1).map(|&(u, w)| (-u, w)));
    v.pop();
    v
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
        18.0 * ZOOM * p.sx,
        3.0 * ZOOM * p.sx,
        0.22,
    ));
    // Trouser legs and shoes.
    for s in [-1.0, 1.0] {
        let top = (CX + s * 5.5, r.bottom - 2.0);
        let foot = (CX + s * 6.5, GROUND - FOOT);
        parts::stick(&r, &mut out, &[top, foot], 5.0, Role::Slate);
        let f = r.t((CX + s * 7.5, GROUND - FOOT + 0.6));
        out.push(Shape::Ellipse(
            f,
            (5.0 + EDGE) * ws,
            (FOOT + EDGE) * ws,
            Role::Ink,
        ));
        out.push(Shape::Ellipse(f, 5.0 * ws, FOOT * ws, Role::Hollow));
    }
    // The cardigan: an ink edge, the dark side, the lit front, the button band and pockets.
    out.push(Shape::Polygon(r.tp(&r.torso(EDGE)), Role::Ink));
    out.push(Shape::Polygon(r.tp(&r.torso(0.0)), Role::KnitDark));
    let lit: Vec<P> = r
        .torso(-1.4)
        .into_iter()
        .map(|(x, y)| (x - 0.8, y - 0.8))
        .collect();
    out.push(Shape::Polygon(r.tp(&lit), Role::Knit));
    let band = [(CX + 1.5, r.top + 2.0), (CX + 1.5, r.bottom - 0.6)];
    out.push(Shape::Stroke(r.tp(&band), ink(1.2), Role::KnitDark));
    for i in 0..3 {
        let b = r.t((CX + 3.6, r.top + 14.0 + 4.0 * i as f64));
        out.push(Shape::Disc(b, 1.3 * ws, Role::KnitLight));
    }
    for s in [-1.0, 1.0] {
        let x = CX + s * 7.5;
        let y = r.bottom - 8.0;
        out.push(Shape::Stroke(
            r.tp(&[(x - 3.0, y), (x + 3.0, y)]),
            ink(1.2),
            Role::KnitDark,
        ));
    }
    head(&r, &mut out, retro);
    // Arms in their sleeves, bare hands; the mug in the screen-left hand, what the shared
    // table gives the right one.
    for side in 0..2 {
        let (s, e, hand, hd) = r.arm(side);
        parts::stick(&r, &mut out, &[s, e, hand], ARM, Role::Knit);
        let (hc, hs) = dir(hd);
        let palm = (hand.0 + 1.4 * hs, hand.1 + 1.4 * hc);
        if let (0, Prop::Mug(tilt)) = (side, p.prop) {
            mug(&r, &mut out, palm, tilt, retro);
        }
        out.push(Shape::Disc(r.t(palm), (HAND + EDGE) * ws, Role::Ink));
        out.push(Shape::Disc(r.t(palm), HAND * ws, Role::Skin));
        if side == 1 {
            parts::hand_prop(&r, &mut out, palm, hd, 2.4, retro);
        }
    }
    parts::paper(&r, &mut out, CX + 22.0, 92.0);
    parts::head_prop(&r, &mut out);
    out
}

/// Head, fringe, ears, beard, nose, eyes, glasses and mouth.
fn head(r: &Rig, out: &mut Vec<Shape>, retro: bool) {
    let p = &r.p;
    let ws = r.ws;
    let ink = |w: f64| if retro { w.max(1.2) } else { w } * ws;
    for s in [-1.0, 1.0] {
        let e = r.h(s * (HEAD_R - 0.5), 1.0);
        out.push(Shape::Ellipse(
            e,
            (2.6 + EDGE) * ws,
            (3.6 + EDGE) * ws,
            Role::Ink,
        ));
        out.push(Shape::Ellipse(e, 2.6 * ws, 3.6 * ws, Role::Skin));
        out.push(Shape::Ellipse(e, 1.0 * ws, 1.8 * ws, Role::SkinDark));
    }
    let c = r.h(0.0, 0.0);
    out.push(Shape::Disc(c, (HEAD_R + EDGE) * ws, Role::Ink));
    out.push(Shape::Disc(c, HEAD_R * ws, Role::Skin));
    // The shine of the bald top.
    out.push(Shape::Stroke(
        r.hp(&arc((0.0, 0.0), HEAD_R - 3.0, 215.0, 250.0, 6)),
        ink(1.6),
        Role::White,
    ));
    // The grey fringe above the ears.
    for s in [-1.0, 1.0] {
        let tuft: Vec<P> = [
            (HEAD_R - 2.5, -7.5),
            (HEAD_R + 1.0, -6.0),
            (HEAD_R + 2.6, -3.0),
            (HEAD_R + 1.6, -1.0),
            (HEAD_R + 2.2, 1.0),
            (HEAD_R - 1.0, 0.5),
            (HEAD_R - 2.6, -3.0),
        ]
        .iter()
        .map(|&(u, v)| r.h(s * u, v))
        .collect();
        filled(out, tuft, Role::Beard, ink(1.2));
    }
    // The beard: flat round the mouth, a few grey strands below it.
    filled(out, r.hp(&beard()), Role::Beard, ink(1.4));
    for (u, v0, v1) in [
        (-7.5, 17.5, 22.0),
        (-3.0, 19.5, 25.0),
        (3.0, 19.5, 25.0),
        (7.5, 17.5, 22.0),
    ] {
        out.push(Shape::Stroke(
            r.hp(&[(u, v0), (u * 0.85, v1)]),
            ink(0.9),
            Role::Grey,
        ));
    }
    // The nose, over the moustache.
    let n = r.h(0.0, 2.6);
    out.push(Shape::Ellipse(
        n,
        (3.2 + EDGE) * ws,
        (2.6 + EDGE) * ws,
        Role::Ink,
    ));
    out.push(Shape::Ellipse(n, 3.2 * ws, 2.6 * ws, Role::SkinDark));
    out.push(Shape::Disc(r.h(-1.2, 1.6), 0.8 * ws, Role::Skin));
    parts::eyes(r, out, retro, Role::Skin);
    // Round glasses, slid down the nose by the pose's specs.
    let y = -3.0 + SPECS_DROP * p.specs;
    for s in [-1.0, 1.0] {
        let rim = r.hp(&arc((s * 7.0, y), 6.4, 0.0, 360.0, 32));
        out.push(Shape::Stroke(rim, ink(1.3), Role::Ink));
        out.push(Shape::Stroke(
            r.hp(&[(s * 13.4, y - 1.0), (s * (HEAD_R - 0.3), y - 2.0)]),
            ink(1.2),
            Role::Ink,
        ));
    }
    out.push(Shape::Stroke(
        r.hp(&arc((0.0, y + 0.2), 1.4, 200.0, 340.0, 6)),
        ink(1.2),
        Role::Ink,
    ));
    match p.mouth {
        Mouth::Smile if p.upright() => {}
        m => parts::mouth(out, &|u, v| r.h(u, MOUTH_Y + v), m, ws, retro),
    }
}

/// A mug held round its body at `palm` (figure coordinates), tilted `tilt` degrees clockwise:
/// a yellow mug with a white shine and its handle on the far side.
fn mug(r: &Rig, out: &mut Vec<Shape>, palm: P, tilt: f64, retro: bool) {
    let ws = r.ws;
    let ink = |w: f64| if retro { w.max(1.2) } else { w } * ws;
    let (c, s) = dir(tilt);
    // Mug-local: u across (the handle at u > 0), v down; the palm on the body's near side.
    let m = |u: f64, v: f64| {
        let u = u + 5.5;
        r.t((palm.0 + u * c - v * s, palm.1 + u * s + v * c))
    };
    let handle: Vec<P> = arc((4.6, -0.2), 2.6, -80.0, 80.0, 8)
        .into_iter()
        .map(|(u, v)| m(u, v))
        .collect();
    out.push(Shape::Stroke(
        handle.clone(),
        ink(1.6) + 2.0 * EDGE * ws,
        Role::Ink,
    ));
    out.push(Shape::Stroke(handle, ink(1.6), Role::Yellow));
    let body = vec![m(-4.5, -4.8), m(4.5, -4.8), m(4.5, 4.8), m(-4.5, 4.8)];
    filled(out, body, Role::Yellow, 2.0 * EDGE * ws);
    out.push(Shape::Stroke(
        vec![m(2.4, -3.0), m(2.4, 3.0)],
        ink(1.2),
        Role::White,
    ));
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

/// The mouth pictures in the cell: [`parts::mouth_picture`] on the beard.
pub fn mouth_shapes(t: u8, retro: bool) -> Vec<Shape> {
    parts::mouth_picture(t, retro, Role::Beard, ZOOM, MOUTH)
}

/// The tray icon: the head with its glasses and the top of the beard, from `origin` at `k`
/// pixels per unit.
pub fn icon_view(_retro: bool) -> (P, f64) {
    let r = Rig::new(&REST);
    let c = r.t((r.head.0, r.head.1 + 2.0));
    let side = 2.0 * (HEAD_R + 5.0) * ZOOM;
    ((c.0 - side / 2.0, c.1 - side / 2.0), 32.0 / side)
}
