//! Core scene to surfaces: pixel buffers, input regions and the compositor requests a
//! Wayland backend makes for them (B-WL-2, B-WL-6, B-WL-8, B-WL-9). Shared by the
//! Wayland backend and the headless trace.

use crate::library::{self, Library};
use bentwire_core::api::{MenuEntry, OutputInfo, Scene, Surface as CoreSurface};
use bentwire_render::balloon::{self, agent_balloon_region, office_balloon_region, window_canvas};
use bentwire_render::canvas::{Rect, Region, RgbaImage};
use bentwire_render::font::Fonts;
use bentwire_render::menu::{MenuGeometry, draw_menu, menu_layout, submenu_scene};
use bentwire_render::picture::{picture_buffer, smooth};
use bentwire_render::theme::Theme;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// One surface's contents. `argb` is wl_shm ARGB8888 premultiplied (little-endian
/// B, G, R, A) at `scale` times the logical size.
#[derive(Clone, Debug, PartialEq)]
pub struct Buf {
    pub w: u32,
    pub h: u32,
    pub scale: u32,
    pub argb: Vec<u8>,
    /// Logical, surface-relative.
    pub input: Vec<Rect>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CharSurface {
    pub x: i32,
    pub y: i32,
    /// Fractional output scale: shown through a viewport (B-WL-6).
    pub viewport: bool,
    /// Origin of the output the surface is on; margins are relative to it (B-WL-2).
    pub origin: (i32, i32),
    pub output: Option<u32>,
    pub dragging: bool,
    /// The character has `hidpi` sheets (B-WL-6: an exact buffer averages, else it keeps
    /// whole pixels).
    pub hidpi: bool,
    pub buf: Buf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BalloonSurface {
    pub office: bool,
    /// Global logical window position.
    pub x: i32,
    pub y: i32,
    pub buf: Buf,
    pub region: Region,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuSurface {
    pub x: i32,
    pub y: i32,
    pub buf: Buf,
    pub geometry: MenuGeometry,
    pub entries: Vec<MenuEntry>,
    /// A submenu: its parent item, relative to the parent menu (B-WL-9 positioner).
    pub anchor: Option<Rect>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rendered {
    pub character: Option<CharSurface>,
    /// Agent balloon (index 0) and Office balloon (index 1, stacked above).
    pub balloons: [Option<BalloonSurface>; 2],
    pub menu: Option<MenuSurface>,
    /// The open submenu (B-SCALE-1 Size), a popup of the menu.
    pub submenu: Option<MenuSurface>,
    pub keyboard: bool,
}

pub fn scale_of(outputs: &[OutputInfo], id: Option<u32>) -> (u32, bool) {
    let s = outputs
        .iter()
        .find(|o| Some(o.id) == id)
        .or(outputs.first())
        .map(|o| o.scale)
        .unwrap_or(1.0);
    (bentwire_render::scene::buffer_scale(s), s.fract() != 0.0)
}

/// The character picture at buffer scale `k` and the scene's size factor (B-SCALE-1):
/// at `k` or at `k` times the factor, see [`library::density`]. With smooth edges
/// (B-SMOOTH-1) it is composed at [`library::smooth_density`] and reduced to that by
/// [`smooth`] (thin lines fitted to the grid, then a box filter).
/// The buffer maps it to the surface (logical size times `k`) by nearest neighbour.
pub fn character_picture(scene: &Scene, lib: &Library, k: u32) -> Option<RgbaImage> {
    let ch = scene.character.as_ref()?;
    let c = lib.get(&ch.id)?;
    let d = library::density(c, k, ch.scale);
    Some(
        match ch.smooth.then(|| library::smooth_density(c, d)).flatten() {
            Some(s) => smooth(&library::picture(c, &ch.picture, s), s / d),
            None => library::picture(c, &ch.picture, d),
        },
    )
}

/// B-WL-6, wp_fractional_scale_v1: the buffer size for logical size `w` x `h` at the
/// preferred scale `n`/120, rounded half away from zero as the protocol says.
pub fn exact_size(w: u32, h: u32, n: u32) -> (u32, u32) {
    let r = |v: u32| ((v as u64 * n as u64 + 60) / 120) as u32;
    (r(w), r(h))
}

/// B-WL-6: `b` (premultiplied ARGB8888 at its buffer scale) resampled to `tw` x `th`
/// device pixels, buffer scale 1. `average`: each target pixel is the area-weighted mean
/// of the source pixels it covers (vector characters); else the source pixel under its
/// centre (bitmap characters keep whole pixels and their colours).
pub fn resample(b: &Buf, tw: u32, th: u32, average: bool) -> Buf {
    let (sw, sh) = ((b.w * b.scale) as usize, (b.h * b.scale) as usize);
    let (tw_, th_) = (tw as usize, th as usize);
    let mut out = vec![0u8; tw_ * th_ * 4];
    if sw > 0 && sh > 0 && tw > 0 && th > 0 {
        if average {
            // Separable box filter: per target index the source span [a, b) in source
            // pixels, as (first index, weights).
            let spans = |n: usize, t: usize| -> Vec<(usize, Vec<f32>)> {
                (0..t)
                    .map(|i| {
                        let a = i as f64 * n as f64 / t as f64;
                        let z = (i + 1) as f64 * n as f64 / t as f64;
                        let first = a.floor() as usize;
                        let last = (z.ceil() as usize).min(n);
                        let w = (first..last)
                            .map(|j| ((z.min(j as f64 + 1.0) - a.max(j as f64)) / (z - a)) as f32)
                            .collect();
                        (first, w)
                    })
                    .collect()
            };
            let (xs, ys) = (spans(sw, tw_), spans(sh, th_));
            // Rows first: sh x tw, then columns.
            let mut mid = vec![0f32; sh * tw_ * 4];
            for y in 0..sh {
                for (x, (x0, wx)) in xs.iter().enumerate() {
                    for (k, w) in wx.iter().enumerate() {
                        let p = (y * sw + x0 + k) * 4;
                        for c in 0..4 {
                            mid[(y * tw_ + x) * 4 + c] += w * b.argb[p + c] as f32;
                        }
                    }
                }
            }
            for (y, (y0, wy)) in ys.iter().enumerate() {
                for x in 0..tw_ {
                    let mut acc = [0f32; 4];
                    for (k, w) in wy.iter().enumerate() {
                        let p = ((y0 + k) * tw_ + x) * 4;
                        for c in 0..4 {
                            acc[c] += w * mid[p + c];
                        }
                    }
                    for c in 0..4 {
                        out[(y * tw_ + x) * 4 + c] = acc[c].round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        } else {
            for y in 0..th_ {
                let sy = ((2 * y + 1) * sh / (2 * th_)).min(sh - 1);
                for x in 0..tw_ {
                    let sx = ((2 * x + 1) * sw / (2 * tw_)).min(sw - 1);
                    let p = (sy * sw + sx) * 4;
                    out[(y * tw_ + x) * 4..][..4].copy_from_slice(&b.argb[p..p + 4]);
                }
            }
        }
    }
    Buf {
        w: tw,
        h: th,
        scale: 1,
        argb: out,
        input: b.input.clone(),
    }
}

/// B-WL-7: when `scene` differs from `last` only in the character's position (a drag),
/// `drawn` (the surfaces rendered for `last`) moved there, without drawing the picture
/// again at the buffer scale.
pub fn moved(last: Option<&Scene>, scene: &Scene, drawn: &Rendered) -> Option<Rendered> {
    let (l, c) = (last?.character.as_ref()?, scene.character.as_ref()?);
    let mut same = scene.clone();
    let sc = same.character.as_mut()?;
    (sc.x, sc.y) = (l.x, l.y);
    if Some(&same) != last {
        return None;
    }
    let mut r = drawn.clone();
    let rc = r.character.as_mut()?;
    (rc.x, rc.y) = (c.x, c.y);
    Some(r)
}

pub fn render(scene: &Scene, lib: &Library, fonts: &Fonts, theme: Option<&Theme>) -> Rendered {
    let mut r = Rendered::default();
    let Some(ch) = scene.character.as_ref().filter(|c| c.mapped) else {
        return r;
    };
    let (k, viewport) = scale_of(&scene.outputs, ch.output);
    let pic = character_picture(scene, lib, k)
        .unwrap_or_else(|| RgbaImage::new(ch.width * k, ch.height * k));
    let sb = picture_buffer(&pic, ch.width, ch.height, k);
    r.keyboard = ch.keyboard_on_demand;
    r.character = Some(CharSurface {
        x: ch.x,
        y: ch.y,
        viewport,
        origin: scene
            .outputs
            .iter()
            .find(|o| Some(o.id) == ch.output)
            .map(|o| (o.rect.x, o.rect.y))
            .unwrap_or((0, 0)),
        output: ch.output,
        dragging: ch.dragging,
        hidpi: lib
            .get(&ch.id)
            .is_some_and(|c| c.manifest.sheets.iter().any(|s| !s.hidpi.is_empty())),
        buf: Buf {
            w: ch.width,
            h: ch.height,
            scale: k,
            argb: sb.data,
            input: sb.input_region,
        },
    });
    let mk_balloon = |office: bool,
                      window: bentwire_core::api::Rect,
                      region: Region,
                      c: bentwire_render::canvas::Canvas| BalloonSurface {
        office,
        x: window.x,
        y: window.y,
        buf: Buf {
            w: window.w as u32,
            h: window.h as u32,
            scale: k,
            argb: c.to_argb8888(),
            input: region.offset(-window.x, -window.y).rects(),
        },
        region,
    };
    if let Some(b) = &scene.office_balloon {
        let mut c = window_canvas(b.window, k);
        balloon::draw_office_balloon(&mut c, k, fonts, theme, b);
        r.balloons[1] = Some(mk_balloon(true, b.window, office_balloon_region(b), c));
    }
    if let Some(b) = &scene.agent_balloon {
        let mut c = window_canvas(b.window, k);
        balloon::draw_agent_balloon(&mut c, k, fonts, b);
        r.balloons[0] = Some(mk_balloon(false, b.window, agent_balloon_region(b), c));
    }
    let menu = |m: &bentwire_core::api::MenuScene, anchor: Option<Rect>| {
        let g = menu_layout(fonts, &m.entries);
        let mut c = bentwire_render::canvas::Canvas::new(g.width as u32 * k, g.height as u32 * k);
        c.origin = (m.x * k as i32, m.y * k as i32);
        draw_menu(&mut c, k, fonts, m);
        MenuSurface {
            x: m.x,
            y: m.y,
            buf: Buf {
                w: g.width as u32,
                h: g.height as u32,
                scale: k,
                argb: c.to_argb8888(),
                input: vec![Rect::new(0, 0, g.width, g.height)],
            },
            geometry: g,
            entries: m.entries.clone(),
            anchor,
        }
    };
    if let Some(m) = &scene.menu {
        let main = menu(m, None);
        let anchor = m.open.and_then(|i| main.geometry.items.get(i).copied());
        r.submenu = submenu_scene(fonts, m).map(|s| menu(&s, anchor));
        r.menu = Some(main);
    }
    r
}

/// Where a pointer event at global (x, y) lands, top surface first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Menu(Option<usize>),
    Submenu(Option<usize>),
    Surface(CoreSurface),
}

pub fn hit(r: &Rendered, x: i32, y: i32) -> Option<Hit> {
    if let Some(m) = &r.submenu
        && Rect::new(m.x, m.y, m.buf.w as i32, m.buf.h as i32).contains(x, y)
    {
        return Some(Hit::Submenu(m.geometry.hit(&m.entries, x - m.x, y - m.y)));
    }
    if let Some(m) = &r.menu
        && Rect::new(m.x, m.y, m.buf.w as i32, m.buf.h as i32).contains(x, y)
    {
        return Some(Hit::Menu(m.geometry.hit(&m.entries, x - m.x, y - m.y)));
    }
    if let Some(b) = r
        .balloons
        .iter()
        .rev()
        .flatten()
        .find(|b| b.region.contains(x, y))
    {
        return Some(Hit::Surface(if b.office {
            CoreSurface::OfficeBalloon
        } else {
            CoreSurface::AgentBalloon
        }));
    }
    if let Some(c) = &r.character
        && c.buf.input.iter().any(|q| q.contains(x - c.x, y - c.y))
    {
        return Some(Hit::Surface(CoreSurface::Character));
    }
    None
}

fn hash(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn region_hash(r: &[Rect]) -> String {
    let s: String = r
        .iter()
        .map(|q| format!("{},{},{},{};", q.x, q.y, q.w, q.h))
        .collect();
    hash(&[s.as_bytes()])
}

fn buffer_req(surface: &str, b: &Buf, viewport: bool) -> Value {
    json!({
        "req": "buffer",
        "surface": surface,
        "format": "argb8888",
        "buffer_scale": b.scale,
        "viewport": viewport,
        "logical_size": [b.w, b.h],
        "pixels": hash(&[&b.argb]),
        "input_region": region_hash(&b.input),
    })
}

/// The requests a Wayland backend makes to go from `prev` to `next` (headless trace).
pub fn requests(
    prev: &Rendered,
    next: &Rendered,
    outputs: &[OutputInfo],
    menu_serial: u32,
) -> Vec<Value> {
    let mut out = Vec::new();
    match (&prev.character, &next.character) {
        (Some(_), None) => out.push(json!({"req": "unmap", "surface": "character"})),
        (p, Some(c)) => {
            let o = outputs.iter().find(|o| Some(o.id) == c.output);
            let layer = |c: &CharSurface| {
                json!({
                    "req": "layer_surface",
                    "layer": "top",
                    "namespace": "bentwire",
                    "anchor": "top|left",
                    "exclusive_zone": -1,
                    "output": c.output,
                    "margin": o.map(|o| json!({"top": c.y - o.rect.y, "left": c.x - o.rect.x})),
                    "size": [c.buf.w, c.buf.h],
                })
            };
            let recreate = p.as_ref().is_some_and(|p| p.output != c.output);
            if recreate {
                out.push(
                    json!({"req": "destroy", "surface": "character", "reason": "output_change"}),
                );
            }
            let l = layer(c);
            if recreate || p.as_ref().map(layer) != Some(l.clone()) {
                out.push(l);
            }
            if p.is_none() || recreate || prev.keyboard != next.keyboard {
                let kb = if next.keyboard { "on_demand" } else { "none" };
                out.push(json!({"req": "keyboard_interactivity", "value": kb}));
            }
            if recreate || p.as_ref().map(|p| (&p.buf, p.viewport)) != Some((&c.buf, c.viewport)) {
                out.push(buffer_req("character", &c.buf, c.viewport));
            }
        }
        (None, None) => {}
    }
    let (ax, ay) = next
        .character
        .as_ref()
        .map(|c| (c.x, c.y))
        .unwrap_or((0, 0));
    for (i, name) in ["agent_balloon", "office_balloon"].into_iter().enumerate() {
        match (&prev.balloons[i], &next.balloons[i]) {
            (Some(_), None) => out.push(json!({"req": "destroy", "surface": name})),
            (p, Some(b)) if p.as_ref() != Some(b) => {
                out.push(json!({
                    "req": "subsurface",
                    "surface": name,
                    "position": [b.x - ax, b.y - ay],
                    "place_above": if i == 0 { "character" } else { "agent_balloon" },
                }));
                out.push(buffer_req(name, &b.buf, false));
            }
            _ => {}
        }
    }
    // Nested popups go in reverse order of creation (xdg_popup.destroy).
    if prev.submenu.is_some() && next.submenu.is_none() {
        out.push(json!({"req": "destroy", "surface": "submenu"}));
    }
    match (&prev.menu, &next.menu) {
        (Some(_), None) => out.push(json!({"req": "destroy", "surface": "menu"})),
        (p, Some(m)) if p.as_ref() != Some(m) => {
            if p.is_none() {
                out.push(json!({
                    "req": "popup",
                    "surface": "menu",
                    "parent": "layer_surface",
                    "anchor_rect": [m.x - ax, m.y - ay, 1, 1],
                    "size": [m.buf.w, m.buf.h],
                    "constraint_adjustment": "flip_x|flip_y|slide_x|slide_y",
                    "grab_serial": menu_serial,
                }));
            }
            out.push(buffer_req("menu", &m.buf, false));
        }
        _ => {}
    }
    if let Some(s) = &next.submenu
        && prev.submenu.as_ref() != Some(s)
    {
        if prev.submenu.is_none() {
            // As the Wayland backend asks: the parent item's row across the menu, to its
            // right, first items level.
            let (m, a) = (
                next.menu.as_ref(),
                s.anchor.unwrap_or(Rect::new(0, 0, 1, 1)),
            );
            let (mx, my, mw) = m.map_or((0, 0, 0), |m| (m.x, m.y, m.buf.w as i32));
            out.push(json!({
                "req": "popup",
                "surface": "submenu",
                "parent": "menu",
                "anchor_rect": [0, a.y, mw, a.h],
                "anchor": "top_right",
                "gravity": "bottom_right",
                "offset": [s.x - mx - mw, s.y - my - a.y],
                "size": [s.buf.w, s.buf.h],
                "constraint_adjustment": "flip_x|slide_x|slide_y",
            }));
        }
        out.push(buffer_req("submenu", &s.buf, false));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use bentwire_core::api::{
        CharacterLoader, CharacterScene, Picture, Rect as CoreRect, TrayScene,
    };
    use std::path::Path;

    /// B-WL-6: exact buffer sizes round half away from zero (wp_fractional_scale_v1).
    #[test]
    fn b_wl_6_exact_size_rounds_as_the_protocol() {
        assert_eq!(exact_size(100, 80, 180), (150, 120));
        assert_eq!(exact_size(101, 3, 150), (126, 4)); // 126.25, 3.75
        assert_eq!(exact_size(1, 3, 180), (2, 5)); // 1.5, 4.5
        assert_eq!(exact_size(37, 41, 120), (37, 41));
    }

    fn argb(w: u32, h: u32, scale: u32, px: impl Fn(u32, u32) -> [u8; 4]) -> Buf {
        let (bw, bh) = (w * scale, h * scale);
        let argb = (0..bh)
            .flat_map(|y| (0..bw).map(move |x| (x, y)))
            .flat_map(|(x, y)| px(x, y))
            .collect();
        Buf {
            w,
            h,
            scale,
            argb,
            input: Vec::new(),
        }
    }

    /// B-WL-6: a bitmap character keeps whole source pixels at 1.5 (each target pixel is
    /// one of the source colours, the corners stay); the same size is the identity.
    #[test]
    fn b_wl_6_nearest_keeps_source_pixels() {
        let colour = |x: u32, y: u32| -> [u8; 4] {
            if (x / 2 + y / 2).is_multiple_of(2) {
                [0, 0, 255, 255]
            } else {
                [0; 4]
            }
        };
        let b = argb(4, 4, 2, colour);
        let r = resample(&b, 6, 6, false);
        assert_eq!((r.w, r.h, r.scale, r.argb.len()), (6, 6, 1, 6 * 6 * 4));
        for p in r.argb.chunks(4) {
            assert!(p == [0, 0, 255, 255] || p == [0; 4], "{p:?}");
        }
        assert_eq!(&r.argb[..4], &[0, 0, 255, 255]);
        assert_eq!(&r.argb[r.argb.len() - 4..], &[0, 0, 255, 255]);
        assert_eq!(resample(&b, 8, 8, false).argb, b.argb);
        assert_eq!(resample(&b, 8, 8, true).argb, b.argb);
    }

    /// B-WL-6: a vector character is averaged: a uniform area keeps its colour, and the
    /// covered alpha is kept (2x to 1.5x: an opaque left half stays half the area).
    #[test]
    fn b_wl_6_average_keeps_colour_and_coverage() {
        let b = argb(4, 4, 2, |_, _| [10, 20, 30, 255]);
        let r = resample(&b, 6, 6, true);
        assert!(r.argb.chunks(4).all(|p| p == [10, 20, 30, 255]));
        let half = argb(4, 4, 2, |x, _| if x < 4 { [255; 4] } else { [0; 4] });
        let r = resample(&half, 6, 6, true);
        let total: u32 = r.argb.chunks(4).map(|p| p[3] as u32).sum();
        assert_eq!(total, 255 * 6 * 3);
        // Premultiplied stays valid: no colour above its alpha.
        assert!(
            r.argb
                .chunks(4)
                .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
        );
    }

    fn lib(dir: &str, id: &str) -> Library {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
        let shared = std::rc::Rc::new(std::cell::RefCell::new(Library::new(vec![root])));
        library::Loader(shared.clone()).load(id).unwrap();
        shared.take()
    }

    /// The rest frame of `id` (display `size`) at `scale` on an output of `out_scale`.
    fn rendered(l: &Library, id: &str, size: u32, scale: u32, out_scale: f64) -> Buf {
        let fonts = Fonts::bundled();
        let scene = rest_scene(id, size, scale, out_scale);
        render(&scene, l, &fonts, None).character.unwrap().buf
    }

    /// The character picture of `scene` with smooth edges `smooth` (B-SMOOTH-1).
    fn picture_with(l: &Library, scene: &Scene, smooth: bool, k: u32) -> RgbaImage {
        let mut s = scene.clone();
        s.character.as_mut().unwrap().smooth = smooth;
        character_picture(&s, l, k).unwrap()
    }

    fn rest_scene(id: &str, size: u32, scale: u32, out_scale: f64) -> Scene {
        Scene {
            character: Some(CharacterScene {
                id: id.into(),
                mapped: true,
                x: 10,
                y: 20,
                width: size * scale,
                height: size * scale,
                scale,
                smooth: false,
                picture: Picture::Frame {
                    animation: "RestPose".into(),
                    frame: 0,
                    mouth: None,
                },
                output: Some(0),
                dragging: false,
                keyboard_on_demand: false,
            }),
            agent_balloon: None,
            office_balloon: None,
            menu: None,
            tray: TrayScene {
                icon_character: None,
                title: String::new(),
                tooltip: String::new(),
                menu: Vec::new(),
            },
            outputs: vec![OutputInfo {
                id: 0,
                rect: CoreRect::new(0, 0, 800, 600),
                scale: out_scale,
            }],
        }
    }

    /// B-WL-7: a drag motion moves the drawn surfaces; the result is what drawing the
    /// moved scene gives. Any other change draws again.
    #[test]
    fn b_wl_7_position_only_change_reuses_the_drawn_surfaces() {
        let l = lib("tests/fixtures/characters", "pebble");
        let fonts = Fonts::bundled();
        let a = rest_scene("pebble", 32, 3, 1.5);
        let drawn = render(&a, &l, &fonts, None);
        let mut b = a.clone();
        let c = b.character.as_mut().unwrap();
        (c.x, c.y) = (-70, 345);
        let r = moved(Some(&a), &b, &drawn).expect("position only");
        assert_eq!(r, render(&b, &l, &fonts, None));
        assert_eq!(moved(None, &b, &drawn), None);
        let mut d = b.clone();
        d.character.as_mut().unwrap().picture = Picture::Empty;
        assert_eq!(moved(Some(&a), &d, &drawn), None);
        let mut d = b.clone();
        d.outputs[0].scale = 1.0;
        assert_eq!(moved(Some(&a), &d, &drawn), None);
    }

    fn px(b: &Buf, x: u32, y: u32) -> &[u8] {
        let o = ((y * b.w * b.scale + x) * 4) as usize;
        &b.argb[o..o + 4]
    }

    fn covered(b: &Buf, x: i32, y: i32) -> bool {
        b.input.iter().any(|q| q.contains(x, y))
    }

    #[test]
    fn b_scale_1_bitmap_character_pixels_replicated_and_region_doubled() {
        // pebble: a 32 x 32 bitmap character without hidpi sheets.
        let l = lib("tests/fixtures/characters", "pebble");
        let one = rendered(&l, "pebble", 32, 1, 1.0);
        assert!(one.argb.chunks(4).any(|p| p[3] == 255) && !one.input.is_empty());
        for (scale, out_scale) in [(2, 1.0), (3, 1.0), (2, 2.0)] {
            let b = rendered(&l, "pebble", 32, scale, out_scale);
            assert_eq!((b.w, b.h), (32 * scale, 32 * scale));
            // Device pixels per source pixel: factor times buffer scale (4 on a 2x output).
            let n = scale * b.scale;
            for y in 0..32 * n {
                for x in 0..32 * n {
                    assert_eq!(px(&b, x, y), px(&one, x / n, y / n), "{scale} {x},{y}");
                }
            }
            for y in 0..(32 * scale) as i32 {
                for x in 0..(32 * scale) as i32 {
                    let s = scale as i32;
                    assert_eq!(covered(&b, x, y), covered(&one, x / s, y / s));
                }
            }
        }
    }

    /// Decoded PNG as straight RGBA with transparent pixels zeroed (as `compose` leaves them).
    fn png_rgba(path: &Path) -> RgbaImage {
        let b = std::fs::read(path).unwrap_or_else(|_| panic!("missing {}", path.display()));
        let img = bentwire_character::image::decode_png(&b).unwrap();
        let mut out = RgbaImage::new(img.width, img.height);
        for y in 0..img.height {
            for x in 0..img.width {
                let p = img.pixel(x, y);
                if p[3] > 0 {
                    let o = ((y * img.width + x) * 4) as usize;
                    out.data[o..o + 4].copy_from_slice(&p);
                }
            }
        }
        out
    }

    /// B-SMOOTH-1 snapshots: the synthetic vector actor of `agent-fixtures`, converted,
    /// pose 2 at size factor 1 on a 1x output. Off is the converter's 1x raster
    /// (byte-identical to 0.4, the golden of `wmf_golden.rs`); on is its 2x raster
    /// reduced 2:1 by `smooth`, kept as `tests/golden/smooth_wmf_actor_pose2.png`
    /// (`BENTWIRE_BLESS=1` rewrites it). At density 2 there is no denser sheet: on = off.
    #[test]
    fn b_smooth_1_vector_actor_snapshots_off_and_on() {
        let dir = crate::config::tests::tempdir();
        let act = dir.join("vec.act");
        std::fs::write(&act, agent_fixtures::act::wmf_actor().to_bytes()).unwrap();
        bentwire_convert::convert(&act, &dir.join("characters/vec")).unwrap();
        let shared = std::rc::Rc::new(std::cell::RefCell::new(Library::new(vec![
            dir.join("characters"),
        ])));
        let id = shared.borrow().catalog()[0].id.clone();
        library::Loader(shared.clone()).load(&id).unwrap();
        let l = shared.take();
        let mut scene = rest_scene(&id, 0, 1, 1.0);
        let c = scene.character.as_mut().unwrap();
        (c.width, c.height, c.picture) = (192, 144, Picture::Pose(2));

        let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../bentwire-convert/tests/golden");
        let off = picture_with(&l, &scene, false, 1);
        assert_eq!(off, png_rgba(&golden.join("wmf_actor_pose2_x1.png")));
        let on = picture_with(&l, &scene, true, 1);
        let x2 = png_rgba(&golden.join("wmf_actor_pose2_x2.png"));
        assert_eq!(on, smooth(&x2, 2));
        assert_ne!(on, off);
        // Real anti-aliasing: partial alpha and mixed colours on the edges only.
        assert!(on.data.chunks(4).any(|p| p[3] > 0 && p[3] < 255));
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/smooth_wmf_actor_pose2.png");
        if std::env::var_os("BENTWIRE_BLESS").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let png = bentwire_character::write::encode_png_rgba(on.width, on.height, &on.data);
            std::fs::write(&path, png.unwrap()).unwrap();
        }
        assert_eq!(on, png_rgba(&path));

        // Density 2 (size factor 2, or a 2x output): the 2x sheet as is, whatever the setting.
        assert_eq!(
            picture_with(&l, &scene, true, 2),
            picture_with(&l, &scene, false, 2)
        );
        scene.character.as_mut().unwrap().scale = 2;
        assert_eq!(
            picture_with(&l, &scene, true, 1),
            picture_with(&l, &scene, false, 1)
        );
        // A bitmap character (no hidpi sheets) is drawn as without smoothing.
        let p = lib("tests/fixtures/characters", "pebble");
        let s = rest_scene("pebble", 32, 1, 1.0);
        assert_eq!(
            picture_with(&p, &s, true, 1),
            picture_with(&p, &s, false, 1)
        );
    }

    #[test]
    fn b_scale_1_vector_character_drawn_at_the_target_density() {
        // Wire has 2x sheets: a 2x character on a 1x output is the picture of a 1x
        // character on a 2x output (its 2x sheet), not the 1x picture doubled.
        let l = lib("../../characters/builtin", "wire");
        let two = rendered(&l, "wire", 128, 2, 1.0);
        let hidpi = rendered(&l, "wire", 128, 1, 2.0);
        assert_eq!((two.w, two.scale, hidpi.w, hidpi.scale), (256, 1, 128, 2));
        assert_eq!(two.argb, hidpi.argb);
        let one = rendered(&l, "wire", 128, 1, 1.0);
        let doubled = |two: &Buf, one: &Buf| {
            (0..256)
                .flat_map(|y| (0..256).map(move |x| (x, y)))
                .all(|(x, y)| px(two, x, y) == px(one, x / 2, y / 2))
        };
        assert!(!doubled(&two, &one));
        // wire-retro has no 2x sheets: its pixels are doubled.
        let l = lib("../../characters/builtin", "wire-retro");
        let two = rendered(&l, "wire-retro", 128, 2, 1.0);
        let one = rendered(&l, "wire-retro", 128, 1, 1.0);
        assert!(doubled(&two, &one));
    }
}
