//! A loaded bentwire character to the core's playback model (bentwire_core::model).
//! Facts that need pixels or audio are computed here: sound durations, mouth anchors
//! (B-BAL-4) and unavailable animations (B-CHAR-2).

use bentwire_character::{self as bc, Character};
use bentwire_core::model::{self as cm, CharacterModel};
use std::collections::HashMap;

fn color(s: &Option<String>, default: [u8; 3]) -> [u8; 3] {
    let Some(h) = s.as_deref().and_then(|s| s.strip_prefix('#')) else {
        return default;
    };
    let v = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6);
    v.map(|v| [(v >> 16) as u8, (v >> 8) as u8, v as u8])
        .unwrap_or(default)
}

fn balloon(b: Option<&bc::Balloon>) -> cm::BalloonStyle {
    let d = cm::BalloonStyle::default();
    let Some(b) = b else { return d };
    cm::BalloonStyle {
        enabled: b.enabled.unwrap_or(d.enabled),
        lines: b.lines.map(|v| v.max(0) as u32).unwrap_or(d.lines),
        chars_per_line: b
            .chars_per_line
            .map(|v| v.max(0) as u32)
            .unwrap_or(d.chars_per_line),
        fg: color(&b.fg, d.fg),
        bg: color(&b.bg, d.bg),
        border: color(&b.border, d.border),
        font: b.font.clone().unwrap_or(d.font),
        font_height: b.font_height.map(|v| v as i32).unwrap_or(d.font_height),
        font_weight: b
            .font_weight
            .map(|v| v.max(0) as u32)
            .unwrap_or(d.font_weight),
        italic: b.italic.unwrap_or(d.italic),
        size_to_text: b.size_to_text.unwrap_or(d.size_to_text),
        auto_hide: b.auto_hide.unwrap_or(d.auto_hide),
        auto_pace: b.auto_pace.unwrap_or(d.auto_pace),
    }
}

/// B-BAL-4: centre of the opaque bounding box of the mouth layer, canvas coordinates.
fn mouth_anchor(
    c: &Character,
    layer: &bc::Layer,
    cache: &mut HashMap<bc::Layer, (i32, i32)>,
) -> (i32, i32) {
    if let Some(p) = cache.get(layer) {
        return *p;
    }
    let canvas = c.manifest.canvas();
    let img = c.compose_at(std::slice::from_ref(layer), canvas);
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for y in 0..img.height {
        for x in 0..img.width {
            if img.data[((y * img.width + x) * 4 + 3) as usize] > 0 {
                x0 = x0.min(x as i32);
                y0 = y0.min(y as i32);
                x1 = x1.max(x as i32 + 1);
                y1 = y1.max(y as i32 + 1);
            }
        }
    }
    let p = if x0 > x1 {
        (layer.x, layer.y)
    } else {
        cm::mouth_point_from_bbox(x0, y0, x1, y1)
    };
    cache.insert(layer.clone(), p);
    p
}

/// Opaque bounding box `(x0, y0, x1, y1)` of a straight-RGBA image, `None` if empty.
pub fn opaque_box(w: u32, h: u32, data: &[u8]) -> Option<(i32, i32, i32, i32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for y in 0..h {
        for x in 0..w {
            if data[((y * w + x) * 4 + 3) as usize] > 0 {
                x0 = x0.min(x as i32);
                y0 = y0.min(y as i32);
                x1 = x1.max(x as i32 + 1);
                y1 = y1.max(y as i32 + 1);
            }
        }
    }
    (x0 < x1).then_some((x0, y0, x1, y1))
}

/// The opaque box of the rest picture (B-SHOW-3) at display size, for the B-CHAR-5 anchor.
fn rest_box(c: &Character, m: &CharacterModel) -> Option<(i32, i32, i32, i32)> {
    use bentwire_core::player::{Pic, rest_picture};
    let img = match rest_picture(m) {
        Pic::Empty => None,
        Pic::Frame(a, f) => c
            .manifest
            .animation(&m.animations[a].name)
            .and_then(|a| a.frames.get(f))
            .map(|f| c.compose_frame(f, None, 1)),
        Pic::Pose(p) => c.manifest.poses.get(&p).map(|l| c.compose(l, 1)),
    }?;
    opaque_box(img.width, img.height, &img.data)
}

