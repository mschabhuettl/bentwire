//! Blink's vector rig: a text cursor seen from the front, a tall rounded block in terminal
//! green. The block carries the face (eyes and brows in its upper half, the mouth below);
//! thin arms end in white gloves, two short legs stand on round feet. The pose's blank
//! leaves the block hollow (the cursor blinked off), its beam narrows the block to an I-beam
//! with bars on top and at the bottom; while it writes (`Prop::Paper`) the typed characters
//! stand on its left, and its processing gear is a text spinner. Every measure is in canvas
//! units of the 128 x 128 canvas, y down, before [`ZOOM`].

use crate::own::parts::{self, Body, EDGE};
use crate::own::pose::{Mouth, Pose, Prop, REST, arc, dir};
use crate::own::raster::{P, Role, Shape};

const CX: f64 = 64.0;
const GROUND: f64 = 118.0;
/// The block: half its width, its height and the corner radius.
const HALF: f64 = 13.0;
const TALL: f64 = 45.0;
const CORNER: f64 = 5.0;
/// The I-beam: half the stem's width and the height of its bars.
const STEM: f64 = 4.5;
const BAR: f64 = 6.0;
/// Leg length (times the pose's coil) from the bottom of the block to the feet.
const LEGS: f64 = 5.0;
const FOOT: f64 = 2.6;
/// Head frame (eyes, brows, mouth): its centre below the top of the block.
const HEAD_Y: f64 = 15.0;
/// Mouth centre below the head centre (head-local).
const MOUTH_Y: f64 = 12.5;
/// As an I-beam the face sits this much lower, its brows clear of the top bar, and the
/// mouth this much nearer the eyes.
const BEAM_DROP: f64 = 8.0;
const BEAM_MOUTH: f64 = 4.0;
/// Arm widths and lengths; the shoulders below the top of the block.
const ARM: f64 = 2.2;
const UPPER: f64 = 9.0;
const FORE: f64 = 8.0;
const SHOULDER_Y: f64 = 27.0;
/// Typed characters: advance (canvas pixels), the left edge of the prompt and the line's
/// baseline above the ground (whole pixels). The cursor moves one advance on with each
/// character, so the gap between the line and its arm stays the same.
pub const ADVANCE: f64 = 8.0;
const TEXT_X: f64 = 11.0;
const BASELINE: f64 = 13.0;
/// What it types: a prompt, then these characters one by one.
const TYPED: &str = "make";
/// Mouth picture cell (mouth sheet).
pub const MOUTH: [u32; 2] = [16, 12];
/// The whole figure is drawn this much larger than the measures above.
const ZOOM: f64 = 1.45;

/// Blink's colours; the retro palette is this list in order, after the transparent index 0.
pub const ROLES: [Role; 11] = [
    Role::Ink,
    Role::PhosphorDark,
    Role::Phosphor,
    Role::PhosphorLight,
    Role::White,
    Role::MouthDark,
    Role::Tongue,
    Role::Yellow,
    Role::Blue,
    Role::Slate,
    Role::SlateLight,
];

