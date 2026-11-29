//! Floppy's vector rig: a 3.5 inch floppy disk seen from the front, standing on two short
//! legs. A blue shell with one cut corner carries the metal shutter at the top, the face
//! (eyes and brows on the shell, the mouth on the label) and the paper label at the bottom,
//! with a line of text on it and the write-protect windows beside it; thin arms end in white
//! gloves. The whole disk is the head: lean, nod and tilt move all of it. The pose's
//! `shutter` slides the shutter open and shows the magnetic disc behind it; while it writes
//! (`Prop::Paper`) the drive head steps across the disc instead of a pencil on paper. Every
//! measure is in canvas units of the 128 x 128 canvas, y down, before [`ZOOM`].

use crate::own::parts::{self, Body, EDGE};
use crate::own::pose::{Mouth, Pose, Prop, REST, arc, dir};
use crate::own::raster::{P, Role, Shape};

const CX: f64 = 64.0;
const GROUND: f64 = 118.0;
/// Leg length (times the pose's coil) from the bottom of the shell to the feet.
const LEGS: f64 = 5.0;
const FOOT: f64 = 2.6;
/// The shell, head-local (origin at the face centre): half its width, top and bottom, the
/// corner radius and the cut corner (top right).
const HALF: f64 = 18.0;
const TOP: f64 = -25.0;
const BOTTOM: f64 = 28.0;
const CORNER: f64 = 2.0;
const CUT: f64 = 5.0;
/// The shutter: left and right edge closed, its bottom; how far it slides open (to the left,
/// away from the cut corner); the window in the shell behind it (left, right, top, bottom).
/// The shutter's own window lies over the shell's when it is open.
const PLATE: (f64, f64) = (-6.0, 11.0);
const PLATE_BOTTOM: f64 = -15.5;
const SLIDE: f64 = -9.0;
const SLOT: (f64, f64, f64, f64) = (-8.5, -2.5, -23.0, -17.5);
/// The label: left, right and top edge (it ends a little above the shell's bottom).
const LABEL: (f64, f64, f64) = (-13.5, 13.5, 6.0);
/// Mouth centre below the face centre (head-local).
const MOUTH_Y: f64 = 12.5;
/// Arm width and lengths; the shoulders below the face centre.
const ARM: f64 = 2.2;
const UPPER: f64 = 9.0;
const FORE: f64 = 8.0;
const SHOULDER_Y: f64 = 6.0;
/// The label's line of text and where it starts on the label (canvas pixels from the face
/// centre at rest; the text keeps whole pixels on the rest pose).
const TEXT: &str = "BACKUP";
const TEXT_AT: (f64, f64) = (-12.0, 25.0);
/// Mouth picture cell (mouth sheet).
pub const MOUTH: [u32; 2] = [16, 12];
/// The whole figure is drawn this much larger than the measures above.
const ZOOM: f64 = 1.3;

/// Floppy's colours; the retro palette is this list in order, after the transparent index 0.
pub const ROLES: [Role; 15] = [
    Role::Ink,
    Role::DiskDark,
    Role::Disk,
    Role::DiskLight,
    Role::Face,
    Role::White,
    Role::Grey,
    Role::SlateLight,
    Role::Slate,
    Role::Hollow,
    Role::Hands,
    Role::MouthDark,
    Role::Tongue,
    Role::Yellow,
    Role::Blue,
];

/// Placement of a pose: figure transform and the head frame (the whole shell).
struct Rig {
    p: Pose,
    ws: f64,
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
        Rig {
            p: *p,
            ws: (p.sx + p.sy) / 2.0 * ZOOM,
            head: (CX + p.lean, bottom - BOTTOM + p.nod),
            rot: dir(p.tilt),
        }
    }

    /// Head-local coordinates (origin at the face centre, tilted) to figure coordinates.
    fn hf(&self, u: f64, v: f64) -> P {
        let (c, s) = self.rot;
        (self.head.0 + u * c - v * s, self.head.1 + u * s + v * c)
    }

    /// Head-local points to canvas.
    fn hp(&self, pts: &[P]) -> Vec<P> {
        pts.iter().map(|&(u, v)| self.h(u, v)).collect()
    }

    /// Shoulder, elbow, hand and hand direction (degrees) of an arm, figure coordinates.
    fn arm(&self, side: usize) -> (P, P, P, f64) {
        let s = if side == 0 { -1.0 } else { 1.0 };
        let (a, b) = self.p.arms[side];
        let sh = self.hf(s * (HALF - 1.0), SHOULDER_Y);
        let (ca, sa) = dir(a);
        let e = (sh.0 + s * UPPER * sa, sh.1 + UPPER * ca);
        let (cb, sb) = dir(a + b);
        let hand = (e.0 + s * FORE * sb, e.1 + FORE * cb);
        (sh, e, hand, if side == 0 { -(a + b) } else { a + b })
    }
}

