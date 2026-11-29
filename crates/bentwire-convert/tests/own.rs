//! The builtin characters Wire, Quack, Hermit, Cron, Blink, Greybeard and Floppy (A-CHAR-1): reproducible, complete in both
//! renderings, every animation ends (or is an idle loop), mouths on the frames speech holds,
//! and the committed copy in characters/builtin is what the generator writes.

use bentwire_character::model::{Branch, Exit, Manifest};
use bentwire_character::write::PackageData;
use bentwire_character::{AGENT_STATES, Character};
use bentwire_convert::blink::BLINK;
use bentwire_convert::cron::CRON;
use bentwire_convert::floppy::FLOPPY;
use bentwire_convert::greybeard::GREYBEARD;
use bentwire_convert::hermit::HERMIT;
use bentwire_convert::own::{Design, LICENCE, Style};
use bentwire_convert::quack::QUACK;
use bentwire_convert::wire::WIRE;
use std::sync::OnceLock;

/// One builtin character: a design in one rendering; `{:?}` prints its id.
#[derive(Clone, Copy)]
struct Ch {
    design: &'static Design,
    style: Style,
    /// Index into the caches below.
    n: usize,
}

impl std::fmt::Debug for Ch {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.id())
    }
}

impl Ch {
    fn id(self) -> String {
        self.design.id(self.style)
    }
}

const CHARS: [Ch; 14] = [
    Ch {
        design: &WIRE,
        style: Style::Modern,
        n: 0,
    },
    Ch {
        design: &WIRE,
        style: Style::Retro,
        n: 1,
    },
    Ch {
        design: &QUACK,
        style: Style::Modern,
        n: 2,
    },
    Ch {
        design: &QUACK,
        style: Style::Retro,
        n: 3,
    },
    Ch {
        design: &HERMIT,
        style: Style::Modern,
        n: 4,
    },
    Ch {
        design: &HERMIT,
        style: Style::Retro,
        n: 5,
    },
    Ch {
        design: &CRON,
        style: Style::Modern,
        n: 6,
    },
    Ch {
        design: &CRON,
        style: Style::Retro,
        n: 7,
    },
    Ch {
        design: &BLINK,
        style: Style::Modern,
        n: 8,
    },
    Ch {
        design: &BLINK,
        style: Style::Retro,
        n: 9,
    },
    Ch {
        design: &GREYBEARD,
        style: Style::Modern,
        n: 10,
    },
    Ch {
        design: &GREYBEARD,
        style: Style::Retro,
        n: 11,
    },
    Ch {
        design: &FLOPPY,
        style: Style::Modern,
        n: 12,
    },
    Ch {
        design: &FLOPPY,
        style: Style::Retro,
        n: 13,
    },
];

/// Each character built once per test binary (a build takes seconds in debug mode).
fn built(c: Ch) -> &'static PackageData {
    static CELLS: [OnceLock<PackageData>; 14] = [const { OnceLock::new() }; 14];
    CELLS[c.n].get_or_init(|| c.design.build(c.style).unwrap())
}

fn loaded(c: Ch) -> &'static Character {
    static CELLS: [OnceLock<Character>; 14] = [const { OnceLock::new() }; 14];
    CELLS[c.n].get_or_init(|| built(c).load().unwrap())
}

/// The animations clients and the brief expect: the Agent standard names, plus the Office
/// names of the spec 3.12 fallback table and Animate! (B-MENU-4).
const NAMES: &[&str] = &[
    "Show",
    "Hide",
    "RestPose",
    "Speak",
    "Blink",
    "Idle1_1",
    "Idle1_2",
    "Idle1_3",
    "Idle1_4",
    "Idle2_1",
    "Idle2_2",
    "Idle3_1",
    "Idle3_2",
    "Greet",
    "Wave",
    "Explain",
    "Think",
    "Thinking",
    "Write",
    "Writing",
    "Search",
    "Searching",
    "Process",
    "Processing",
    "GetAttention",
    "Congratulate",
    "Alert",
    "Acknowledge",
    "Decline",
    "Confused",
    "Surprised",
    "Sad",
    "Pleased",
    "GestureLeft",
    "GestureRight",
    "GestureUp",
    "GestureDown",
    "LookLeft",
    "LookRight",
    "LookUp",
    "LookDown",
    "MoveLeft",
    "MoveRight",
    "MoveUp",
    "MoveDown",
    "Hearing_1",
    "StartListening",
    "StopListening",
    "Greeting",
    "Goodbye",
    "Print",
    "SendMail",
    "Save",
    "GetArtsy",
    "GetTechy",
    "GetWizardy",
    "CheckingSomething",
    "EmptyTrash",
    "LookUpLeft",
    "LookUpRight",
    "LookDownLeft",
    "LookDownRight",
];