/// Placement of a pose: figure transform, the block's corners and the head frame.
struct Rig {
    p: Pose,
    ws: f64,
    top: f64,
    bottom: f64,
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
        let top = bottom - TALL;
        Rig {
            p: *p,
            ws: (p.sx + p.sy) / 2.0 * ZOOM,
            top,
            bottom,
            head: (
                CX + 0.5 * p.lean,
                top + HEAD_Y + 0.6 * p.nod + BEAM_DROP * p.beam,
            ),
            rot: dir(p.tilt),
            rock: dir(p.rock),
        }
    }

    /// Head-local coordinates (origin at the head centre, tilted) to figure coordinates.
    fn hf(&self, u: f64, v: f64) -> P {
        let (c, s) = self.rot;
        (self.head.0 + u * c - v * s, self.head.1 + u * s + v * c)
    }

    /// Half the width of the block where the arms sit: narrower as an I-beam.
    fn half(&self) -> f64 {
        HALF + (STEM - HALF) * self.p.beam
    }

    /// Shoulder, elbow, hand and hand direction (degrees) of an arm, figure coordinates.
    fn arm(&self, side: usize) -> (P, P, P, f64) {
        let s = if side == 0 { -1.0 } else { 1.0 };
        let (a, b) = self.p.arms[side];
        let sh = (CX + s * (self.half() - 1.0), self.top + SHOULDER_Y);
        let (ca, sa) = dir(a);
        let e = (sh.0 + s * UPPER * sa, sh.1 + UPPER * ca);
        let (cb, sb) = dir(a + b);
        let hand = (e.0 + s * FORE * sb, e.1 + FORE * cb);
        (sh, e, hand, if side == 0 { -(a + b) } else { a + b })
    }

    /// An ink-edged stroke along figure points.
    fn stroke(&self, out: &mut Vec<Shape>, pts: &[P], w: f64, core: Role) {
        parts::stick(self, out, pts, w, core);
    }

    fn tp(&self, pts: Vec<P>) -> Vec<P> {
        pts.into_iter().map(|q| self.t(q)).collect()
    }

    /// The block's outline in figure points: a rounded block, or on the way to the I-beam a
    /// stem between two bars.
    fn outline(&self, grow: f64) -> Vec<Vec<P>> {
        let (top, bottom) = (self.top - grow, self.bottom + grow);
        let half = self.half() + grow;
        let mut parts = vec![rrect(CX - half, top, CX + half, bottom, CORNER + grow)];
        let (w, h) = (HALF + grow, BAR * self.p.beam + 2.0 * grow);
        if self.p.beam > 0.0 && h > 0.0 {
            let r = (2.0 + grow).max(0.0);
            parts.push(rrect(CX - w, top, CX + w, top + h, r));
            parts.push(rrect(CX - w, bottom - h, CX + w, bottom, r));
        }
        parts
    }
}