/// The shell's outline, head-local, grown by `g`: rounded corners, the top right one cut.
fn shell(g: f64) -> Vec<P> {
    let (x0, y0, x1, y1) = (-HALF - g, TOP - g, HALF + g, BOTTOM + g);
    let r = CORNER + g;
    let mut v = arc((x0 + r, y0 + r), r, 180.0, 270.0, 4);
    // The cut corner: the bevel's ends moved out along the edges by the growth.
    let k = g * (std::f64::consts::SQRT_2 - 1.0);
    v.push((x1 - CUT + k, y0));
    v.push((x1, y0 + CUT - k));
    v.extend(arc((x1 - r, y1 - r), r, 0.0, 90.0, 4));
    v.extend(arc((x0 + r, y1 - r), r, 90.0, 180.0, 4));
    v
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P> {
    vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

/// The label's letters as a 3 x 5 pixel font, `X` a lit pixel.
fn glyph(c: char) -> [&'static str; 5] {
    match c {
        'B' => ["XX.", "X.X", "XX.", "X.X", "XX."],
        'A' => [".X.", "X.X", "XXX", "X.X", "X.X"],
        'C' => [".XX", "X..", "X..", "X..", ".XX"],
        'K' => ["X.X", "X.X", "XX.", "X.X", "X.X"],
        'U' => ["X.X", "X.X", "X.X", "X.X", "XXX"],
        'P' => ["XX.", "X.X", "XX.", "X..", "X.."],
        _ => ["...", "...", "...", "...", "..."],
    }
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
        17.0 * ZOOM * p.sx,
        3.0 * ZOOM * p.sx,
        0.22,
    ));
    // Legs and feet.
    for s in [-1.0, 1.0] {
        let top = r.hf(s * 7.0, BOTTOM - 1.0);
        let foot = (CX + s * 8.0, GROUND - FOOT + 0.4);
        parts::stick(&r, &mut out, &[top, foot], 2.6, Role::Slate);
        let f = r.t(foot);
        out.push(Shape::Ellipse(
            f,
            (4.4 + EDGE) * ws,
            (FOOT + EDGE) * ws,
            Role::Ink,
        ));
        out.push(Shape::Ellipse(f, 4.4 * ws, FOOT * ws, Role::Slate));
        out.push(Shape::Ellipse(
            r.t((foot.0 - 1.2, foot.1 - 0.8)),
            1.8 * ws,
            0.9 * ws,
            Role::SlateLight,
        ));
    }
    // The shell: an ink edge, the dark side, the lit front and a highlight down the left.
    out.push(Shape::Polygon(r.hp(&shell(EDGE)), Role::Ink));
    out.push(Shape::Polygon(r.hp(&shell(0.0)), Role::DiskDark));
    let lit: Vec<P> = shell(-1.4)
        .into_iter()
        .map(|(u, v)| (u - 0.8, v - 0.8))
        .collect();
    out.push(Shape::Polygon(r.hp(&lit), Role::Disk));
    out.push(Shape::Stroke(
        r.hp(&[(-HALF + 2.6, TOP + 5.0), (-HALF + 2.6, TOP + 14.0)]),
        ink(1.6),
        Role::DiskLight,
    ));
    shutter(&r, &mut out, retro);
    label(&r, &mut out, retro);
    face(&r, &mut out, retro);
    // Arms with gloves; the magnifier in the screen-right hand (no paper: writing is the
    // drive head on the disc).
    for side in 0..2 {
        let (s, e, hand, hd) = r.arm(side);
        parts::stick(&r, &mut out, &[s, e, hand], ARM, Role::Slate);
        let (hc, hs) = dir(hd);
        let glove = (hand.0 + 1.4 * hs, hand.1 + 1.4 * hc);
        out.push(Shape::Disc(r.t(glove), (2.6 + EDGE) * ws, Role::Ink));
        out.push(Shape::Disc(r.t(glove), 2.6 * ws, Role::White));
        if side == 1 && p.prop == Prop::Lens {
            parts::hand_prop(&r, &mut out, glove, hd, 2.0, retro);
        }
    }
    parts::head_prop(&r, &mut out);
    out
}