#[test]
fn a_char_1_builtin_characters_are_reproducible_and_complete() {
    for style in CHARS {
        let a = built(style).to_bwc().unwrap();
        let b = style.design.build(style.style).unwrap().to_bwc().unwrap();
        assert!(a == b, "{style:?}: two runs differ");
        let c = loaded(style);
        assert!(c.warnings.is_empty(), "{:?}", c.warnings);
        for s in AGENT_STATES {
            let members = c
                .manifest
                .state(s)
                .unwrap_or_else(|| panic!("state {s} missing"));
            assert!(
                !members.is_empty() && members.iter().all(|m| c.is_available(m)),
                "{s}"
            );
        }
        for n in NAMES {
            assert!(c.is_available(n), "{style:?}: {n}");
        }
        // Show starts with a sound (scripts/audio-backends.sh records it).
        assert!(
            c.manifest.animation("Show").unwrap().frames[0]
                .sound
                .is_some()
        );
        let rest = &c.manifest.animation("RestPose").unwrap().frames[0];
        let pic = c.compose_frame(rest, None, 1);
        assert_eq!((pic.width, pic.height), (128, 128));
        let partial = pic.data.chunks(4).any(|p| p[3] > 0 && p[3] < 255);
        match style.style {
            Style::Modern => {
                assert!(partial, "anti-aliased");
                let hi = c.compose_frame(rest, None, 2);
                assert_eq!((hi.width, hi.height), (256, 256));
                assert!(c.manifest.sheets.iter().all(|s| s.hidpi.contains_key(&2)));
            }
            Style::Retro => {
                assert!(!partial, "hard edges");
                assert!(c.manifest.sheets.iter().all(|s| s.hidpi.is_empty()));
                for (p, b) in built(style)
                    .files
                    .iter()
                    .filter(|(p, _)| p.ends_with(".png"))
                {
                    // IHDR colour type 3: indexed.
                    assert_eq!(b[25], 3, "{p} is not indexed");
                }
            }
        }
    }
}

/// Both renderings share one animation table: same names, timing, branches and states.
#[test]
fn a_char_1_retro_and_modern_share_the_animations() {
    for pair in CHARS.chunks(2) {
        a_char_1_share(&built(pair[0]).manifest, &built(pair[1]).manifest);
    }
}

fn a_char_1_share(m: &Manifest, r: &Manifest) {
    assert_eq!(m.states, r.states);
    assert_eq!(m.animations.len(), r.animations.len());
    for (a, b) in m.animations.iter().zip(&r.animations) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.transition, b.transition);
        assert_eq!(a.return_animation, b.return_animation);
        let shape = |f: &bentwire_character::model::Frame| {
            (
                f.ms,
                f.branch.clone(),
                f.exit,
                f.sound.clone(),
                f.mouths.len(),
            )
        };
        let (sa, sb): (Vec<_>, Vec<_>) = (
            a.frames.iter().map(shape).collect(),
            b.frames.iter().map(shape).collect(),
        );
        assert_eq!(sa, sb, "{}", a.name);
    }
}

/// No picture reaches the canvas edge (nothing of a pose is cut off).
#[test]
fn a_char_1_no_picture_touches_the_border() {
    let mut cut = Vec::new();
    for style in CHARS {
        let c = loaded(style);
        for a in &c.manifest.animations {
            for (i, f) in a.frames.iter().enumerate() {
                let p = c.compose_frame(f, None, 1);
                let edge = (0..128).any(|t| {
                    p.alpha(t, 0) > 0
                        || p.alpha(t, 127) > 0
                        || p.alpha(0, t) > 0
                        || p.alpha(127, t) > 0
                });
                if edge {
                    cut.push(format!("{style:?} {} frame {i}", a.name));
                }
            }
        }
    }
    assert!(cut.is_empty(), "{cut:#?}");
}