/// A rounded rectangle (corner radius `r`) as a closed point list, clockwise from the top
/// left.
fn rrect(x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> Vec<P> {
    let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
    let mut v = arc((x0 + r, y0 + r), r, 180.0, 270.0, 5);
    v.extend(arc((x1 - r, y0 + r), r, 270.0, 360.0, 5));
    v.extend(arc((x1 - r, y1 - r), r, 0.0, 90.0, 5));
    v.extend(arc((x0 + r, y1 - r), r, 90.0, 180.0, 5));
    v
}

/// A typed character as a pixel font: rows from the top of an ascender (row 0) down to the
/// baseline (row 8), `X` a lit canvas pixel.
fn glyph(c: char) -> &'static [&'static str] {
    match c {
        '>' => &["", "", "XX", ".XX", "..XX", "...XX", "..XX", ".XX", "XX"],
        'm' => &[
            "", "", "", "XXX.XX", "X..X..X", "X..X..X", "X..X..X", "X..X..X", "X..X..X",
        ],
        'a' => &[
            "", "", "", ".XXX", "....X", ".XXXX", "X...X", "X..XX", ".XX.X",
        ],
        'k' => &["X", "X", "X", "X..X", "X.X", "XX", "X.X", "X..X", "X...X"],
        'e' => &["", "", "", ".XXX", "X...X", "XXXXX", "X", "X...X", ".XXX"],
        _ => &[],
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
    if let Prop::Paper(n) = p.prop {
        typed(&mut out, n);
    }
    // Legs and feet.
    for s in [-1.0, 1.0] {
        let top = (CX + s * 6.0, r.bottom - 2.0);
        let foot = (CX + s * 8.0, GROUND - FOOT + 0.4);
        r.stroke(&mut out, &[top, foot], 2.6, Role::Slate);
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
    // The block: an ink edge round its parts, then the dark side and the lit face, or, blank,
    // only its edge.
    if p.blank >= 0.5 {
        for part in r.outline(0.0) {
            let mut c = r.tp(part);
            c.push(c[0]);
            out.push(Shape::Stroke(c.clone(), (2.0 + 2.0 * EDGE) * ws, Role::Ink));
            out.push(Shape::Stroke(c, 2.0 * ws, Role::Phosphor));
        }
    } else {
        for part in r.outline(EDGE) {
            out.push(Shape::Polygon(r.tp(part), Role::Ink));
        }
        for part in r.outline(0.0) {
            out.push(Shape::Polygon(r.tp(part), Role::PhosphorDark));
        }
        for part in r.outline(-1.4) {
            let lit = part.iter().map(|&(x, y)| (x - 0.8, y - 0.8)).collect();
            out.push(Shape::Polygon(r.tp(lit), Role::Phosphor));
        }
        // A highlight down the left edge.
        let x = CX - r.half() + 2.6;
        let top = r.top + CORNER + 1.0 + BAR * p.beam;
        out.push(Shape::Stroke(
            r.tp(vec![(x, top), (x, top + 9.0)]),
            ink(1.6),
            Role::PhosphorLight,
        ));
    }
    face(&r, &mut out, retro);
    // Arms with gloves.
    for side in 0..2 {
        let (s, e, hand, hd) = r.arm(side);
        r.stroke(&mut out, &[s, e, hand], ARM, Role::Slate);
        let (hc, hs) = dir(hd);
        let glove = (hand.0 + 1.4 * hs, hand.1 + 1.4 * hc);
        out.push(Shape::Disc(r.t(glove), (2.6 + EDGE) * ws, Role::Ink));
        out.push(Shape::Disc(r.t(glove), 2.6 * ws, Role::White));
    }
    match p.prop {
        // The gear of processing is a text spinner: | / - \ on its 45-degree steps.
        Prop::Gear(g) => {
            let a = (g / 11.25).round() * 45.0;
            let (c, s) = dir(a);
            let m = r.head();
            let m = (m.0 + 22.0 * ws, m.1 - 14.0 * ws);
            let l = 6.0 * ws;
            let bar = vec![(m.0 - l * s, m.1 + l * c), (m.0 + l * s, m.1 - l * c)];
            out.push(Shape::Stroke(bar.clone(), 2.4 * ws + 2.0 * EDGE, Role::Ink));
            out.push(Shape::Stroke(bar, 2.4 * ws, Role::Phosphor));
        }
        // The I-beam is the search; no magnifier.
        Prop::Lens => {}
        _ => parts::head_prop(&r, &mut out),
    }
    out
}

/// The prompt and the first `n` characters of [`TYPED`] on a dark line left of the cursor,
/// at fixed whole pixels of the canvas (the cursor moves on, the text stays): light pixel
/// glyphs, legible at 1x, a clear gap before the cursor's arm.
fn typed(out: &mut Vec<Shape>, n: u8) {
    let line: Vec<char> = std::iter::once('>')
        .chain(TYPED.chars().take(n as usize))
        .collect();
    let right = TEXT_X + ADVANCE * (line.len() as f64 - 1.0) + 7.0;
    let top = GROUND - BASELINE - 9.0;
    out.push(Shape::Polygon(
        rect(
            TEXT_X - 2.0,
            top - 2.0,
            right + 2.0,
            GROUND - BASELINE + 2.0,
        ),
        Role::Ink,
    ));
    for (i, c) in line.into_iter().enumerate() {
        let x = TEXT_X + ADVANCE * i as f64;
        for (row, bits) in glyph(c).iter().enumerate() {
            let y = top + row as f64;
            // Each run of lit pixels in a row as one rectangle.
            let mut col = 0;
            for run in bits.split('.') {
                if !run.is_empty() {
                    let x0 = x + col as f64;
                    out.push(Shape::Polygon(
                        rect(x0, y, x0 + run.len() as f64, y + 1.0),
                        Role::PhosphorLight,
                    ));
                }
                col += run.len() + 1;
            }
        }
    }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P> {
    vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

fn face(r: &Rig, out: &mut Vec<Shape>, retro: bool) {
    let p = &r.p;
    parts::eyes(r, out, retro, Role::Phosphor);
    match p.mouth {
        Mouth::Smile if p.upright() => {}
        m => {
            let y = MOUTH_Y - BEAM_MOUTH * p.beam;
            parts::mouth(out, &|u, v| r.h(u, y + v), m, r.ws, retro)
        }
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

/// The mouth pictures in the cell: [`parts::mouth_picture`] on the block.
pub fn mouth_shapes(t: u8, retro: bool) -> Vec<Shape> {
    parts::mouth_picture(t, retro, Role::Phosphor, ZOOM, MOUTH)
}

/// The tray icon: the block and its face, from `origin` at `k` pixels per unit.
pub fn icon_view(retro: bool) -> (P, f64) {
    let r = Rig::new(&REST);
    let c = r.t((CX, r.top + 22.0));
    let side = 56.0 * ZOOM;
    // Retro: a third of a pixel lower, so the hard-edged eyes and smile keep whole pixels.
    let dy = if retro { 0.33 } else { 0.0 };
    ((c.0 - side / 2.0, c.1 + dy - side / 2.0), 32.0 / side)
}