/// The metal shutter, slid open by the pose's `shutter`: closed, its window shows the shell;
/// open, it lies over the shell's window and shows the brown disc, and while it writes the
/// drive head on it.
fn shutter(r: &Rig, out: &mut Vec<Shape>, retro: bool) {
    let p = &r.p;
    let ws = r.ws;
    let ink = |w: f64| if retro { w.max(1.2) } else { w } * ws;
    let off = SLIDE * p.shutter;
    let (x0, x1) = (PLATE.0 + off, PLATE.1 + off);
    let plate = r.hp(&rect(x0, TOP - 0.6, x1, PLATE_BOTTOM));
    let mut closed = plate.clone();
    closed.push(plate[0]);
    out.push(Shape::Polygon(plate, Role::Grey));
    out.push(Shape::Stroke(closed, ink(1.2), Role::Ink));
    // The shutter's window: the slot's width, `SLIDE` beside it when closed.
    let (s0, s1, sy0, sy1) = SLOT;
    let (w0, w1) = (s0 - SLIDE + off, s1 - SLIDE + off);
    out.push(Shape::Polygon(
        r.hp(&rect(w0, sy0, w1, sy1)),
        Role::DiskDark,
    ));
    let (o0, o1) = (w0.max(s0), w1.min(s1));
    if o1 > o0 {
        out.push(Shape::Polygon(r.hp(&rect(o0, sy0, o1, sy1)), Role::Hollow));
        if let Prop::Paper(n) = p.prop {
            // The drive head, a step further on with each line written.
            let x = s0 + 0.4 + 0.8 * n as f64;
            if x >= o0 && x + 1.2 <= o1 {
                out.push(Shape::Polygon(
                    r.hp(&rect(x, sy0, x + 1.2, sy1)),
                    Role::SlateLight,
                ));
            }
        }
    }
    let mut edge = r.hp(&rect(w0, sy0, w1, sy1));
    edge.push(edge[0]);
    out.push(Shape::Stroke(edge, ink(0.8), Role::Ink));
}

/// The paper label with its line of text, and the write-protect windows beside it.
fn label(r: &Rig, out: &mut Vec<Shape>, retro: bool) {
    let ws = r.ws;
    let ink = |w: f64| if retro { w.max(1.2) } else { w } * ws;
    let (l0, l1, lt) = LABEL;
    let lb = BOTTOM - 2.0;
    let paper = r.hp(&rect(l0, lt, l1, lb));
    let mut closed = paper.clone();
    closed.push(paper[0]);
    out.push(Shape::Polygon(paper, Role::Face));
    out.push(Shape::Stroke(closed, ink(1.0), Role::Ink));
    // The text: one canvas pixel per font pixel on the rest pose, so it starts at whole
    // pixels there.
    let rest = Rig::new(&REST);
    let c = rest.t(rest.head);
    let px = 1.0 / ZOOM;
    let at = (
        ((c.0 + TEXT_AT.0).round() - c.0) / ZOOM,
        ((c.1 + TEXT_AT.1).round() - c.1) / ZOOM,
    );
    for (i, ch) in TEXT.chars().enumerate() {
        for (row, bits) in glyph(ch).iter().enumerate() {
            let y = at.1 + row as f64 * px;
            for (col, b) in bits.chars().enumerate() {
                if b == 'X' {
                    let x = at.0 + (4 * i + col) as f64 * px;
                    out.push(Shape::Polygon(
                        r.hp(&rect(x, y, x + px, y + px)),
                        Role::Hands,
                    ));
                }
            }
        }
    }
    // The write-protect windows in the bottom corners.
    for s in [-1.0, 1.0] {
        let x = s * (HALF - 2.4);
        out.push(Shape::Polygon(
            r.hp(&rect(x - 1.1, BOTTOM - 5.0, x + 1.1, BOTTOM - 2.8)),
            Role::Ink,
        ));
    }
}

fn face(r: &Rig, out: &mut Vec<Shape>, retro: bool) {
    let p = &r.p;
    parts::eyes(r, out, retro, Role::Disk);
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

/// The mouth pictures in the cell: [`parts::mouth_picture`] on the label.
pub fn mouth_shapes(t: u8, retro: bool) -> Vec<Shape> {
    parts::mouth_picture(t, retro, Role::Face, ZOOM, MOUTH)
}

/// The tray icon: the face with the shutter above it, from `origin` at `k` pixels per unit.
pub fn icon_view(_retro: bool) -> (P, f64) {
    let r = Rig::new(&REST);
    let c = r.t((r.head.0, r.head.1 - 2.0));
    let side = 2.0 * (HALF + 2.0) * ZOOM;
    ((c.0 - side / 2.0, c.1 - side / 2.0), 32.0 / side)
}