/// R-LIP-1, B-PICK-A, B-PIX-2: the frame that speech holds (the last frame of every Speaking
/// member, and the held ends of Explain, the gestures and RestPose) has all seven mouth
/// types, each drawn differently, inside the frame.
#[test]
fn r_lip_1_builtin_characters_speak_with_every_mouth_type() {
    for style in CHARS {
        let c = loaded(style);
        let m = &c.manifest;
        let mut held: Vec<&str> = m
            .state("Speaking")
            .unwrap()
            .iter()
            .map(String::as_str)
            .collect();
        held.extend([
            "RestPose",
            "Explain",
            "GestureLeft",
            "GestureRight",
            "GestureUp",
            "GestureDown",
        ]);
        for name in held {
            let a = m.animation(name).unwrap();
            let f = a.frames.last().unwrap();
            let kinds: Vec<u8> = f.mouths.iter().map(|m| m.kind).collect();
            assert_eq!(kinds, (0..7).collect::<Vec<u8>>(), "{style:?} {name}");
            let plain = c.compose_frame(f, None, 1);
            let mut seen = vec![plain.data.clone()];
            for k in 0..7 {
                let pic = c.compose_frame(f, Some(k), 1);
                assert!(
                    !seen.contains(&pic.data),
                    "{style:?} {name}: mouth {k} not distinct"
                );
                // The overlay lies on the face: nothing changes where the frame is transparent.
                for i in 0..pic.data.len() / 4 {
                    if plain.data[i * 4 + 3] == 0 {
                        assert_eq!(pic.data[i * 4 + 3], 0, "{style:?} {name}: mouth {k}");
                    }
                }
                seen.push(pic.data);
            }
        }
        // Every Speak frame can take a mouth, so speech never shows a frame without one.
        let speak = m.animation("Speak").unwrap();
        assert!(speak.frames.iter().all(|f| f.mouths.len() == 7));
    }
}

/// Every animation that is not only an IdlingLevel member reaches END in normal mode under
/// any draw sequence (no reachable cycle, so request phases such as Speak end, R-SPEAK-1, and
/// `play Searching -- say` is not blocked, R-Q-6), and every animation leaves exit mode
/// (B-SW-A) from any frame. Return animations exist and have `exit = "end"` on every frame.
#[test]
fn b_sw_a_animations_end_and_exit() {
    for style in CHARS {
        let m = &built(style).manifest;
        let idle_only = |n: &String| {
            m.states
                .iter()
                .any(|(s, l)| s.starts_with("IdlingLevel") && l.contains(n))
                && !m
                    .states
                    .iter()
                    .any(|(s, l)| !s.starts_with("IdlingLevel") && l.contains(n))
        };
        let mut checked = 0;
        for a in &m.animations {
            let n = a.frames.len();
            let next = |i: usize, exiting: bool| -> Vec<usize> {
                let f = &a.frames[i];
                if exiting {
                    match f.exit {
                        Some(Exit::End) => return vec![n],
                        Some(Exit::Frame(t)) => return vec![t as usize],
                        None => {}
                    }
                }
                let mut v = Vec::new();
                let mut sum = 0;
                for b in &f.branch {
                    if let Branch::Random { target, p } = *b {
                        if p > 0 {
                            v.push(target as usize);
                        }
                        sum += p;
                    }
                }
                if sum < 100 {
                    v.push(i + 1);
                }
                v
            };
            // Depth-first over all paths; a path longer than n frames has a cycle.
            let ends = |start: usize, exiting: bool| {
                let mut stack = vec![(start, 0usize)];
                while let Some((i, depth)) = stack.pop() {
                    if i >= n {
                        continue;
                    }
                    if depth > n {
                        return false;
                    }
                    stack.extend(next(i, exiting).into_iter().map(|j| (j, depth + 1)));
                }
                true
            };
            if !idle_only(&a.name) {
                assert!(ends(0, false), "{style:?} {}: may never end", a.name);
                checked += 1;
            }
            for i in 0..n {
                assert!(
                    ends(i, true),
                    "{style:?} {} frame {i}: exit mode loops",
                    a.name
                );
            }
            if let Some(r) = &a.return_animation {
                assert!(m.animation(r).is_some(), "{}: return {r} missing", a.name);
                assert!(
                    a.frames.iter().all(|f| f.exit == Some(Exit::End)),
                    "{}",
                    a.name
                );
            }
        }
        assert!(checked > 60, "only {checked} animations checked");
        let returns = m
            .animations
            .iter()
            .filter(|a| a.return_animation.is_some())
            .count();
        assert!(returns >= 19, "{returns} return animations");
    }
}