pub fn model_from(id: &str, c: &Character) -> CharacterModel {
    let m = &c.manifest;
    let family = match m.family {
        bc::Family::Agent => cm::Family::Agent,
        bc::Family::Office97 => cm::Family::Office97,
    };
    let canvas = m.canvas();
    let display = m.display();
    let mut anchors = HashMap::new();
    let animations = m
        .animations
        .iter()
        .filter(|a| !m.is_missing(&a.name))
        .map(|a| cm::Animation {
            name: a.name.clone(),
            frames: a
                .frames
                .iter()
                .map(|f| cm::Frame {
                    ms: f.ms,
                    has_picture: !f.layers.is_empty() || f.pose.is_some(),
                    pose: f.pose,
                    sound: f.sound.clone(),
                    branches: f
                        .branch
                        .iter()
                        .map(|b| match *b {
                            bc::Branch::Random { target, p } => cm::Branch::Prob {
                                target: target as usize,
                                p,
                            },
                            bc::Branch::Daypart { target, value } => cm::Branch::Daypart {
                                target: target as usize,
                                period: value.min(255) as u8,
                            },
                            bc::Branch::Host { target, value } => cm::Branch::Host {
                                target: target as usize,
                                value: value as i32,
                            },
                        })
                        .collect(),
                    exit: match f.exit {
                        None => cm::Exit::None,
                        Some(bc::Exit::End) => cm::Exit::End,
                        Some(bc::Exit::Frame(n)) => cm::Exit::To(n as usize),
                    },
                    mouths: f
                        .mouths
                        .iter()
                        .map(|mo| cm::Mouth {
                            kind: mo.kind,
                            anchor: match mo.anchor {
                                Some([x, y]) => (x, y),
                                None => mouth_anchor(c, &mo.layer, &mut anchors),
                            },
                        })
                        .collect(),
                })
                .collect(),
            transition: match a.transition {
                Some(bc::Transition::Return) => cm::Transition::Return,
                Some(bc::Transition::Exit) => cm::Transition::Exit,
                _ => cm::Transition::None,
            },
            return_animation: a.return_animation.clone(),
            available: c.is_available(&a.name),
        })
        .collect();
    let mut model = CharacterModel {
        id: id.to_string(),
        family,
        canvas: (canvas[0], canvas[1]),
        display: (display[0], display[1]),
        info: m
            .character
            .info
            .iter()
            .map(|i| cm::InfoEntry {
                lang: i.lang.clone(),
                name: i.name.clone(),
                description: i.description.clone().unwrap_or_default(),
                extra: i.extra.clone().unwrap_or_default(),
            })
            .collect(),
        balloon: balloon(m.balloon.as_ref()),
        voice: m
            .voice
            .as_ref()
            .map(|v| cm::Voice {
                language: v.language.clone(),
                gender: v.gender,
                pitch: v.pitch,
                speed: v.speed,
            })
            .unwrap_or_default(),
        // A missing animation is dropped from its states like from `animations`, and a state
        // it leaves empty is dropped: the core sees the character as if it never had them.
        states: m
            .states
            .iter()
            .filter_map(|(s, v)| {
                let kept: Vec<String> = v.iter().filter(|a| !m.is_missing(a)).cloned().collect();
                (kept.len() == v.len() || !kept.is_empty()).then(|| (s.clone(), kept))
            })
            .collect(),
        animations,
        sounds: m
            .sounds
            .iter()
            .map(|(sid, _)| cm::Sound {
                id: sid.clone(),
                duration_ms: c.sound(sid).map(|p| p.duration_ms()),
            })
            .collect(),
        office97: m.office97.as_ref().map(|o| cm::Office97 {
            rest_pose: o.rest_pose,
            idle: o.idle.clone(),
            transitions: o.transitions.clone(),
        }),
        rest_box: None,
    };
    model.rest_box = rest_box(c, &model);
    model
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B-CHAR-3, B-GAL-1: the builtin characters' names and the intro phrases the gallery
    /// shows, en and de.
    #[test]
    fn b_gal_1_builtin_names_and_intro_phrases() {
        use bentwire_core::api::Lang;
        use bentwire_core::l10n::{display_names, intro_phrases};
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../characters/builtin");
        for (id, name, base) in [
            ("wire", "Wire", "Wire"),
            ("wire-retro", "Wire (retro)", "Wire"),
            ("quack", "Quack", "Quack"),
            ("quack-retro", "Quack (retro)", "Quack"),
            ("hermit", "Hermit", "Hermit"),
            ("hermit-retro", "Hermit (retro)", "Hermit"),
            ("cron", "Cron", "Cron"),
            ("cron-retro", "Cron (retro)", "Cron"),
            ("blink", "Blink", "Blink"),
            ("blink-retro", "Blink (retro)", "Blink"),
            ("greybeard", "Greybeard", "Greybeard"),
            ("greybeard-retro", "Greybeard (retro)", "Greybeard"),
            ("floppy", "Floppy", "Floppy"),
            ("floppy-retro", "Floppy (retro)", "Floppy"),
        ] {
            let m = model_from(id, &Character::load(root.join(id)).unwrap());
            for (lang, first) in [
                (Lang::En, format!("Hi, I'm {base}")),
                (Lang::De, format!("Hallo, ich bin {base}")),
            ] {
                assert_eq!(display_names(&m.info, lang).0, name);
                let intro = intro_phrases(&m.info, lang);
                assert_eq!(intro.len(), 2, "{intro:?}");
                assert!(intro[0].starts_with(&first), "{intro:?}");
            }
        }
    }

    #[test]
    fn b_char_5_rest_box_of_wire() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../characters/builtin/wire");
        let c = Character::load(&dir).unwrap();
        let m = model_from("p", &c);
        let (x0, y0, x1, y1) = m.rest_box.expect("opaque rest picture");
        let (w, h) = (m.display.0 as i32, m.display.1 as i32);
        assert!(0 <= x0 && x0 < x1 && x1 <= w && 0 <= y0 && y0 < y1 && y1 <= h);
        assert_eq!(
            opaque_box(2, 2, &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            None
        );
        assert_eq!(
            opaque_box(2, 2, &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9]),
            Some((1, 1, 2, 2))
        );
    }

    #[test]
    fn r_bal_1_balloon_defaults_and_colours() {
        let d = balloon(None);
        assert_eq!(d, cm::BalloonStyle::default());
        let b = bc::Balloon {
            fg: Some("#102030".into()),
            bg: Some("bogus".into()),
            lines: Some(3),
            ..Default::default()
        };
        let s = balloon(Some(&b));
        assert_eq!(s.fg, [0x10, 0x20, 0x30]);
        assert_eq!(s.bg, d.bg);
        assert_eq!(s.lines, 3);
    }
}