#[test]
fn a_char_1_committed_builtin_matches_generator() {
    let pack = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../characters/builtin");
    assert_eq!(
        std::fs::read_to_string(pack.join("pack.toml")).unwrap(),
        bentwire_convert::own::BUILTIN_PACK_TOML
    );
    assert_eq!(
        std::fs::read_to_string(pack.join("LICENSE")).unwrap(),
        LICENCE
    );
    let mut ids: Vec<String> = std::fs::read_dir(&pack)
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    ids.sort();
    assert_eq!(
        ids,
        [
            "blink",
            "blink-retro",
            "cron",
            "cron-retro",
            "floppy",
            "floppy-retro",
            "greybeard",
            "greybeard-retro",
            "hermit",
            "hermit-retro",
            "quack",
            "quack-retro",
            "wire",
            "wire-retro"
        ],
        "stale folders in characters/builtin"
    );
    for style in CHARS {
        let dir = pack.join(style.id());
        let pkg = built(style);
        assert_eq!(
            std::fs::read_to_string(dir.join("character.toml")).unwrap(),
            pkg.manifest_text(),
            "run `cargo run -p bentwire-convert --bin gen-builtin`"
        );
        for (p, b) in &pkg.files {
            assert!(
                std::fs::read(dir.join(p)).unwrap() == *b,
                "{p} is stale: run gen-builtin"
            );
        }
        let c = Character::load(&dir).unwrap();
        assert!(c.warnings.is_empty());
        assert_manifest_ids(&c.manifest, style.design.name);
    }
}

fn assert_manifest_ids(m: &Manifest, name: &str) {
    let en = m.character.info.iter().find(|i| i.lang == "en").unwrap();
    assert!(en.name.starts_with(name));
    assert!(m.character.info.iter().any(|i| i.lang == "de"));
}

/// Quack's own touches within the shared table: Alert and GetAttention squeak (Wire's,
/// Greybeard's and Floppy's are silent, Hermit's clack, Cron's ring, Blink's bell), and
/// Idle1_3 rocks the whole duck one way and then the other.
#[test]
fn a_char_1_quack_squeaks_and_wobbles() {
    for ch in CHARS {
        let c = loaded(ch);
        let m = &c.manifest;
        let quack = ch.design.id == "quack";
        let own = match ch.design.id {
            "quack" => Some("squeak"),
            "hermit" => Some("clack"),
            "cron" => Some("ring"),
            "blink" => Some("bell"),
            _ => None,
        };
        for a in ["Alert", "GetAttention"] {
            let s = m.animation(a).unwrap().frames[0].sound.as_deref();
            assert_eq!(s, own, "{ch:?} {a}");
        }
        assert_eq!(m.sounds.iter().any(|(id, _)| id == "squeak"), quack);
        if !quack {
            continue;
        }
        // Mean x of the opaque pixels.
        let mid = |i: usize| {
            let f = &m.animation("Idle1_3").unwrap().frames[i];
            let p = c.compose_frame(f, None, 1);
            let (mut sum, mut n) = (0.0, 0.0);
            for y in 0..p.height {
                for x in 0..p.width {
                    if p.alpha(x, y) > 0 {
                        sum += x as f64;
                        n += 1.0;
                    }
                }
            }
            sum / n
        };
        let (rest, left, right) = (mid(0), mid(1), mid(2));
        assert!(
            left < rest - 0.5 && right > rest + 0.5,
            "{ch:?}: {left} {rest} {right}"
        );
    }
}

/// Pixels of a picture in the crab's red (Role::Crab), so the crab outside its shell.
fn red(p: &bentwire_character::Rgba) -> usize {
    p.data
        .chunks(4)
        .filter(|c| *c == [0xec, 0x5c, 0x40, 0xff])
        .count()
}

/// Hermit's own touches within the shared table: Show starts in the closed shell and peeks
/// out, Hide pulls the crab into the shell before the shell sinks, Idle1_3 ducks into the
/// shell and comes out, it sleeps half inside, and Alert and GetAttention clack.
#[test]
fn a_char_1_hermit_hides_in_its_shell() {
    for ch in CHARS.into_iter().filter(|c| c.design.id == "hermit") {
        let c = loaded(ch);
        let m = &c.manifest;
        assert!(m.sounds.iter().any(|(id, _)| id == "clack"), "{ch:?}");
        let counts = |name: &str| -> Vec<usize> {
            m.animation(name)
                .unwrap()
                .frames
                .iter()
                .map(|f| red(&c.compose_frame(f, None, 1)))
                .collect()
        };
        let rest = counts("RestPose")[0];
        assert!(rest > 300, "{ch:?}: {rest}");
        // Show: the shell at full size with the crab all inside, then a peek, then out.
        let show = counts("Show");
        assert_eq!(show[3], 0, "{ch:?}");
        assert!(show[5] > 0 && show[5] < rest / 2, "{ch:?}: {show:?}");
        assert_eq!(*show.last().unwrap(), rest);
        let hide = counts("Hide");
        assert_eq!(hide[0], rest);
        assert_eq!(hide[3..], vec![0; hide.len() - 3], "{ch:?}");
        let duck = counts("Idle1_3");
        assert!(duck.contains(&0), "{ch:?}: {duck:?}");
        assert_eq!(*duck.last().unwrap(), rest);
        let sleep = counts("Idle3_1");
        let half = sleep.iter().filter(|&&n| n > 0 && n < rest / 2).count();
        assert!(half >= 4, "{ch:?}: asleep half inside: {sleep:?}");
    }
}

/// Pixels of a picture in the colour of Cron's clock hands (Role::Hands).
fn hands(p: &bentwire_character::Rgba) -> Vec<usize> {
    p.data
        .chunks(4)
        .enumerate()
        .filter(|(_, c)| *c == [0x2c, 0x3c, 0x5c, 0xff])
        .map(|(i, _)| i)
        .collect()
}

/// Cron's own touches within the shared table: its hands spin through Processing (no gear),
/// it rings on Alert and GetAttention (the hammer swings, so the frames differ), its minute
/// hand ticks on in Idle1_3, and it has its sounds.
#[test]
fn a_char_1_cron_spins_its_hands_and_rings() {
    for ch in CHARS.into_iter().filter(|c| c.design.id == "cron") {
        let c = loaded(ch);
        let m = &c.manifest;
        for id in ["show", "hide", "ring", "tick"] {
            assert!(m.sounds.iter().any(|(s, _)| s == id), "{ch:?} {id}");
        }
        let frames = |name: &str| -> Vec<Vec<usize>> {
            m.animation(name)
                .unwrap()
                .frames
                .iter()
                .map(|f| hands(&c.compose_frame(f, None, 1)))
                .collect()
        };
        let rest = frames("RestPose").remove(0);
        assert!(rest.len() > 10, "{ch:?}: {}", rest.len());
        // Processing: the hands stand differently from one turn frame to the next.
        let p = frames("Processing");
        let turn = &p[1..9];
        for w in turn.windows(2) {
            assert!(!w[0].is_empty() && w[0] != w[1], "{ch:?}");
        }
        let mut distinct = turn.to_vec();
        distinct.sort();
        distinct.dedup();
        assert!(distinct.len() >= 4, "{ch:?}: {}", distinct.len());
        assert_eq!(*p.last().unwrap(), rest, "{ch:?}");
        // Idle1_3: the minute hand moves on and comes back to rest.
        let tick = frames("Idle1_3");
        assert!(tick.iter().any(|h| *h != rest), "{ch:?}");
        assert_eq!(*tick.last().unwrap(), rest, "{ch:?}");
        // Ringing: consecutive Alert frames swing the other way.
        let a = &m.animation("Alert").unwrap().frames;
        let pic = |i: usize| c.compose_frame(&a[i], None, 1).data;
        assert!(pic(1) != pic(2) && pic(2) != pic(3), "{ch:?}");
        assert_eq!(a[0].sound.as_deref(), Some("ring"));
        assert_eq!(
            m.animation("Idle1_3").unwrap().frames[0].sound.as_deref(),
            Some("tick")
        );
    }
}

/// Pixels of a picture in one colour, fully opaque.
fn colour(p: &bentwire_character::Rgba, rgb: [u8; 3]) -> usize {
    p.data
        .chunks(4)
        .filter(|c| c[..3] == rgb && c[3] == 0xff)
        .count()
}

/// Blink's own touches within the shared table: Idle1_3 blinks the block off (hollow) and on
/// again, Writing types a line (a key click on each new character, the text growing),
/// Searching turns the block into an I-beam, its processing spinner turns, and it has its
/// sounds.
#[test]
fn a_char_1_blink_blinks_types_and_searches_as_an_i_beam() {
    // Role::Phosphor and Role::PhosphorLight.
    const BODY: [u8; 3] = [0x52, 0xd6, 0x7e];
    const TEXT: [u8; 3] = [0xb8, 0xf6, 0xc8];
    for ch in CHARS.into_iter().filter(|c| c.design.id == "blink") {
        let c = loaded(ch);
        let m = &c.manifest;
        for id in ["show", "hide", "key", "bell"] {
            assert!(m.sounds.iter().any(|(s, _)| s == id), "{ch:?} {id}");
        }
        let pics = |name: &str| -> Vec<bentwire_character::Rgba> {
            m.animation(name)
                .unwrap()
                .frames
                .iter()
                .map(|f| c.compose_frame(f, None, 1))
                .collect()
        };
        let rest = colour(&pics("RestPose")[0], BODY);
        assert!(rest > 500, "{ch:?}: {rest}");
        // Idle1_3: off (only the edge left) and back on.
        let blink: Vec<usize> = pics("Idle1_3").iter().map(|p| colour(p, BODY)).collect();
        assert!(blink.iter().any(|&n| n < rest / 3), "{ch:?}: {blink:?}");
        assert_eq!(*blink.last().unwrap(), rest, "{ch:?}");
        // Writing: a key click on each new character, and the line grows with them.
        let w = m.animation("Writing").unwrap();
        let keys: Vec<usize> = (0..w.frames.len())
            .filter(|&i| w.frames[i].sound.as_deref() == Some("key"))
            .collect();
        assert!(keys.len() >= 4, "{ch:?}: {keys:?}");
        let text: Vec<usize> = pics("Writing").iter().map(|p| colour(p, TEXT)).collect();
        for k in keys[..4].windows(2) {
            assert!(text[k[1]] > text[k[0]], "{ch:?}: {text:?}");
        }
        // The line stands clear of the cursor and its arms: whole columns between without a
        // solid pixel (the translucent shadow may reach under the line's end).
        for &k in &keys {
            let p = &pics("Writing")[k];
            let used: Vec<bool> = (0..p.width)
                .map(|x| (0..p.height).any(|y| p.alpha(x, y) >= 128))
                .collect();
            let first = used.iter().position(|&u| u).unwrap();
            let gap = used[first..]
                .iter()
                .skip_while(|&&u| u)
                .take_while(|&&u| !u);
            assert!(gap.count() >= 3, "{ch:?}: frame {k}");
        }
        // Searching: the I-beam is much narrower than the block.
        let search: Vec<usize> = pics("Searching").iter().map(|p| colour(p, BODY)).collect();
        assert!(
            search.iter().any(|&n| n > 0 && n < rest * 2 / 3),
            "{ch:?}: {search:?}"
        );
        assert_eq!(*search.last().unwrap(), rest, "{ch:?}");
        // Processing: the spinner stands differently from one frame to the next.
        let p = pics("Processing");
        for w in p[1..9].windows(2) {
            assert!(w[0].data != w[1].data, "{ch:?}");
        }
    }
}

/// Greybeard's own touches within the shared table: Idle1_3 sips from a mug (yellow, a sip
/// sound on the way up) and ends on rest, Think strokes the beard (the hand
/// moves between held frames), the searching animations peer over the glasses without a
/// magnifier, and he has his sounds.
#[test]
fn a_char_1_greybeard_sips_strokes_his_beard_and_peers_over_his_glasses() {
    // Role::Yellow: the mug; Role::Blue: the magnifier's glass of the shared table.
    const MUG: [u8; 3] = [0xf8, 0xcc, 0x30];
    const BLUE: [u8; 3] = [0x9c, 0xd0, 0xf4];
    for ch in CHARS.into_iter().filter(|c| c.design.id == "greybeard") {
        let c = loaded(ch);
        let m = &c.manifest;
        for id in ["show", "hide", "sip"] {
            assert!(m.sounds.iter().any(|(s, _)| s == id), "{ch:?} {id}");
        }
        let pics = |name: &str| -> Vec<bentwire_character::Rgba> {
            m.animation(name)
                .unwrap()
                .frames
                .iter()
                .map(|f| c.compose_frame(f, None, 1))
                .collect()
        };
        let rest = pics("RestPose").remove(0);
        assert_eq!(colour(&rest, MUG), 0, "{ch:?}");
        // Idle1_3: the mug comes up with a sip and goes away again.
        let sip = pics("Idle1_3");
        assert!(
            sip.iter().filter(|p| colour(p, MUG) > 30).count() >= 4,
            "{ch:?}"
        );
        assert!(sip.last().unwrap().data == rest.data, "{ch:?}");
        let idle = m.animation("Idle1_3").unwrap();
        let at = idle
            .frames
            .iter()
            .position(|f| f.sound.as_deref() == Some("sip"))
            .unwrap();
        assert!(at > 0 && colour(&sip[at], MUG) > 30, "{ch:?}: {at}");
        // Think: the hand strokes the beard, so the held frames differ from one to the next.
        let think = pics("Think");
        for w in think[3..7].windows(2) {
            assert!(w[0].data != w[1].data, "{ch:?}");
        }
        // Searching: no magnifier, but not the rest pose either; back to rest at the end.
        let search = pics("Searching");
        assert!(search.iter().all(|p| colour(p, BLUE) == 0), "{ch:?}");
        assert!(search[3].data != rest.data, "{ch:?}");
        assert!(search.last().unwrap().data == rest.data, "{ch:?}");
    }
}

/// Floppy's own touches within the shared table: the writing animations (Save among them)
/// slide the shutter open (the brown disc shows) and seek once per line, Idle1_3 opens the
/// shutter with a seek and closes it again, the label carries its line of text, and it has its
/// sounds.
#[test]
fn a_char_1_floppy_opens_its_shutter_and_seeks_when_it_saves() {
    // Role::Hollow: the disc behind the open shutter; Role::Hands: the label's text.
    const DISC: [u8; 3] = [0x4c, 0x26, 0x24];
    const TEXT: [u8; 3] = [0x2c, 0x3c, 0x5c];
    for ch in CHARS.into_iter().filter(|c| c.design.id == "floppy") {
        let c = loaded(ch);
        let m = &c.manifest;
        for id in ["show", "hide", "seek"] {
            assert!(m.sounds.iter().any(|(s, _)| s == id), "{ch:?} {id}");
        }
        let pics = |name: &str| -> Vec<bentwire_character::Rgba> {
            m.animation(name)
                .unwrap()
                .frames
                .iter()
                .map(|f| c.compose_frame(f, None, 1))
                .collect()
        };
        let rest = pics("RestPose").remove(0);
        assert_eq!(colour(&rest, DISC), 0, "{ch:?}");
        let text = colour(&rest, TEXT);
        assert!(text >= 40, "{ch:?}: {text}");
        for name in ["Save", "Writing", "Idle1_3"] {
            let a = m.animation(name).unwrap();
            let p = pics(name);
            let seeks: Vec<usize> = (0..a.frames.len())
                .filter(|&i| a.frames[i].sound.as_deref() == Some("seek"))
                .collect();
            assert!(!seeks.is_empty(), "{ch:?} {name}");
            for &i in &seeks {
                assert!(colour(&p[i], DISC) > 10, "{ch:?} {name} {i}");
            }
            assert!(p.last().unwrap().data == rest.data, "{ch:?} {name}");
        }
        let writing = m.animation("Writing").unwrap();
        let seeks = writing
            .frames
            .iter()
            .filter(|f| f.sound.as_deref() == Some("seek"))
            .count();
        assert!(seeks >= 4, "{ch:?}: {seeks}");
    }
}
