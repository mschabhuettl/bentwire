//! Engine tests (fake clock, scripted draws, synthetic characters).

use std::collections::HashMap;
use std::sync::Arc;

use crate::Core;
use crate::api::*;
use crate::draws::ScriptedDraws;
use crate::model::*;
use crate::speak::tests::Fixed;

pub fn fr(ms: u32) -> Frame {
    Frame {
        ms,
        has_picture: true,
        ..Default::default()
    }
}

pub fn anim(name: &str, frames: Vec<Frame>) -> Animation {
    Animation {
        name: name.into(),
        frames,
        available: true,
        ..Default::default()
    }
}

/// A complete synthetic agent character: every state has one animation `<State>A` of
/// `ms` ms (one frame), plus `extra` animations.
pub fn character(id: &str, ms: u32) -> CharacterModel {
    let mut m = CharacterModel::new(id, Family::Agent, (100, 100));
    m.info.push(InfoEntry {
        lang: "en".into(),
        name: format!("Name {id}"),
        description: format!("Desc {id}"),
        extra: String::new(),
    });
    for st in [
        "Showing",
        "Hiding",
        "Speaking",
        "IdlingLevel1",
        "IdlingLevel2",
        "IdlingLevel3",
        "MovingLeft",
        "MovingRight",
        "MovingUp",
        "MovingDown",
        "GesturingLeft",
        "GesturingRight",
        "GesturingUp",
        "GesturingDown",
    ] {
        let a = format!("{st}A");
        m.animations.push(anim(&a, vec![fr(ms)]));
        m.states.push((st.into(), vec![a]));
    }
    for a in ["Wave", "Explain", "Greeting", "RestPose"] {
        m.animations.push(anim(a, vec![fr(ms)]));
    }
    m
}

/// Synthetic characters. With `installed`, only those ids are installed: they load, and
/// a rescan reports them (B-CHAR-1 on use).
struct Loader(HashMap<String, Arc<CharacterModel>>, Option<Installed>);

pub type Installed = std::rc::Rc<std::cell::RefCell<Vec<String>>>;

impl CharacterLoader for Loader {
    fn load(&mut self, id: &str) -> Result<Arc<CharacterModel>, String> {
        if let Some(i) = &self.1
            && !i.borrow().iter().any(|x| x == id)
        {
            return Err(format!("{id} not installed"));
        }
        self.0
            .get(id)
            .cloned()
            .ok_or_else(|| format!("cannot load {id}"))
    }

    fn rescan(&mut self) -> Option<Vec<CatalogEntry>> {
        let i = self.1.as_ref()?.borrow();
        Some(
            i.iter()
                .filter_map(|id| self.0.get(id))
                .map(|c| CatalogEntry {
                    id: c.id.clone(),
                    info: c.info.clone(),
                    display: c.display,
                })
                .collect(),
        )
    }
}

pub struct T {
    pub core: Core,
    pub now: Ms,
    pub log: Vec<(Ms, Output)>,
    token: u64,
}

pub fn output(w: i32, h: i32) -> OutputInfo {
    OutputInfo {
        id: 1,
        rect: Rect::new(0, 0, w, h),
        scale: 1.0,
    }
}

impl T {
    pub fn with(chars: Vec<CharacterModel>, state: Option<StateFile>, draws: Vec<u32>) -> T {
        Self::with_config(chars, state, draws, Config::default())
    }

    pub fn with_config(
        chars: Vec<CharacterModel>,
        state: Option<StateFile>,
        draws: Vec<u32>,
        config: Config,
    ) -> T {
        Self::with_loader(chars, None, state, draws, config)
    }

    /// `chars` can be installed; `installed` is what is installed now (rescans see changes).
    pub fn installed(
        chars: Vec<CharacterModel>,
        installed: &[&str],
        state: Option<StateFile>,
    ) -> (T, Installed) {
        let i: Installed = std::rc::Rc::new(std::cell::RefCell::new(
            installed.iter().map(|s| s.to_string()).collect(),
        ));
        let t = Self::with_loader(chars, Some(i.clone()), state, vec![], Config::default());
        (t, i)
    }

    fn with_loader(
        chars: Vec<CharacterModel>,
        installed: Option<Installed>,
        state: Option<StateFile>,
        draws: Vec<u32>,
        config: Config,
    ) -> T {
        let catalog = chars
            .iter()
            .filter(|c| {
                installed
                    .as_ref()
                    .is_none_or(|i| i.borrow().contains(&c.id))
            })
            .map(|c| CatalogEntry {
                id: c.id.clone(),
                info: c.info.clone(),
                display: c.display,
            })
            .collect();
        let map = chars
            .into_iter()
            .map(|c| (c.id.clone(), Arc::new(c)))
            .collect();
        let core = Core::new(CoreInit {
            config,
            locale: LocaleEnv::default(),
            state,
            catalog,
            loader: Box::new(Loader(map, installed)),
            metrics: Box::new(Fixed { cw: 7, lh: 13 }),
            draws: Box::new(ScriptedDraws::new(draws)),
            outputs: vec![output(1920, 1080)],
            local_hour: 12,
        });
        let mut t = T {
            core,
            now: 0,
            log: Vec::new(),
            token: 0,
        };
        let o = t.core.start(0);
        t.record(o);
        t
    }

    /// Started, visible character at (500, 500) with Show done, log cleared.
    pub fn visible(m: CharacterModel) -> T {
        let st = StateFile {
            character: m.id.clone(),
            left: 500,
            top: 500,
            visible: true,
            chosen: true,
            ..Default::default()
        };
        let mut t = T::with(vec![m], Some(st), vec![]);
        t.run_until_idle_armed();
        t.log.clear();
        t
    }

    fn record(&mut self, o: Vec<Output>) {
        for x in o {
            self.log.push((self.now, x));
        }
    }

    /// Fake clock: visit each deadline in turn (recording outputs at their time).
    pub fn advance(&mut self, to: Ms) {
        while let Some(d) = self.core.next_deadline() {
            if d > to {
                break;
            }
            let d = d.max(self.now);
            let o = self.core.tick(d);
            self.now = d;
            self.record(o);
        }
        let o = self.core.tick(to);
        self.now = to;
        self.record(o);
    }

    /// Advance until the queue is idle (idle timer armed) or `limit`.
    pub fn run_until_idle_armed(&mut self) {
        // Show at start takes one animation; advance past it without firing idle.
        let target = self.now + 1000;
        while let Some(d) = self.core.next_deadline() {
            if d > target
                || self
                    .log
                    .iter()
                    .any(|(_, o)| is_sig(o, |s| matches!(s, Signal::IdleStart)))
            {
                break;
            }
            if d >= self.now + 4000 {
                break;
            }
            self.advance(d);
        }
    }

    pub fn ev(&mut self, e: Event) {
        let o = self.core.handle(self.now, e);
        self.record(o);
    }

    pub fn call_as(&mut self, sender: &str, c: Call) -> Result<ReplyValue, MethodError> {
        self.token += 1;
        let token = self.token;
        let start = self.log.len();
        self.ev(Event::Call {
            token,
            sender: sender.into(),
            call: c,
        });
        self.log[start..]
            .iter()
            .find_map(|(_, o)| match o {
                Output::Reply { token: t, result } if *t == token => Some(result.clone()),
                _ => None,
            })
            .expect("reply")
    }

    pub fn call(&mut self, c: Call) -> Result<ReplyValue, MethodError> {
        self.call_as(":1.1", c)
    }

    pub fn req(&mut self, c: Call) -> u32 {
        match self.call(c) {
            Ok(ReplyValue::RequestId(id)) => id,
            r => panic!("expected request id, got {r:?}"),
        }
    }

    pub fn signals(&self) -> Vec<(Ms, Signal)> {
        self.log
            .iter()
            .filter_map(|(t, o)| match o {
                Output::Signal { signal, .. } => Some((*t, signal.clone())),
                _ => None,
            })
            .collect()
    }

    pub fn complete_of(&self, id: u32) -> Option<(Ms, u32, String)> {
        self.signals().into_iter().find_map(|(t, s)| match s {
            Signal::RequestComplete {
                id: i,
                status,
                reason,
            } if i == id => Some((t, status, reason)),
            _ => None,
        })
    }

    pub fn count(&self, f: impl Fn(&Signal) -> bool) -> usize {
        self.signals().iter().filter(|(_, s)| f(s)).count()
    }

    pub fn press(&mut self, kind: PointerKind, surface: Surface, button: u32, x: i32, y: i32) {
        self.ev(Event::Pointer(PointerEvent {
            kind,
            surface,
            button,
            modifiers: 0,
            x,
            y,
        }));
    }

    pub fn pos(&self) -> (i32, i32) {
        let p = self.core.properties();
        (p.left, p.top)
    }
}

fn is_sig(o: &Output, f: impl Fn(&Signal) -> bool) -> bool {
    matches!(o, Output::Signal { signal, .. } if f(signal))
}

// ---------- startup, show, hide ----------

#[test]
fn b_cfg_3_first_run_and_b_char_4() {
    let t = T::with(
        vec![character("zeta", 100), character("clippit", 100)],
        None,
        vec![],
    );
    let p = t.core.properties();
    assert_eq!(p.character, "clippit");
    // Right edge 48 px and bottom edge 96 px inside the first output.
    assert_eq!((p.left, p.top), (1920 - 48 - 100, 1080 - 96 - 100));
    // Visible: an animated Show with cause 4.
    assert!(t.signals().contains(&(0, Signal::Shown { cause: 4 })));
    assert!(p.visible);
}

#[test]
fn b_char_4_state_then_config_then_sorted() {
    let st = StateFile {
        character: "beta".into(),
        left: 1,
        top: 2,
        visible: false,
        chosen: true,
        ..Default::default()
    };
    let t = T::with(
        vec![character("alpha", 1), character("beta", 1)],
        Some(st),
        vec![],
    );
    let p = t.core.properties();
    assert_eq!(
        (p.character.as_str(), p.left, p.top, p.visible),
        ("beta", 1, 2, false)
    );
    let cfg = Config {
        character: Some("beta".into()),
        ..Config::default()
    };
    let t = T::with_config(
        vec![character("alpha", 1), character("beta", 1)],
        None,
        vec![],
        cfg,
    );
    assert_eq!(t.core.properties().character, "beta");
    let t = T::with(vec![character("b", 1), character("a", 1)], None, vec![]);
    assert_eq!(t.core.properties().character, "a");
    // None loads: no character, methods fail with NoCharacter.
    let mut t = T::with(vec![], None, vec![]);
    let e = t.call(Call::Play("Wave".into())).unwrap_err();
    assert_eq!(e.name, errors::NO_CHARACTER);
    assert_eq!(t.core.scene().tray.icon_character, None);
}

#[test]
fn b_char_4_b_cfg_2_unchosen_state_keeps_position_only() {
    // Not chosen (B-CFG-2): step 1 is skipped, position and visibility are kept.
    let st = StateFile {
        character: "wire".into(),
        left: 1,
        top: 2,
        visible: false,
        chosen: false,
        ..Default::default()
    };
    let t = T::with(
        vec![character("wire", 1), character("clippit", 1)],
        Some(st),
        vec![],
    );
    let p = t.core.properties();
    assert_eq!(
        (p.character.as_str(), p.left, p.top, p.visible),
        ("clippit", 1, 2, false)
    );
}

#[test]
fn b_cfg_3_saved_position_is_pulled_inside_at_start() {
    let st = |left, top| StateFile {
        character: "wire".into(),
        left,
        top,
        chosen: true,
        ..Default::default()
    };
    // Saved for the 96 px placeholder at the bottom right; wire is 128 px.
    let t = T::with(
        vec![CharacterModel::new("wire", Family::Agent, (128, 128))],
        Some(st(1920 - 96, 1080 - 96)),
        vec![],
    );
    let p = t.core.properties();
    assert_eq!((p.left, p.top), (1920 - 128, 1080 - 128));
    assert!(
        !t.signals()
            .iter()
            .any(|s| matches!(s.1, Signal::Move { .. }))
    );
    // Inside: kept. On an output that is gone: onto the first output.
    let t = T::with(vec![character("wire", 1)], Some(st(5, 7)), vec![]);
    assert_eq!((t.core.properties().left, t.core.properties().top), (5, 7));
    let t = T::with(vec![character("wire", 1)], Some(st(-3000, 50)), vec![]);
    assert_eq!((t.core.properties().left, t.core.properties().top), (0, 50));
}

fn last_persist(t: &T) -> Option<StateFile> {
    t.log.iter().rev().find_map(|(_, o)| match o {
        Output::PersistState(s) => Some(s.clone()),
        _ => None,
    })
}

fn open_gallery(t: &mut T) {
    let (x, y) = t.pos();
    t.press(PointerKind::Press, Surface::Character, 2, x + 1, y + 1);
    t.press(PointerKind::Release, Surface::Character, 2, x + 1, y + 1);
    t.ev(Event::Menu(MenuInput::Activate(3)));
    assert!(t.core.scene().office_balloon.is_some(), "gallery open");
}

fn key(t: &mut T, k: Key) {
    t.ev(Event::Key {
        key: k,
        modifiers: 0,
    });
}

#[test]
fn b_char_4_b_cfg_2_chosen_by_select_and_gallery_ok() {
    let chars = || {
        vec![
            character("a", 100),
            character("b", 100),
            character("c", 100),
        ]
    };
    // Gallery Next then Cancel is no choice; Next then OK is.
    let mut t = T::with(chars(), None, vec![]);
    t.advance(1000);
    open_gallery(&mut t);
    key(&mut t, Key::Char('n'));
    key(&mut t, Key::Escape);
    t.advance(t.now + 2000);
    assert_eq!(last_persist(&t).map(|s| s.chosen), Some(false));
    open_gallery(&mut t);
    key(&mut t, Key::Char('n'));
    let ok = t.core.scene().office_balloon.unwrap().buttons[2].rect;
    t.press(
        PointerKind::Press,
        Surface::OfficeBalloon,
        1,
        ok.x + 1,
        ok.y + 1,
    );
    t.press(
        PointerKind::Release,
        Surface::OfficeBalloon,
        1,
        ok.x + 1,
        ok.y + 1,
    );
    assert!(
        t.core.scene().office_balloon.is_none(),
        "OK closed the gallery"
    );
    t.advance(t.now + 2000);
    let s = last_persist(&t).unwrap();
    assert_eq!((s.character.as_str(), s.chosen), ("b", true));
    // Select is a choice.
    let mut t = T::with(chars(), None, vec![]);
    t.advance(1000);
    t.call(Call::Select("c".into())).unwrap();
    t.advance(t.now + 2000);
    let s = last_persist(&t).unwrap();
    assert_eq!((s.character.as_str(), s.chosen), ("c", true));
}

#[test]
fn b_char_1_rescan_on_use_and_b_char_4_default_when_not_chosen() {
    let all = || {
        vec![
            character("wire", 100),
            character("clippit", 100),
            character("merlin", 100),
        ]
    };
    let ids = |t: &mut T| match t.call(Call::ListCharacters).unwrap() {
        ReplyValue::Characters(v) => v.into_iter().map(|c| c.0).collect::<Vec<_>>(),
        r => panic!("{r:?}"),
    };
    let (mut t, inst) = T::installed(all(), &["wire"], None);
    t.advance(1000);
    assert_eq!(t.core.properties().character, "wire");
    // Installed while running: Select finds it without a restart, and it is a choice.
    inst.borrow_mut().push("merlin".into());
    t.call(Call::Select("merlin".into())).unwrap();
    assert_eq!(t.core.properties().character, "merlin");
    // Chosen: a rescan that brings clippit keeps the choice.
    inst.borrow_mut().push("clippit".into());
    assert_eq!(ids(&mut t), ["clippit", "merlin", "wire"]);
    assert_eq!(t.core.properties().character, "merlin");

    // Never chosen: the rescan of ListCharacters switches to the default, clippit.
    let (mut t, inst) = T::installed(all(), &["wire"], None);
    t.advance(1000);
    let pos = t.pos();
    inst.borrow_mut().push("clippit".into());
    assert_eq!(ids(&mut t), ["clippit", "wire"]);
    assert_eq!(t.core.properties().character, "clippit");
    assert_eq!(t.pos(), pos, "same size: same place");
    t.advance(t.now + 2000);
    assert_eq!(last_persist(&t).map(|s| s.chosen), Some(false));
    // Removed again: back to Wire.
    inst.borrow_mut().retain(|i| i != "clippit");
    assert_eq!(ids(&mut t), ["wire"]);
    assert_eq!(t.core.properties().character, "wire");
    // The SIGHUP Catalog event applies the default too.
    inst.borrow_mut().push("clippit".into());
    t.ev(Event::Catalog(vec![
        CatalogEntry {
            id: "wire".into(),
            info: vec![],
            display: (100, 100),
        },
        CatalogEntry {
            id: "clippit".into(),
            info: vec![],
            display: (100, 100),
        },
    ]));
    assert_eq!(t.core.properties().character, "clippit");

    // The gallery rescans when it opens: the new character is a candidate (Back enabled).
    let (mut t, inst) = T::installed(all(), &["wire"], None);
    t.advance(1000);
    inst.borrow_mut().push("merlin".into());
    open_gallery(&mut t);
    assert_eq!(t.core.properties().character, "wire");
    let s = t.core.scene().office_balloon.unwrap();
    assert_ne!(s.buttons[0].state, ControlState::Disabled);
    key(&mut t, Key::Char('b'));
    assert_eq!(t.core.properties().character, "merlin");
    // A rescan while the gallery is open keeps the candidate and switches nothing.
    inst.borrow_mut().push("clippit".into());
    assert_eq!(ids(&mut t), ["clippit", "merlin", "wire"]);
    assert_eq!(t.core.properties().character, "merlin");
    let s = t.core.scene().office_balloon.unwrap();
    assert_ne!(
        s.buttons[0].state,
        ControlState::Disabled,
        "clippit is before merlin"
    );
    assert_eq!(s.heading[0].runs[0].text, "Name");
}

/// #50: a rescan that no longer finds the chosen character shows the default but keeps the
/// choice; once the character is back (rescan or restart) it is current again. Only a new
/// choice replaces it.
#[test]
fn b_char_4_a_removed_chosen_character_stays_the_choice() {
    let all = || {
        vec![
            character("wire", 100),
            character("merlin", 100),
            character("genie", 100),
        ]
    };
    let ids = |t: &mut T| t.call(Call::ListCharacters).unwrap();
    let (mut t, inst) = T::installed(all(), &["wire", "merlin"], None);
    t.advance(1000);
    t.call(Call::Select("merlin".into())).unwrap();
    inst.borrow_mut().retain(|i| i != "merlin");
    ids(&mut t);
    assert_eq!(t.core.properties().character, "wire");
    t.advance(t.now + 2000);
    let s = last_persist(&t).unwrap();
    assert_eq!((s.character.as_str(), s.chosen), ("merlin", true));
    // Back: current again.
    inst.borrow_mut().push("merlin".into());
    ids(&mut t);
    assert_eq!(t.core.properties().character, "merlin");
    // A restart while it is missing shows the default and keeps the choice.
    let (mut t, inst) = T::installed(all(), &["wire"], Some(s.clone()));
    t.advance(1000);
    assert_eq!(t.core.properties().character, "wire");
    t.advance(t.now + 2000);
    assert_eq!(
        last_persist(&t).map(|s| (s.character, s.chosen)),
        Some(("merlin".into(), true))
    );
    inst.borrow_mut().push("merlin".into());
    ids(&mut t);
    assert_eq!(t.core.properties().character, "merlin");
    // A new choice replaces it: genie stays when merlin comes back.
    inst.borrow_mut().retain(|i| i != "merlin");
    inst.borrow_mut().push("genie".into());
    t.call(Call::Select("genie".into())).unwrap();
    inst.borrow_mut().push("merlin".into());
    ids(&mut t);
    assert_eq!(t.core.properties().character, "genie");
}

#[test]
fn b_char_4_rescan_installs_a_character_when_none_loaded() {
    let (mut t, inst) = T::installed(vec![character("clippit", 100)], &[], None);
    t.advance(1000);
    assert_eq!(
        t.call(Call::Play("Wave".into())).unwrap_err().name,
        errors::NO_CHARACTER
    );
    inst.borrow_mut().push("clippit".into());
    t.call(Call::ListCharacters).unwrap();
    let p = t.core.properties();
    assert_eq!(p.character, "clippit");
    // B-CFG-3 first-run place and an animated Show.
    assert_eq!((p.left, p.top), (1920 - 48 - 100, 1080 - 96 - 100));
    assert!(
        t.signals()
            .iter()
            .any(|(_, s)| *s == Signal::Shown { cause: 4 })
    );
}

/// B-CHAR-6: the hint is an internal Speak whose balloon does not hide by itself (the
/// character's AutoHide is on); it stays until a click on the character (R-BAL-10).
#[test]
fn b_char_6_install_hint_is_an_internal_speak_and_stays_until_clicked() {
    let mut t = T::visible(character("wire", 0));
    let now = t.now;
    t.ev(Event::InstallHint);
    let mut seen = String::new();
    for _ in 0..600 {
        t.advance(t.now + 100);
        if let Some(b) = t.core.scene().agent_balloon {
            seen = b.lines.join(" ");
        }
    }
    assert!(
        t.signals()
            .iter()
            .any(|(t, s)| *t >= now && *s == Signal::BalloonShown)
    );
    assert_eq!(t.count(|s| matches!(s, Signal::RequestStart { .. })), 0);
    assert!(
        seen.ends_with("bentwire characters install classics"),
        "{seen:?}"
    );
    // Still there after 60 s; a click on the character hides it.
    assert!(t.core.scene().agent_balloon.is_some(), "kept after 60 s");
    assert_eq!(t.count(|s| *s == Signal::BalloonHidden), 0);
    t.press(PointerKind::Press, Surface::Character, 1, 510, 510);
    t.press(PointerKind::Release, Surface::Character, 1, 510, 510);
    assert!(t.core.scene().agent_balloon.is_none());
    assert_eq!(t.count(|s| *s == Signal::BalloonHidden), 1);
    // A client Speak keeps the character's AutoHide.
    t.req(Call::Speak("a".into()));
    t.advance(t.now + 10_000);
    assert!(t.core.scene().agent_balloon.is_none(), "client Speak hides");
}

#[test]
fn r_show_1_and_r_show_2() {
    let mut t = T::visible(character("c", 200));
    let id = t.req(Call::Show { fast: false });
    // Already visible: completes, no Shown signal.
    assert_eq!(t.complete_of(id).unwrap().1, 0);
    assert_eq!(t.count(|s| matches!(s, Signal::Shown { .. })), 0);
    let id = t.req(Call::Hide { fast: false });
    // Hiding plays first (200 ms), then unmap and Hidden(3).
    assert!(t.core.scene().character.unwrap().mapped);
    t.advance(t.now + 200);
    assert_eq!(t.complete_of(id).unwrap().0, t.now);
    assert!(!t.core.scene().character.unwrap().mapped);
    assert!(
        t.signals()
            .iter()
            .any(|(_, s)| *s == Signal::Hidden { cause: 3 })
    );
    assert_eq!(t.core.properties().visibility_cause, 3);
    let id = t.req(Call::Hide { fast: true });
    assert_eq!(t.complete_of(id).unwrap().1, 0);
    assert_eq!(t.count(|s| matches!(s, Signal::Hidden { .. })), 1);
    let now = t.now;
    let id = t.req(Call::Show { fast: false });
    assert!(t.signals().contains(&(now, Signal::Shown { cause: 4 })));
    t.advance(now + 200);
    assert_eq!(t.complete_of(id).unwrap().0, now + 200);
}

#[test]
fn b_show_3_fast_show_picture() {
    let mut t = T::visible(character("c", 100));
    t.req(Call::Hide { fast: true });
    t.req(Call::Show { fast: true });
    match t.core.scene().character.unwrap().picture {
        Picture::Frame {
            animation, frame, ..
        } => assert_eq!((animation.as_str(), frame), ("RestPose", 0)),
        p => panic!("{p:?}"),
    }
    // Without RestPose: last frame of the first Showing member.
    let mut m = character("d", 100);
    m.animations.retain(|a| a.name != "RestPose");
    m.animations[0].frames.push(fr(100));
    let mut t = T::visible(m);
    t.req(Call::Hide { fast: true });
    t.req(Call::Show { fast: true });
    match t.core.scene().character.unwrap().picture {
        Picture::Frame {
            animation, frame, ..
        } => assert_eq!((animation.as_str(), frame), ("ShowingA", 1)),
        p => panic!("{p:?}"),
    }
    // office97: the rest pose.
    let mut o = CharacterModel::new("o", Family::Office97, (50, 50));
    o.office97.as_mut().unwrap().rest_pose = Some(7);
    let mut t = T::visible(o);
    t.req(Call::Hide { fast: true });
    t.req(Call::Show { fast: true });
    assert_eq!(t.core.scene().character.unwrap().picture, Picture::Pose(7));
    // Nothing: empty.
    let mut t = T::visible(CharacterModel::new("e", Family::Agent, (5, 5)));
    t.req(Call::Hide { fast: true });
    t.req(Call::Show { fast: true });
    assert_eq!(t.core.scene().character.unwrap().picture, Picture::Empty);
}

#[test]
fn r_anim_9_hidden_play_fails() {
    let mut t = T::visible(character("c", 100));
    t.req(Call::Hide { fast: true });
    let id = t.req(Call::Play("Wave".into()));
    let (_, st, reason) = t.complete_of(id).unwrap();
    assert_eq!((st, reason.as_str()), (1, errors::HIDDEN));
    // GestureAt runs invisibly and completes with Hidden.
    let id = t.req(Call::GestureAt { x: 0, y: 550 });
    assert!(t.complete_of(id).is_none());
    t.advance(t.now + 100);
    let (_, st, reason) = t.complete_of(id).unwrap();
    assert_eq!((st, reason.as_str()), (1, errors::HIDDEN));
}

// ---------- queue ----------

#[test]
fn r_q_1_b_q_1_ids_and_reply_before_signals() {
    let mut t = T::visible(character("c", 100));
    let start = t.log.len();
    let a = t.req(Call::Play("Wave".into()));
    let b = t.req(Call::Play("Wave".into()));
    assert!(a >= 1 && b == a + 1);
    // The reply precedes RequestStart of the same request.
    let first_reply = t.log[start..]
        .iter()
        .position(|(_, o)| matches!(o, Output::Reply { .. }))
        .unwrap();
    let first_start = t.log[start..]
        .iter()
        .position(|(_, o)| is_sig(o, |s| matches!(s, Signal::RequestStart { .. })))
        .unwrap();
    assert!(first_reply < first_start);
    t.advance(t.now + 1000);
    let ca = t.complete_of(a).unwrap();
    let cb = t.complete_of(b).unwrap();
    assert!(ca.0 < cb.0, "strict FIFO");
}

#[test]
fn b_q_2_r_q_5_unicast_and_events() {
    let mut t = T::visible(character("c", 100));
    let id = t.req(Call::Play("Wave".into()));
    t.advance(t.now + 100);
    let targeted: Vec<_> = t
        .log
        .iter()
        .filter_map(|(_, o)| match o {
            Output::Signal { target, signal } => Some((target.clone(), signal.clone())),
            _ => None,
        })
        .filter(|(_, s)| {
            matches!(
                s,
                Signal::RequestStart { .. } | Signal::RequestComplete { .. }
            )
        })
        .collect();
    assert_eq!(
        targeted,
        vec![
            (Some(":1.1".into()), Signal::RequestStart { id }),
            (
                Some(":1.1".into()),
                Signal::RequestComplete {
                    id,
                    status: 0,
                    reason: String::new()
                }
            ),
        ]
    );
    // Removed before start: only RequestComplete with status 3.
    let a = t.req(Call::Play("Wave".into()));
    let b = t.req(Call::Play("Wave".into()));
    t.call(Call::Stop(b)).unwrap();
    assert_eq!(t.count(|s| *s == Signal::RequestStart { id: b }), 0);
    assert_eq!(t.complete_of(b).unwrap().1, 3);
    assert_eq!(t.count(|s| *s == Signal::RequestStart { id: a }), 1);
}

fn looping(m: &mut CharacterModel) {
    let mut f1 = fr(100);
    f1.branches = vec![Branch::Prob { target: 0, p: 100 }];
    let mut f0 = fr(100);
    f0.exit = Exit::To(2);
    f1.exit = Exit::To(2);
    m.animations.push(anim("Loop", vec![f0, f1, fr(50)]));
}

#[test]
fn r_q_6_loop_blocks_until_stop() {
    let mut m = character("c", 100);
    looping(&mut m);
    let mut t = T::visible(m);
    let a = t.req(Call::Play("Loop".into()));
    let b = t.req(Call::Play("Wave".into()));
    t.advance(t.now + 5000);
    assert!(t.complete_of(a).is_none());
    assert_eq!(t.count(|s| *s == Signal::RequestStart { id: b }), 0);
    t.call(Call::Stop(a)).unwrap();
    assert_eq!(t.complete_of(a).unwrap().1, 3);
    // The next request runs after the loop's exit (frame 2, 50 ms).
    let now = t.now;
    t.advance(now + 1000);
    assert_eq!(t.complete_of(b).unwrap().0, now + 50 + 100);
}

#[test]
fn r_q_4_b_q_4_stop_zero() {
    let mut m = character("c", 100);
    looping(&mut m);
    let mut t = T::visible(m);
    let a = t.req(Call::Play("Loop".into()));
    let b = t.req(Call::Play("Wave".into()));
    t.call(Call::Stop(0)).unwrap();
    assert_eq!(t.complete_of(a).unwrap().2, errors::INTERRUPTED);
    assert_eq!(t.complete_of(b).unwrap().1, 3);
    // Running Show/Hide continue, queued successors removed.
    let h = t.req(Call::Hide { fast: false });
    let p = t.req(Call::Play("Wave".into()));
    t.call(Call::Stop(0)).unwrap();
    assert!(t.complete_of(h).is_none());
    assert_eq!(t.complete_of(p).unwrap().1, 3);
    // The loop's exit (50 ms) runs before Hiding (100 ms).
    t.advance(t.now + 150);
    assert_eq!(t.complete_of(h).unwrap().1, 0);
    // Unknown id does nothing.
    t.call(Call::Stop(9999)).unwrap();
}

#[test]
fn b_q_5_stop_all() {
    let mut t = T::visible(character("c", 100));
    let e = t.call(Call::StopAll(vec!["bogus".into()])).unwrap_err();
    assert_eq!(e.name, errors::INVALID_ARGS);
    let h = t.req(Call::Hide { fast: false });
    let p = t.req(Call::Play("Wave".into()));
    let m = t.req(Call::MoveTo {
        x: 0,
        y: 0,
        speed: 0,
    });
    t.call(Call::StopAll(vec!["move".into()])).unwrap();
    assert_eq!(t.complete_of(m).unwrap().1, 3);
    assert!(t.complete_of(p).is_none() && t.complete_of(h).is_none());
    t.call(Call::StopAll(vec!["play".into()])).unwrap();
    assert_eq!(t.complete_of(p).unwrap().1, 3);
    assert!(t.complete_of(h).is_none());
    // Empty list stops everything, including a running Hide.
    t.call(Call::StopAll(vec![])).unwrap();
    assert_eq!(t.complete_of(h).unwrap().1, 3);
}

#[test]
fn b_q_3_hidden_moveto_r_move_4() {
    let mut t = T::visible(character("c", 100));
    t.req(Call::Hide { fast: true });
    let id = t.req(Call::MoveTo {
        x: 10,
        y: 20,
        speed: 1000,
    });
    // Phase 1 fails, the frame still moves instantly, the request fails.
    assert_eq!(t.pos(), (10, 20));
    let (_, st, reason) = t.complete_of(id).unwrap();
    assert_eq!((st, reason.as_str()), (1, errors::HIDDEN));
    assert!(t.signals().iter().any(|(_, s)| *s
        == Signal::Move {
            x: 10,
            y: 20,
            cause: 2
        }));
}

// ---------- moving ----------

#[test]
fn r_move_1_r_move_2_r_move_3_phases() {
    let mut t = T::visible(character("c", 100));
    let now = t.now;
    // From (500,500) to (650,500): the target is screen-right of the frame, so
    // MovingLeft (100 ms); slide 25 px per 40 ms (6 ticks); then Speaking (100 ms)
    // and Move(..., 2).
    let id = t.req(Call::MoveTo {
        x: 650,
        y: 500,
        speed: 1000,
    });
    match t.core.scene().character.unwrap().picture {
        Picture::Frame { animation, .. } => assert_eq!(animation, "MovingLeftA"),
        p => panic!("{p:?}"),
    }
    t.advance(now + 100 + 40);
    assert_eq!(t.pos(), (525, 500));
    t.advance(now + 100 + 240);
    assert_eq!(t.pos(), (650, 500));
    assert!(t.complete_of(id).is_none());
    t.advance(now + 440);
    assert_eq!(t.complete_of(id).unwrap(), (now + 440, 0, String::new()));
    let moves: Vec<_> = t
        .signals()
        .into_iter()
        .filter(|(_, s)| matches!(s, Signal::Move { .. }))
        .collect();
    assert_eq!(
        moves,
        vec![(
            now + 440,
            Signal::Move {
                x: 650,
                y: 500,
                cause: 2
            }
        )]
    );
    assert_eq!(t.core.properties().move_cause, 2);
    // Speed 0: placed at once, the slide emits Move itself (once).
    let id = t.req(Call::MoveTo {
        x: 0,
        y: 0,
        speed: 0,
    });
    t.advance(t.now + 1000);
    assert_eq!(t.complete_of(id).unwrap().1, 0);
    assert_eq!(
        t.count(|s| *s
            == Signal::Move {
                x: 0,
                y: 0,
                cause: 2
            }),
        1
    );
}

#[test]
fn r_move_2_drag_cancels_slide() {
    let mut t = T::visible(character("c", 0));
    let id = t.req(Call::MoveTo {
        x: 1500,
        y: 500,
        speed: 1000,
    });
    t.advance(t.now + 80);
    let (x, y) = t.pos();
    assert!(x > 500 && x < 1500);
    t.press(PointerKind::Press, Surface::Character, 1, x + 5, y + 5);
    t.press(PointerKind::Motion, Surface::Character, 1, x + 15, y + 5);
    t.advance(t.now + 2000);
    let (_, st, reason) = t.complete_of(id).unwrap();
    assert_eq!((st, reason.as_str()), (1, errors::DRAGGED));
}

#[test]
fn r_gest_1_via_core() {
    let mut t = T::visible(character("c", 100));
    t.req(Call::GestureAt { x: 0, y: 550 });
    match t.core.scene().character.unwrap().picture {
        Picture::Frame { animation, .. } => assert_eq!(animation, "GesturingRightA"),
        p => panic!("{p:?}"),
    }
}

// ---------- idle ----------

#[test]
fn b_idle_t_r_idle_1_r_idle_2_r_idle_3_vector() {
    let st = StateFile {
        character: "c".into(),
        left: 0,
        top: 0,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut m = character("c", 1000);
    // Fast Show so the queue is empty at t = 0.
    m.states.retain(|s| s.0 != "Showing");
    let mut t = T::with(vec![m], Some(st), vec![]);
    t.advance(30_000);
    assert_eq!(t.count(|s| *s == Signal::IdleStart), 1);
    // Picks at 4000, 9000, 14000 ...: observe the picture changes.
    let mut t2 = T::with(
        vec![character_idle()],
        Some(StateFile {
            character: "i".into(),
            left: 0,
            top: 0,
            visible: true,
            chosen: true,
            ..Default::default()
        }),
        vec![],
    );
    let mut levels = Vec::new();
    let mut last = None;
    let mut tm = 0;
    while tm < 120_000 {
        tm += 500;
        t2.advance(tm);
        if let Some(c) = t2.core.scene().character
            && let Picture::Frame { animation, .. } = c.picture
            && animation.starts_with("Idle")
            && Some(tm) != last
        {
            if levels.last().map(|(_, a): &(Ms, String)| a) != Some(&animation) || tm % 5000 == 4000
            {
                levels.push((tm, animation.clone()));
            }
            last = Some(tm);
        }
    }
    let starts: Vec<(Ms, String)> = levels
        .into_iter()
        .filter(|(t, _)| t % 5000 == 4000)
        .collect();
    assert_eq!(starts[0], (4000, "Idle1".to_string()));
    assert_eq!(starts[1].0, 9000);
    assert_eq!(starts[9], (49_000, "Idle1".to_string()));
    assert_eq!(starts[10], (54_000, "Idle2".to_string()));
    assert_eq!(starts[19], (99_000, "Idle2".to_string()));
    assert_eq!(starts[20], (104_000, "Idle3".to_string()));
}

/// Idle levels with distinct names, 1000 ms each, no Showing.
fn character_idle() -> CharacterModel {
    let mut m = CharacterModel::new("i", Family::Agent, (10, 10));
    for (st, a) in [
        ("IdlingLevel1", "Idle1"),
        ("IdlingLevel2", "Idle2"),
        ("IdlingLevel3", "Idle3"),
    ] {
        m.animations.push(anim(a, vec![fr(1000)]));
        m.states.push((st.into(), vec![a.into()]));
    }
    m.animations.push(anim("Wave", vec![fr(100)]));
    m
}

#[test]
fn b_idle_t_r_idle_4_play_interrupts_idle() {
    let st = StateFile {
        character: "i".into(),
        left: 0,
        top: 0,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(vec![character_idle()], Some(st), vec![]);
    t.advance(9500);
    assert_eq!(
        t.signals()
            .iter()
            .filter(|(_, s)| *s == Signal::IdleStart)
            .count(),
        1
    );
    let id = t.req(Call::Play("Wave".into()));
    // Stops the idle animation and emits IdleComplete.
    assert!(t.signals().contains(&(9500, Signal::IdleComplete)));
    t.advance(9600);
    assert_eq!(t.complete_of(id).unwrap().0, 9600);
    // Next pick is level 1 at completion + 4000.
    t.advance(13_599);
    assert_eq!(t.count(|s| *s == Signal::IdleStart), 1);
    t.advance(13_600);
    assert_eq!(t.count(|s| *s == Signal::IdleStart), 2);
    match t.core.scene().character.unwrap().picture {
        Picture::Frame { animation, .. } => assert_eq!(animation, "Idle1"),
        p => panic!("{p:?}"),
    }
}

#[test]
fn r_idle_4_idle_on_false_and_r_idle_1_conditions() {
    let st = StateFile {
        character: "i".into(),
        left: 0,
        top: 0,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(vec![character_idle()], Some(st), vec![]);
    t.advance(4500);
    t.call(Call::SetIdleOn(false)).unwrap();
    assert!(t.signals().contains(&(4500, Signal::IdleComplete)));
    t.advance(20_000);
    assert_eq!(t.count(|s| *s == Signal::IdleStart), 1);
    t.call(Call::SetIdleOn(true)).unwrap();
    t.advance(24_000);
    assert_eq!(t.count(|s| *s == Signal::IdleStart), 2);
    // Hidden: no idle.
    t.req(Call::Hide { fast: true });
    let n = t.count(|s| *s == Signal::IdleStart);
    t.advance(60_000);
    assert_eq!(t.count(|s| *s == Signal::IdleStart), n);
}

#[test]
fn r_idle_5_missing_level() {
    let mut m = CharacterModel::new("n", Family::Agent, (10, 10));
    m.animations.push(anim("Idle2", vec![fr(1000)]));
    m.states.push(("IdlingLevel2".into(), vec!["Idle2".into()]));
    let st = StateFile {
        character: "n".into(),
        left: 0,
        top: 0,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(vec![m], Some(st), vec![]);
    // Level 1 missing at 4000: n becomes 1, re-armed (retry at 8000); n stays 1.
    t.advance(4000);
    assert_eq!(t.count(|s| *s == Signal::IdleStart), 1);
    t.advance(50_000);
    match t.core.scene().character.unwrap().picture {
        Picture::Empty => {}
        p => panic!("level 2 never reached: {p:?}"),
    }
}

/// B-O97-1: `daypart` branches follow the local hour the daemon re-reads (Event::LocalHour).
#[test]
fn b_o97_1_daypart_follows_the_local_hour() {
    let mut m = CharacterModel::new("o", Family::Office97, (10, 10));
    let f = |pose: u32, ms: u32, branches: Vec<Branch>| Frame {
        ms,
        has_picture: true,
        pose: Some(pose),
        branches,
        ..Default::default()
    };
    // Frame 0 goes to 1 in the day (period 1, 10 to 17 h) and to 2 at night (period 3).
    m.animations.push(anim(
        "Clock",
        vec![
            f(
                1,
                100,
                vec![
                    Branch::Daypart {
                        target: 1,
                        period: 1,
                    },
                    Branch::Daypart {
                        target: 2,
                        period: 3,
                    },
                ],
            ),
            f(
                2,
                1000,
                vec![Branch::Prob {
                    target: 3,
                    p: 32768,
                }],
            ),
            f(3, 1000, vec![]),
            f(4, 0, vec![]),
        ],
    ));
    m.states.push(("Idle".into(), vec!["Clock".into()]));
    m.office97.as_mut().unwrap().idle = "Idle".into();
    let st = StateFile {
        character: "o".into(),
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(vec![m], Some(st), vec![0; 32]);
    let frame = |t: &T| match t.core.scene().character.unwrap().picture {
        Picture::Frame { frame, .. } => frame,
        p => panic!("{p:?}"),
    };
    t.advance(0);
    assert_eq!(frame(&t), 0);
    t.advance(150);
    assert_eq!(frame(&t), 1, "12 h: day");
    t.ev(Event::LocalHour(23));
    // The replay after frame 1 (and its jump past frame 2) sees the new hour.
    t.advance(1150);
    assert_eq!(frame(&t), 0);
    t.advance(1250);
    assert_eq!(frame(&t), 2, "23 h: night");
}

#[test]
fn b_idle_o_office97() {
    let mut m = CharacterModel::new("o", Family::Office97, (10, 10));
    m.animations.push(anim(
        "Idle.1",
        vec![Frame {
            ms: 300,
            has_picture: true,
            pose: Some(1),
            ..Default::default()
        }],
    ));
    m.animations.push(anim(
        "Idle.2",
        vec![Frame {
            ms: 0,
            has_picture: true,
            pose: Some(2),
            ..Default::default()
        }],
    ));
    m.states
        .push(("Idle".into(), vec!["Idle.1".into(), "Idle.2".into()]));
    m.office97.as_mut().unwrap().idle = "Idle".into();
    let st = StateFile {
        character: "o".into(),
        left: 0,
        top: 0,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    // Draws: variant 0 (300 ms), then 1 (0 ms) repeatedly.
    let mut t = T::with(vec![m], Some(st), vec![0, 1, 1, 1, 1]);
    t.advance(0);
    assert_eq!(t.count(|s| *s == Signal::IdleStart), 1);
    assert_eq!(
        t.core.scene().character.unwrap().picture,
        Picture::Frame {
            animation: "Idle.1".into(),
            frame: 0,
            mouth: None
        }
    );
    t.advance(300);
    // Replayed at once (variant 2: 0 ms frames); it cannot spin: >= 100 ms apart.
    t.advance(1000);
    assert!(t.core.next_deadline().unwrap() > 1000);
    assert_eq!(t.count(|s| *s == Signal::IdleStart), 1);
    // Missing idle state: 4000 ms retry.
    let mut m = CharacterModel::new("p", Family::Office97, (10, 10));
    m.office97.as_mut().unwrap().idle = "Idle".into();
    let st = StateFile {
        character: "p".into(),
        left: 0,
        top: 0,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(vec![m], Some(st), vec![]);
    t.advance(0);
    assert_eq!(t.core.next_deadline(), Some(4000));
}

// ---------- speak ----------

#[test]
fn r_bal_8_r_bal_7_b_speak_2_r_speak_4_pacing_vector() {
    let mut m = character("c", 0);
    m.states.retain(|s| s.0 != "Speaking");
    let mut t = T::visible(m);
    let now = t.now;
    let id = t.req(Call::Speak("Hello big world".into()));
    assert!(t.signals().contains(&(now, Signal::BalloonShown)));
    assert_eq!(
        t.core.scene().agent_balloon.unwrap().lines,
        vec!["Hello".to_string()]
    );
    t.advance(now + 352);
    assert_eq!(
        t.core.scene().agent_balloon.unwrap().lines,
        vec!["Hello big".to_string()]
    );
    t.advance(now + 704);
    assert_eq!(
        t.core.scene().agent_balloon.unwrap().lines,
        vec!["Hello big world".to_string()]
    );
    t.advance(now + 1055);
    assert!(t.complete_of(id).is_none());
    t.advance(now + 1056);
    assert_eq!(t.complete_of(id).unwrap(), (now + 1056, 0, String::new()));
    t.advance(now + 2555);
    assert!(t.core.scene().agent_balloon.is_some());
    t.advance(now + 2556);
    assert!(t.core.scene().agent_balloon.is_none());
    assert!(t.signals().contains(&(now + 2556, Signal::BalloonHidden)));
}

#[test]
fn r_speak_1_speakable_then_output_and_bookmarks() {
    let mut t = T::visible(character("c", 100));
    let now = t.now;
    let id = t
        .call_as(":1.9", Call::Speak("\\Mrk=7\\a b \\Mrk=8\\".into()))
        .unwrap();
    let ReplyValue::RequestId(id) = id else {
        panic!()
    };
    // Phase 1: Speaking (100 ms) before the balloon.
    assert!(t.core.scene().agent_balloon.is_none());
    t.advance(now + 100);
    assert!(t.core.scene().agent_balloon.is_some());
    let marks: Vec<_> = t
        .log
        .iter()
        .filter_map(|(tm, o)| match o {
            Output::Signal {
                target,
                signal: Signal::Bookmark { n },
            } => Some((*tm, target.clone(), *n)),
            _ => None,
        })
        .collect();
    assert_eq!(marks, vec![(now + 100, Some(":1.9".into()), 7)]);
    t.advance(now + 100 + 704);
    assert!(t.log.iter().any(|(tm, o)| *tm == now + 804
        && matches!(
            o,
            Output::Signal {
                signal: Signal::Bookmark { n: 8 },
                ..
            }
        )));
    assert_eq!(t.complete_of(id).unwrap().1, 0);
}

#[test]
fn r_speak_2_empty_and_hidden() {
    let mut t = T::visible(character("c", 100));
    let id = t.req(Call::Speak(String::new()));
    assert_eq!(t.complete_of(id).unwrap().1, 0);
    t.req(Call::Hide { fast: true });
    let id = t.req(Call::Speak("hi".into()));
    t.advance(t.now + 500);
    let (_, st, r) = t.complete_of(id).unwrap();
    assert_eq!((st, r.as_str()), (1, errors::HIDDEN));
    let e = t.call(Call::Speak("\\Mrk=0\\".into())).unwrap_err();
    assert_eq!(e.name, errors::INVALID_ARGS);
}

#[test]
fn r_speak_3_alternative_draw() {
    let mut m = character("c", 0);
    m.states.retain(|s| s.0 != "Speaking");
    let st = StateFile {
        character: "c".into(),
        left: 500,
        top: 500,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(vec![m], Some(st), vec![0; 64]);
    t.run_until_idle_armed();
    t.core.set_draws(Box::new(ScriptedDraws::new([2])));
    t.req(Call::Speak("one|two|three".into()));
    assert_eq!(
        t.core.scene().agent_balloon.unwrap().lines,
        vec!["three".to_string()]
    );
}

#[test]
fn b_bal_1_no_balloon() {
    let mut m = character("c", 0);
    m.balloon.enabled = false;
    let mut t = T::visible(m);
    let now = t.now;
    let id = t.req(Call::Speak("a b".into()));
    t.advance(now + 2000);
    assert_eq!(t.count(|s| *s == Signal::BalloonShown), 0);
    assert_eq!(t.complete_of(id).unwrap().0, now + 704);
    assert!(!t.core.properties().balloon_enabled);
}

#[test]
fn r_bal_10_no_auto_hide_and_click() {
    let mut m = character("c", 0);
    m.balloon.auto_hide = false;
    let mut t = T::visible(m);
    t.req(Call::Speak("a".into()));
    t.advance(t.now + 10_000);
    assert!(t.core.scene().agent_balloon.is_some());
    // A click on the (no longer speaking) character hides it.
    t.press(PointerKind::Press, Surface::Character, 1, 510, 510);
    t.press(PointerKind::Release, Surface::Character, 1, 510, 510);
    assert!(t.core.scene().agent_balloon.is_none());
    // A MoveTo that moves hides it at once.
    t.req(Call::Speak("a".into()));
    t.advance(t.now + 10_000);
    t.req(Call::MoveTo {
        x: 0,
        y: 0,
        speed: 0,
    });
    assert!(t.core.scene().agent_balloon.is_none());
}

#[test]
fn r_bal_9_scroll() {
    let mut m = character("c", 0);
    m.states.retain(|s| s.0 != "Speaking");
    m.balloon.chars_per_line = 4; // 28 px wide, 8 px of text: one word per line.
    m.balloon.lines = 2;
    let mut t = T::visible(m);
    let now = t.now;
    t.req(Call::Speak("a b c".into()));
    t.advance(now + 352);
    let b = t.core.scene().agent_balloon.unwrap();
    assert_eq!(
        (b.lines.clone(), b.scroll_px),
        (vec!["a".to_string(), "b".to_string()], 0)
    );
    // The third line starts: the outgoing line "a" stays first and slides up.
    t.advance(now + 704);
    let b = t.core.scene().agent_balloon.unwrap();
    assert_eq!(
        b.lines,
        vec!["a".to_string(), "b".to_string(), "c".to_string()]
    );
    assert_eq!(b.scroll_px, 0);
    t.advance(now + 704 + 176);
    let mid = t.core.scene().agent_balloon.unwrap();
    assert!(
        mid.scroll_px < 0 && mid.scroll_px > -mid.line_pitch,
        "{}",
        mid.scroll_px
    );
    assert_eq!(mid.lines.len(), 3);
    // Finished within 60000 / 170 = 352 ms: "a" dropped, offset back to 0.
    t.advance(now + 704 + 352);
    let b = t.core.scene().agent_balloon.unwrap();
    assert_eq!(
        (b.lines, b.scroll_px),
        (vec!["b".to_string(), "c".to_string()], 0)
    );
}

#[test]
fn moveto_extreme_coordinates_do_not_panic() {
    let mut t = T::visible(character("c", 0));
    t.req(Call::Hide { fast: true });
    let id = t.req(Call::MoveTo {
        x: i32::MAX,
        y: 0,
        speed: 0,
    });
    assert_eq!(t.pos(), (i32::MAX, 0));
    assert_eq!(t.complete_of(id).unwrap().2, errors::HIDDEN);
    t.req(Call::Show { fast: true });
    t.req(Call::Speak("hi".into()));
    let _ = t.core.scene();
    t.req(Call::MoveTo {
        x: i32::MIN,
        y: i32::MIN,
        speed: 1000,
    });
    t.advance(t.now + 5000);
    let _ = t.core.scene();
}

// ---------- ask ----------

fn ask(mode: &str) -> AskSpec {
    AskSpec {
        text: Some("Question?".into()),
        buttons: Some(AskButtons::Set("yes-no".into())),
        checkboxes: Some(vec!["&remember".into()]),
        mode: Some(mode.into()),
        animation: Some(String::new()),
        ..Default::default()
    }
}

fn ask_complete(t: &T, id: u32) -> Option<(i32, Vec<bool>)> {
    t.signals().into_iter().find_map(|(_, s)| match s {
        Signal::AskComplete {
            id: i,
            result,
            checked,
        } if i == id => Some((result, checked)),
        _ => None,
    })
}

#[test]
fn b_ask_4_b_wl_8_phases_and_answer() {
    let mut t = T::visible(character("c", 100));
    let now = t.now;
    let mut spec = ask("modal");
    spec.animation = None; // default Explain, 100 ms
    let id = t.req(Call::Ask(spec));
    assert!(t.core.scene().office_balloon.is_none());
    t.advance(now + 100);
    let s = t.core.scene();
    assert!(s.office_balloon.is_some());
    assert!(s.character.unwrap().keyboard_on_demand);
    // The queue continues: a Play runs while the ask is open.
    let p = t.req(Call::Play("Wave".into()));
    t.advance(now + 200);
    assert_eq!(t.complete_of(p).unwrap().1, 0);
    // Check the box with its mnemonic, answer with the No button.
    t.ev(Event::Key {
        key: Key::Char('r'),
        modifiers: 0,
    });
    t.ev(Event::Key {
        key: Key::Char('n'),
        modifiers: 4,
    });
    assert_eq!(ask_complete(&t, id), Some((-4, vec![true])));
    let sig = t.signals();
    let ia = sig
        .iter()
        .position(|(_, s)| matches!(s, Signal::AskComplete { .. }))
        .unwrap();
    let ic = sig
        .iter()
        .position(|(_, s)| {
            *s == Signal::RequestComplete {
                id,
                status: 0,
                reason: String::new(),
            }
        })
        .unwrap();
    assert!(ia < ic);
    assert!(t.core.scene().office_balloon.is_none());
}

/// #52: an Explain that always branches back (mnature: 80 % per pass) still shows the
/// balloon after one pass, 300 ms here, and the queue goes on.
#[test]
fn b_ask_4_balloon_after_one_pass_of_a_looping_animation() {
    let mut m = character("c", 100);
    let mut last = fr(100);
    last.branches = vec![Branch::Prob { target: 0, p: 100 }];
    let i = m.animation_index("Explain").unwrap();
    m.animations[i].frames = vec![fr(100), fr(100), last];
    let mut t = T::visible(m);
    let now = t.now;
    let mut spec = ask("modal");
    spec.animation = Some("Explain".into());
    t.req(Call::Ask(spec));
    t.advance(now + 250);
    assert!(
        t.core.scene().office_balloon.is_none(),
        "still in the first pass"
    );
    t.advance(now + 300);
    assert!(
        t.core.scene().office_balloon.is_some(),
        "balloon after one pass"
    );
    let p = t.req(Call::Play("Wave".into()));
    t.advance(now + 600);
    assert_eq!(t.complete_of(p).unwrap().1, 0);
}

#[test]
fn b_ask_4_hidden_and_too_big() {
    let mut t = T::visible(character("c", 100));
    t.req(Call::Hide { fast: true });
    let id = t.req(Call::Ask(ask("modal")));
    assert_eq!(t.complete_of(id).unwrap().2, errors::HIDDEN);
    t.req(Call::Show { fast: true });
    t.ev(Event::Outputs(vec![output(60, 60)]));
    let id = t.req(Call::Ask(ask("modal")));
    assert_eq!(t.complete_of(id).unwrap().2, errors::BALLOON_TOO_BIG);
}

#[test]
fn b_ask_2_keyboard_and_clicks() {
    let mut t = T::visible(character("c", 100));
    let mut spec = ask("modal");
    spec.buttons = Some(AskButtons::Set("ok-cancel".into()));
    let id = t.req(Call::Ask(spec));
    // Esc activates Cancel.
    t.ev(Event::Key {
        key: Key::Escape,
        modifiers: 0,
    });
    assert_eq!(ask_complete(&t, id), Some((-2, vec![false])));
    // Enter activates the focused control (first button); Tab cycles; Space toggles.
    let id = t.req(Call::Ask(ask("modal")));
    let s = t.core.scene().office_balloon.unwrap();
    assert!(s.buttons[0].focused);
    t.ev(Event::Key {
        key: Key::Tab,
        modifiers: 0,
    }); // -> No
    t.ev(Event::Key {
        key: Key::Tab,
        modifiers: 0,
    }); // -> checkbox
    t.ev(Event::Key {
        key: Key::Space,
        modifiers: 0,
    });
    t.ev(Event::Key {
        key: Key::Tab,
        modifiers: 1,
    }); // back -> No
    t.ev(Event::Key {
        key: Key::Enter,
        modifiers: 0,
    });
    assert_eq!(ask_complete(&t, id), Some((-4, vec![true])));
    // Modal without Cancel/Close: Esc does nothing.
    let id = t.req(Call::Ask(ask("modal")));
    t.ev(Event::Key {
        key: Key::Escape,
        modifiers: 0,
    });
    assert_eq!(ask_complete(&t, id), None);
    // Click on Yes.
    let b = t.core.scene().office_balloon.unwrap().buttons[0].rect;
    t.press(
        PointerKind::Press,
        Surface::OfficeBalloon,
        1,
        b.x + 2,
        b.y + 2,
    );
    assert_eq!(
        t.core.scene().office_balloon.unwrap().buttons[0].state,
        ControlState::Pressed
    );
    t.press(
        PointerKind::Release,
        Surface::OfficeBalloon,
        1,
        b.x + 2,
        b.y + 2,
    );
    assert_eq!(ask_complete(&t, id), Some((-3, vec![false])));
    // A clicked label returns its 1-based index.
    let id = t.req(Call::Ask(AskSpec {
        labels: Some(vec!["one".into(), "two".into()]),
        animation: Some(String::new()),
        ..Default::default()
    }));
    let l = t.core.scene().office_balloon.unwrap().labels[1].rect;
    t.press(
        PointerKind::Press,
        Surface::OfficeBalloon,
        1,
        l.x + 2,
        l.y + 2,
    );
    t.press(
        PointerKind::Release,
        Surface::OfficeBalloon,
        1,
        l.x + 2,
        l.y + 2,
    );
    assert_eq!(ask_complete(&t, id), Some((2, vec![])));
}

#[test]
fn b_ask_6_autodown() {
    let mut t = T::visible(character("c", 100));
    let id = t.req(Call::Ask(ask("autodown")));
    // Click on the character dismisses with result 0, status 0.
    t.press(PointerKind::Press, Surface::Character, 1, 510, 510);
    assert_eq!(ask_complete(&t, id), Some((0, vec![false])));
    assert_eq!(t.complete_of(id).unwrap().1, 0);
    t.press(PointerKind::Release, Surface::Character, 1, 510, 510);
    // Esc dismisses (no Cancel in yes-no).
    let id = t.req(Call::Ask(ask("autodown")));
    t.ev(Event::Key {
        key: Key::Escape,
        modifiers: 0,
    });
    assert_eq!(ask_complete(&t, id).unwrap().0, 0);
    // A click on the balloon outside its controls.
    let id = t.req(Call::Ask(ask("autodown")));
    let b = t.core.scene().office_balloon.unwrap().body;
    t.press(
        PointerKind::Press,
        Surface::OfficeBalloon,
        1,
        b.x + 1,
        b.y + 1,
    );
    assert_eq!(ask_complete(&t, id).unwrap().0, 0);
}

#[test]
fn b_ask_7_matrix_modal() {
    let mut t = T::visible(character("c", 100));
    // Play: runs, the balloon stays.
    let id = t.req(Call::Ask(ask("modal")));
    t.req(Call::Play("Wave".into()));
    t.advance(t.now + 200);
    assert!(t.core.scene().office_balloon.is_some());
    // Speak waits at the head until the ask closes.
    let sp = t.req(Call::Speak("x".into()));
    t.advance(t.now + 2000);
    assert_eq!(t.count(|s| *s == Signal::RequestStart { id: sp }), 0);
    t.ev(Event::Key {
        key: Key::Char('y'),
        modifiers: 0,
    });
    assert_eq!(ask_complete(&t, id).unwrap().0, -3);
    assert_eq!(t.count(|s| *s == Signal::RequestStart { id: sp }), 1);
    t.advance(t.now + 2000);
    // MoveTo: hides when the slide moves, placed again at the end of the slide.
    let id = t.req(Call::Ask(ask("modal")));
    let before = t.core.scene().office_balloon.unwrap().window;
    let now = t.now;
    t.req(Call::MoveTo {
        x: 300,
        y: 500,
        speed: 1000,
    });
    t.advance(now + 100 + 40);
    assert!(t.core.scene().office_balloon.is_none());
    t.advance(now + 2000);
    let after = t.core.scene().office_balloon.unwrap().window;
    assert_eq!(after.x, before.x - 200);
    // Drag: hides at drag start, placed again at drag end.
    t.press(PointerKind::Press, Surface::Character, 1, 310, 510);
    t.press(PointerKind::Motion, Surface::Character, 1, 330, 510);
    assert!(t.core.scene().office_balloon.is_none());
    t.press(PointerKind::Release, Surface::Character, 1, 330, 510);
    assert!(t.core.scene().office_balloon.is_some());
    // StopAll without ask: no effect.
    t.call(Call::StopAll(vec!["play".into()])).unwrap();
    assert!(ask_complete(&t, id).is_none());
    // Stop(ask id): result 0, status 3, Interrupted.
    t.call(Call::Stop(id)).unwrap();
    assert_eq!(ask_complete(&t, id).unwrap().0, 0);
    assert_eq!(t.complete_of(id).unwrap().1, 3);
    // Hide reaching execution: status 3, Hidden.
    let id = t.req(Call::Ask(ask("modal")));
    t.req(Call::Hide { fast: true });
    assert_eq!(
        t.complete_of(id).unwrap(),
        (t.now, 3, errors::HIDDEN.to_string())
    );
    t.req(Call::Show { fast: true });
    // StopAll(["ask"]).
    let id = t.req(Call::Ask(ask("modal")));
    t.call(Call::StopAll(vec!["ask".into()])).unwrap();
    assert_eq!(t.complete_of(id).unwrap().2, errors::INTERRUPTED);
    // Output change: placed again.
    let id = t.req(Call::Ask(ask("modal")));
    t.ev(Event::Outputs(vec![output(800, 600)]));
    assert!(t.core.scene().office_balloon.is_some());
    // Idle runs while the balloon stays.
    t.advance(t.now + 6000);
    assert!(t.count(|s| *s == Signal::IdleStart) >= 1);
    assert!(t.core.scene().office_balloon.is_some());
    // Character switch closes it: CharacterChanged.
    let _ = id;
}

#[test]
fn b_ask_7_matrix_autodown_and_switch() {
    let mut t = T::with(
        vec![character("a", 100), character("b", 100)],
        Some(StateFile {
            character: "a".into(),
            left: 500,
            top: 500,
            visible: true,
            chosen: true,
            ..Default::default()
        }),
        vec![],
    );
    t.advance(1000);
    for c in [
        Call::Play("Wave".into()),
        Call::GestureAt { x: 0, y: 0 },
        Call::Speak("x".into()),
        Call::MoveTo {
            x: 0,
            y: 0,
            speed: 0,
        },
    ] {
        let id = t.req(Call::Ask(ask("autodown")));
        t.req(c);
        assert_eq!(ask_complete(&t, id).unwrap().0, 0);
        assert_eq!(t.complete_of(id).unwrap().1, 0);
        t.advance(t.now + 3000);
    }
    // A second Ask dismisses the first.
    let id = t.req(Call::Ask(ask("autodown")));
    let id2 = t.req(Call::Ask(ask("autodown")));
    assert_eq!(ask_complete(&t, id).unwrap().0, 0);
    // Select closes with CharacterChanged.
    t.call(Call::Select("b".into())).unwrap();
    assert_eq!(
        t.complete_of(id2).unwrap(),
        (t.now, 3, errors::CHARACTER_CHANGED.to_string())
    );
    assert_eq!(t.core.properties().character, "b");
}

#[test]
fn b_char_5_switch() {
    let mut m = character("a", 100);
    looping(&mut m);
    let mut t = T::with(
        vec![m, character("b", 100)],
        Some(StateFile {
            character: "a".into(),
            left: 77,
            top: 88,
            visible: true,
            chosen: true,
            ..Default::default()
        }),
        vec![],
    );
    t.advance(1000);
    let a = t.req(Call::Play("Loop".into()));
    let b = t.req(Call::Play("Wave".into()));
    assert_eq!(
        t.call(Call::Select("zzz".into())).unwrap_err().name,
        errors::NO_SUCH_CHARACTER
    );
    t.call(Call::Select("b".into())).unwrap();
    assert_eq!(t.complete_of(a).unwrap().2, errors::CHARACTER_CHANGED);
    assert_eq!(t.complete_of(b).unwrap().1, 3);
    assert_eq!(t.pos(), (77, 88));
    assert!(t.signals().contains(&(t.now, Signal::Shown { cause: 4 })));
    t.advance(t.now + 1);
    assert!(
        t.log
            .iter()
            .any(|(_, o)| matches!(o, Output::PersistState(s) if s.character == "b"))
    );
}

#[test]
fn b_char_5_invalid_character() {
    let mut t = T::visible(character("a", 100));
    t.ev(Event::Catalog(vec![
        CatalogEntry {
            id: "a".into(),
            info: vec![],
            display: (100, 100),
        },
        CatalogEntry {
            id: "broken".into(),
            info: vec![],
            display: (100, 100),
        },
    ]));
    assert_eq!(
        t.call(Call::Select("broken".into())).unwrap_err().name,
        errors::INVALID_CHARACTER
    );
    let list = t.call(Call::ListCharacters).unwrap();
    assert_eq!(
        list,
        ReplyValue::Characters(vec![
            ("a".into(), String::new(), String::new()),
            ("broken".into(), String::new(), String::new())
        ])
    );
}

// ---------- user interaction ----------

#[test]
fn r_ui_1_b_ui_1_click_and_double_click() {
    let mut t = T::visible(character("c", 100));
    t.press(PointerKind::Press, Surface::Character, 1, 510, 520);
    t.press(PointerKind::Release, Surface::Character, 1, 510, 520);
    assert_eq!(
        t.count(|s| *s
            == Signal::Click {
                button: 1,
                modifiers: 0,
                x: 510,
                y: 520,
                from_tray: false
            }),
        1
    );
    t.now += 400;
    t.press(PointerKind::Press, Surface::Character, 1, 590, 590);
    assert_eq!(
        t.count(|s| *s
            == Signal::DblClick {
                button: 1,
                modifiers: 0,
                x: 590,
                y: 590,
                from_tray: false
            }),
        1
    );
    t.press(PointerKind::Release, Surface::Character, 1, 590, 590);
    // The release of a double-click gives nothing.
    assert_eq!(t.count(|s| matches!(s, Signal::Click { .. })), 1);
    // Beyond double_click_ms: two clicks.
    t.now += 600;
    t.press(PointerKind::Press, Surface::Character, 1, 510, 520);
    t.press(PointerKind::Release, Surface::Character, 1, 510, 520);
    assert_eq!(t.count(|s| matches!(s, Signal::Click { .. })), 2);
}

#[test]
fn r_ui_2_r_win_4_drag() {
    let mut t = T::visible(character("c", 100));
    t.press(PointerKind::Press, Surface::Character, 1, 510, 510);
    t.press(PointerKind::Motion, Surface::Character, 1, 511, 511);
    assert_eq!(t.count(|s| matches!(s, Signal::DragStart { .. })), 0);
    t.press(PointerKind::Motion, Surface::Character, 1, 512, 510);
    assert_eq!(t.count(|s| matches!(s, Signal::DragStart { .. })), 1);
    t.press(PointerKind::Motion, Surface::Character, 1, 2100, 300);
    // 1:1, no clamping; the output is not recomputed during the drag.
    assert_eq!(t.pos(), (2090, 290));
    assert!(t.core.scene().character.unwrap().dragging);
    t.press(PointerKind::Release, Surface::Character, 1, 2100, 300);
    assert!(t.signals().iter().any(|(_, s)| *s
        == Signal::DragComplete {
            button: 1,
            modifiers: 0,
            x: 2100,
            y: 300
        }));
    assert!(t.signals().iter().any(|(_, s)| *s
        == Signal::Move {
            x: 2090,
            y: 290,
            cause: 1
        }));
    assert_eq!(t.count(|s| matches!(s, Signal::Click { .. })), 0);
    // Right-button drag does not open the menu.
    t.press(PointerKind::Press, Surface::Character, 2, 2100, 300);
    t.press(PointerKind::Motion, Surface::Character, 2, 2110, 300);
    t.press(PointerKind::Release, Surface::Character, 2, 2110, 300);
    assert!(t.core.scene().menu.is_none());
    // Middle button never drags.
    t.now += 1000;
    t.press(PointerKind::Press, Surface::Character, 4, 2110, 300);
    t.press(PointerKind::Motion, Surface::Character, 4, 2150, 300);
    assert_eq!(t.count(|s| matches!(s, Signal::DragStart { .. })), 2);
}

#[test]
fn b_menu_1_r_ui_3_b_menu_2_b_menu_3() {
    let mut t = T::visible(character("c", 100));
    t.press(PointerKind::Press, Surface::Character, 2, 510, 520);
    t.press(PointerKind::Release, Surface::Character, 2, 510, 520);
    assert!(t.count(|s| matches!(s, Signal::Click { button: 2, .. })) == 1);
    let m = t.core.scene().menu.unwrap();
    assert_eq!((m.x, m.y), (510, 520));
    let labels: Vec<String> = m
        .entries
        .iter()
        .map(|e| match e {
            MenuEntry::Item { label, .. } | MenuEntry::Submenu { label, .. } => label.clone(),
            MenuEntry::Separator => "-".into(),
        })
        .collect();
    assert_eq!(
        labels,
        vec![
            "&Hide",
            "-",
            "&Options...",
            "&Choose Assistant...",
            "&Animate!",
            "&Size"
        ]
    );
    // Options... opens the config file after the menu closes.
    t.ev(Event::Menu(MenuInput::Activate(2)));
    assert!(t.core.scene().menu.is_none());
    assert!(t.log.iter().any(|(_, o)| *o == Output::OpenConfig));
    // German strings; keyboard navigation and mnemonics.
    let cfg = Config {
        language: LanguageSetting::De,
        ..Config::default()
    };
    let mut t = T::with_config(vec![character("c", 100)], None, vec![], cfg);
    t.advance(1000);
    let (x, y) = t.pos();
    t.press(PointerKind::Press, Surface::Character, 2, x + 1, y + 1);
    t.press(PointerKind::Release, Surface::Character, 2, x + 1, y + 1);
    let m = t.core.scene().menu.unwrap();
    assert!(
        matches!(&m.entries[3], MenuEntry::Item { label, .. } if label == "Assistenten &wählen...")
    );
    t.ev(Event::Key {
        key: Key::Down,
        modifiers: 0,
    });
    assert_eq!(t.core.scene().menu.unwrap().highlighted, Some(0));
    t.ev(Event::Key {
        key: Key::Down,
        modifiers: 0,
    });
    assert_eq!(t.core.scene().menu.unwrap().highlighted, Some(2));
    t.ev(Event::Key {
        key: Key::Escape,
        modifiers: 0,
    });
    assert!(t.core.scene().menu.is_none());
    // No Animate! item without matching animations.
    let mut m = CharacterModel::new("x", Family::Agent, (10, 10));
    m.animations.push(anim("Foo", vec![fr(1)]));
    let mut t = T::visible(m);
    t.press(PointerKind::Press, Surface::Character, 2, 501, 501);
    t.press(PointerKind::Release, Surface::Character, 2, 501, 501);
    assert_eq!(t.core.scene().menu.unwrap().entries.len(), 5);
}

#[test]
fn b_ui_4_user_hide() {
    let mut m = character("c", 100);
    looping(&mut m);
    let mut t = T::visible(m);
    let a = t.req(Call::Play("Loop".into()));
    let h = t.req(Call::Hide { fast: false });
    t.press(PointerKind::Press, Surface::Character, 2, 510, 510);
    t.press(PointerKind::Release, Surface::Character, 2, 510, 510);
    t.ev(Event::Menu(MenuInput::Activate(0)));
    assert_eq!(t.complete_of(a).unwrap().2, errors::HIDDEN_BY_USER);
    assert_eq!(t.complete_of(h).unwrap().2, errors::HIDDEN_BY_USER);
    // Animated Hide after the loop's exit (50 ms) and Hiding (100 ms).
    t.advance(t.now + 1000);
    assert!(
        t.signals()
            .iter()
            .any(|(_, s)| *s == Signal::Hidden { cause: 7 })
    );
    assert_eq!(t.core.properties().visibility_cause, 7);
    // Tray menu while hidden: only Show; Show with cause 2.
    let tray = t.core.scene().tray.menu;
    assert_eq!(
        tray,
        vec![MenuEntry::Item {
            label: "&Show".into(),
            action: MenuAction::Show,
            checked: None,
        }]
    );
    t.ev(Event::Tray(TrayInput::Menu(MenuAction::Show)));
    assert!(
        t.signals()
            .iter()
            .any(|(_, s)| *s == Signal::Shown { cause: 2 })
    );
    t.advance(t.now + 500);
    // Tray Hide: cause 1; open ask closes with HiddenByUser.
    let id = t.req(Call::Ask(ask("modal")));
    t.ev(Event::Tray(TrayInput::Menu(MenuAction::Hide)));
    assert_eq!(
        t.complete_of(id).unwrap(),
        (t.now, 3, errors::HIDDEN_BY_USER.to_string())
    );
    t.advance(t.now + 500);
    assert!(
        t.signals()
            .iter()
            .any(|(_, s)| *s == Signal::Hidden { cause: 1 })
    );
}

#[test]
fn b_tray_1_r_ui_4_activate() {
    let mut t = T::visible(character("c", 100));
    t.req(Call::Hide { fast: true });
    t.ev(Event::Tray(TrayInput::Activate { x: 5, y: 6 }));
    assert!(t.signals().iter().any(|(_, s)| *s
        == Signal::Click {
            button: 1,
            modifiers: 0,
            x: 5,
            y: 6,
            from_tray: true
        }));
    assert!(
        t.signals()
            .iter()
            .any(|(_, s)| *s == Signal::Shown { cause: 2 })
    );
    t.ev(Event::Tray(TrayInput::SecondaryActivate { x: 1, y: 2 }));
    assert!(t.signals().iter().any(|(_, s)| *s
        == Signal::Click {
            button: 4,
            modifiers: 0,
            x: 1,
            y: 2,
            from_tray: true
        }));
    let tr = t.core.scene().tray;
    assert_eq!(tr.title, "Name c");
    assert_eq!(tr.icon_character.as_deref(), Some("c"));
}

#[test]
fn b_menu_4_animate_shuffle() {
    let mut m = character("c", 100);
    m.animations.push(anim("Printing", vec![fr(100)]));
    let st = StateFile {
        character: "c".into(),
        left: 500,
        top: 500,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    // Shuffle draws at load: list = [Greeting, Explain, Wave, Print] (resolution order
    // of ANIMATE_NAMES), Fisher-Yates with draws 0, 0, 0.
    let mut t = T::with(vec![m], Some(st), vec![0, 0, 0]);
    t.advance(1000);
    let mut played = Vec::new();
    for _ in 0..4 {
        t.ev(Event::Menu(MenuInput::Dismiss));
        t.press(PointerKind::Press, Surface::Character, 2, 510, 510);
        t.press(PointerKind::Release, Surface::Character, 2, 510, 510);
        t.ev(Event::Menu(MenuInput::Activate(4)));
        if let Picture::Frame { animation, .. } = t.core.scene().character.unwrap().picture {
            played.push(animation);
        }
        t.advance(t.now + 1000);
        t.now += 1000;
    }
    played.sort();
    assert_eq!(played, vec!["Explain", "Greeting", "Printing", "Wave"]);
    // Daemon requests: no request signals.
    assert_eq!(t.count(|s| matches!(s, Signal::RequestStart { .. })), 0);
}

/// B-MENU-4: a client request ends a running Animate! play, also a looping one (R-Q-6),
/// and drops queued ones, so it does not wait behind them.
#[test]
fn b_menu_4_client_request_ends_animate() {
    let mut m = character("c", 100);
    for a in m.animations.iter_mut() {
        if ["Greeting", "Explain", "Wave"].contains(&a.name.as_str()) {
            let mut f1 = fr(100);
            f1.branches = vec![Branch::Prob { target: 0, p: 100 }];
            let mut f0 = fr(100);
            f0.exit = Exit::To(2);
            f1.exit = Exit::To(2);
            a.frames = vec![f0, f1, fr(50)];
        }
    }
    let st = StateFile {
        character: "c".into(),
        left: 500,
        top: 500,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(vec![m], Some(st), vec![0; 16]);
    t.advance(1000);
    for _ in 0..2 {
        t.ev(Event::Menu(MenuInput::Dismiss));
        t.press(PointerKind::Press, Surface::Character, 2, 510, 510);
        t.press(PointerKind::Release, Surface::Character, 2, 510, 510);
        t.ev(Event::Menu(MenuInput::Activate(4)));
    }
    t.advance(t.now + 3000);
    let sp = t.req(Call::Speak("hello".into()));
    // The loop leaves through its exit (50 ms); the second Animate! never starts.
    t.advance(t.now + 200);
    assert_eq!(t.count(|s| *s == Signal::RequestStart { id: sp }), 1);
}

#[test]
fn b_gal_1_gallery() {
    let mut t = T::with(
        vec![
            character("a", 100),
            character("b", 100),
            character("c", 100),
        ],
        Some(StateFile {
            character: "b".into(),
            left: 500,
            top: 500,
            visible: true,
            chosen: true,
            ..Default::default()
        }),
        vec![],
    );
    t.advance(1000);
    let open_menu = |t: &mut T| {
        let (x, y) = t.pos();
        t.press(PointerKind::Press, Surface::Character, 2, x + 1, y + 1);
        t.press(PointerKind::Release, Surface::Character, 2, x + 1, y + 1);
        t.ev(Event::Menu(MenuInput::Activate(3)));
    };
    // A client ask is closed first.
    let id = t.req(Call::Ask(ask("modal")));
    open_menu(&mut t);
    assert_eq!(t.complete_of(id).unwrap().2, errors::INTERRUPTED);
    let s = t.core.scene().office_balloon.unwrap();
    let caps: Vec<&str> = s.buttons.iter().map(|b| b.caption.as_str()).collect();
    assert_eq!(caps, vec!["<Back", "Next>", "OK", "Cancel"]);
    assert_eq!(s.heading[0].runs[0].text, "Name");
    // Next: switches the live character, previews Wave, balloon survives.
    t.ev(Event::Key {
        key: Key::Char('n'),
        modifiers: 0,
    });
    assert_eq!(t.core.properties().character, "c");
    let s = t.core.scene().office_balloon.unwrap();
    assert_eq!(s.buttons[1].state, ControlState::Disabled);
    // Disabled Next ignores its mnemonic.
    t.ev(Event::Key {
        key: Key::Char('n'),
        modifiers: 0,
    });
    assert_eq!(t.core.properties().character, "c");
    t.advance(t.now + 1000);
    // Client Speak waits while the gallery is open.
    let sp = t.req(Call::Speak("x".into()));
    assert_eq!(t.count(|s| *s == Signal::RequestStart { id: sp }), 0);
    // Cancel (Esc) switches back.
    t.ev(Event::Key {
        key: Key::Escape,
        modifiers: 0,
    });
    assert_eq!(t.core.properties().character, "b");
    assert!(t.core.scene().office_balloon.is_none());
    // No request signals for the gallery itself (only the client's).
    assert_eq!(t.count(|s| matches!(s, Signal::AskComplete { .. })), 1);
    // OK keeps the choice.
    t.advance(t.now + 3000);
    open_menu(&mut t);
    t.ev(Event::Key {
        key: Key::Char('b'),
        modifiers: 0,
    });
    assert_eq!(t.core.properties().character, "a");
    let ok = t.core.scene().office_balloon.unwrap().buttons[2].rect;
    t.press(
        PointerKind::Press,
        Surface::OfficeBalloon,
        1,
        ok.x + 1,
        ok.y + 1,
    );
    t.press(
        PointerKind::Release,
        Surface::OfficeBalloon,
        1,
        ok.x + 1,
        ok.y + 1,
    );
    assert_eq!(t.core.properties().character, "a");
    assert!(t.core.scene().office_balloon.is_none());
    t.advance(t.now + 2000);
    assert!(
        t.log
            .iter()
            .any(|(_, o)| matches!(o, Output::PersistState(s) if s.character == "a"))
    );
}

#[test]
fn b_wl_4_output_change_pulls_back() {
    let mut t = T::visible(character("c", 100));
    t.ev(Event::Outputs(vec![output(400, 300)]));
    assert_eq!(t.pos(), (300, 200));
    assert!(t.signals().iter().any(|(_, s)| *s
        == Signal::Move {
            x: 300,
            y: 200,
            cause: 4
        }));
    assert_eq!(t.core.properties().move_cause, 4);
}

#[test]
fn b_cfg_2_b_run_1_persist_throttle_and_quit() {
    let mut t = T::visible(character("c", 100));
    t.advance(t.now + 2000);
    t.log.clear();
    t.req(Call::MoveTo {
        x: 1,
        y: 1,
        speed: 0,
    });
    t.req(Call::MoveTo {
        x: 2,
        y: 2,
        speed: 0,
    });
    t.advance(t.now + 999);
    let n = t
        .log
        .iter()
        .filter(|(_, o)| matches!(o, Output::PersistState(_)))
        .count();
    assert_eq!(n, 1);
    t.advance(t.now + 1000);
    let w: Vec<_> = t
        .log
        .iter()
        .filter_map(|(_, o)| match o {
            Output::PersistState(s) => Some((s.left, s.top)),
            _ => None,
        })
        .collect();
    assert_eq!(*w.last().unwrap(), (2, 2));
    t.log.clear();
    t.call(Call::Quit).unwrap();
    let kinds: Vec<_> = t
        .log
        .iter()
        .map(|(_, o)| match o {
            Output::Reply { .. } => "reply",
            Output::PersistState(_) => "persist",
            Output::Quit => "quit",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, vec!["reply", "persist", "quit"]);
}

#[test]
fn b_fb_1_b_char_2_play_errors_and_unavailable() {
    let mut m = character("c", 100);
    m.animations.retain(|a| a.name != "Wave");
    m.animations.push(Animation {
        available: false,
        ..anim("Broken", vec![fr(1)])
    });
    let mut t = T::visible(m);
    let e = t.call(Call::Play("Goodbye".into())).unwrap_err();
    assert_eq!(e.name, errors::UNKNOWN_ANIMATION);
    assert!(e.message.contains("Goodbye"));
    // Goodbye -> Wave via the chain.
    let mut t2 = T::visible(character("d", 100));
    let id = t2.req(Call::Play("Goodbye".into()));
    let _ = id;
    match t2.core.scene().character.unwrap().picture {
        Picture::Frame { animation, .. } => assert_eq!(animation, "Wave"),
        p => panic!("{p:?}"),
    }
    let id = t.req(Call::Play("broken".into()));
    assert_eq!(
        t.complete_of(id).unwrap(),
        (t.now, 1, errors::ANIMATION_UNAVAILABLE.to_string())
    );
    // Missing state: success, nothing played.
    let mut m = CharacterModel::new("x", Family::Agent, (5, 5));
    m.animations.push(anim("PointUp", vec![fr(1)]));
    m.states.push(("GesturingUp".into(), vec!["Gone".into()]));
    let mut t = T::visible(m);
    let id = t.req(Call::GestureAt { x: 0, y: -1000 });
    assert_eq!(t.complete_of(id).unwrap().1, 0);
}

#[test]
fn r_anim_8_sound_commands() {
    let mut m = character("c", 100);
    m.sounds.push(Sound {
        id: "s".into(),
        duration_ms: Some(300),
    });
    let mut f = fr(100);
    f.sound = Some("s".into());
    m.animations.push(anim("Snd", vec![f]));
    let mut t = T::visible(m.clone());
    let id = t.req(Call::Play("Snd".into()));
    assert!(
        t.log
            .iter()
            .any(|(_, o)| *o == Output::SoundStart { sound: "s".into() })
    );
    let now = t.now;
    t.advance(now + 1000);
    assert_eq!(t.complete_of(id).unwrap().0, now + 300);
    // Device failure: completion does not wait.
    let id = t.req(Call::Play("Snd".into()));
    let now = t.now;
    t.advance(now + 150);
    t.ev(Event::SoundFailed);
    assert_eq!(t.complete_of(id).unwrap().0, now + 150);
    // sound_effects = false: no sound.
    let cfg = Config {
        sound_effects: false,
        ..Config::default()
    };
    let mut t = T::with_config(vec![m], None, vec![], cfg);
    t.advance(1000);
    t.req(Call::Play("Snd".into()));
    assert!(
        !t.log
            .iter()
            .any(|(_, o)| matches!(o, Output::SoundStart { .. }))
    );
}

#[test]
fn properties_and_list() {
    let t = T::visible(character("c", 100));
    let p = t.core.properties();
    assert_eq!((p.width, p.height, p.name.as_str()), (100, 100, "Name c"));
    assert!(p.animation_names.contains(&"Wave".to_string()));
}

// ---------- further rule tests ----------

fn current_anim(t: &T) -> String {
    match t.core.scene().character.unwrap().picture {
        Picture::Frame { animation, .. } => animation,
        p => panic!("{p:?}"),
    }
}

#[test]
fn r_anim_7_b_anim_1_stop_cuts_and_no_animation_requests_keep_previous() {
    let mut m = character("c", 100);
    looping(&mut m);
    m.sounds.push(Sound {
        id: "s".into(),
        duration_ms: Some(5000),
    });
    m.animations.last_mut().unwrap().frames[0].sound = Some("s".into());
    let mut t = T::visible(m);
    let id = t.req(Call::Play("Loop".into()));
    t.advance(t.now + 150);
    let pic = t.core.scene().character.unwrap().picture;
    t.call(Call::Stop(id)).unwrap();
    // Timer killed, sound stopped, picture kept.
    assert!(t.log.iter().any(|(_, o)| *o == Output::SoundStop));
    assert_eq!(t.core.scene().character.unwrap().picture, pic);
    // Hide(fast) and Show(fast) play no animation and do not consume the previous one.
    t.req(Call::Hide { fast: true });
    t.req(Call::Show { fast: true });
    // The next animation request resumes the loop in exit mode (frame 2) first.
    let now = t.now;
    t.req(Call::Play("Wave".into()));
    match t.core.scene().character.unwrap().picture {
        Picture::Frame {
            animation, frame, ..
        } => assert_eq!((animation.as_str(), frame), ("Loop", 2)),
        p => panic!("{p:?}"),
    }
    t.advance(now + 50);
    assert_eq!(current_anim(&t), "Wave");
}

#[test]
fn r_q_3_immediate_calls() {
    let mut t = T::with(vec![character("a", 100), character("b", 100)], None, vec![]);
    assert_eq!(t.call(Call::Stop(0)), Ok(ReplyValue::Unit));
    assert_eq!(t.call(Call::StopAll(vec![])), Ok(ReplyValue::Unit));
    assert_eq!(t.call(Call::SetIdleOn(true)), Ok(ReplyValue::Unit));
    assert_eq!(t.call(Call::Select("b".into())), Ok(ReplyValue::Unit));
    assert_eq!(t.core.properties().character, "b");
}

#[test]
fn r_bal_7_not_shown_during_drag() {
    let mut m = character("c", 0);
    m.states.retain(|s| s.0 != "Speaking");
    let mut t = T::visible(m);
    t.press(PointerKind::Press, Surface::Character, 1, 510, 510);
    t.press(PointerKind::Motion, Surface::Character, 1, 530, 510);
    let id = t.req(Call::Speak("a b".into()));
    assert!(t.core.scene().agent_balloon.is_none());
    assert_eq!(t.count(|s| *s == Signal::BalloonShown), 0);
    t.advance(t.now + 1000);
    // Text is still paced.
    assert_eq!(t.complete_of(id).unwrap().1, 0);
}

#[test]
fn b_bal_2_font_choice() {
    let mut m = character("c", 0);
    m.states.retain(|s| s.0 != "Speaking");
    m.balloon.font = "Pebble Sans".into();
    m.balloon.font_height = -15;
    let mut t = T::visible(m.clone());
    t.req(Call::Speak("a".into()));
    let f = t.core.scene().agent_balloon.unwrap().font;
    assert_eq!(
        (f.family.as_str(), f.px, f.bold),
        ("Pebble Sans", 15, false)
    );
    let cfg = Config {
        balloon_font: "Forced".into(),
        ..Config::default()
    };
    let st = StateFile {
        character: "c".into(),
        left: 500,
        top: 500,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with_config(vec![m], Some(st), vec![], cfg);
    t.advance(1000);
    t.req(Call::Speak("a".into()));
    assert_eq!(t.core.scene().agent_balloon.unwrap().font.family, "Forced");
}

#[test]
fn b_bal_3_anchor_is_lowest_mouth_point() {
    let mut m = character("c", 1000);
    m.canvas = (50, 50); // display 100 x 100: anchors scale by 2
    let sp = m
        .animations
        .iter_mut()
        .find(|a| a.name == "SpeakingA")
        .unwrap();
    sp.frames[0].mouths = vec![
        Mouth {
            kind: 4,
            anchor: (40, 40),
        },
        Mouth {
            kind: 1,
            anchor: (10, 30),
        },
    ];
    let mut t = T::visible(m);
    t.req(Call::Speak("a".into()));
    t.advance(t.now + 1000);
    // Speaking frame stays shown (last frame); mouth type 1 at (10,30) -> (520, 560).
    let b = t.core.scene().agent_balloon.unwrap();
    assert_eq!(b.tail_side, TailSide::Bottom);
    assert_eq!(b.tail[0].0, 520);
}

#[test]
fn b_pick_a_speakable_keeps_animation_with_mouths() {
    let mut m = character("c", 100);
    let mut f = fr(5000);
    f.mouths = vec![Mouth {
        kind: 0,
        anchor: (1, 1),
    }];
    m.animations.push(anim("Talky", vec![f]));
    let mut t = T::visible(m);
    let p = t.req(Call::Play("Talky".into()));
    t.call(Call::Stop(p)).unwrap();
    t.req(Call::Speak("hi".into()));
    // Keeps Talky (no Speaking state played), output starts at once.
    assert_eq!(current_anim(&t), "Talky");
    assert!(t.core.scene().agent_balloon.is_some());
}

#[test]
fn b_lip_2_no_mouth_during_text_speak() {
    let mut m = character("c", 100);
    m.animations
        .iter_mut()
        .find(|a| a.name == "SpeakingA")
        .unwrap()
        .frames[0]
        .mouths = vec![Mouth {
        kind: 0,
        anchor: (1, 1),
    }];
    let mut t = T::visible(m);
    t.req(Call::Speak("one two three".into()));
    for k in 1..10 {
        t.advance(t.now + 100 * k);
        if let Picture::Frame { mouth, .. } = t.core.scene().character.unwrap().picture {
            assert_eq!(mouth, None);
        }
    }
}

#[test]
fn b_o97_4_play_group_picks_variant() {
    let mut m = CharacterModel::new("o", Family::Office97, (10, 10));
    for v in ["Greeting.1", "Greeting.2", "Greeting.3"] {
        m.animations.push(anim(
            v,
            vec![Frame {
                ms: 100,
                has_picture: true,
                pose: Some(1),
                ..Default::default()
            }],
        ));
    }
    m.states.push((
        "Greeting".into(),
        vec![
            "Greeting.1".into(),
            "Greeting.2".into(),
            "Greeting.3".into(),
        ],
    ));
    let st = StateFile {
        character: "o".into(),
        left: 0,
        top: 0,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(vec![m], Some(st), vec![]);
    t.core.set_draws(Box::new(ScriptedDraws::new([2])));
    t.call(Call::SetIdleOn(false)).unwrap();
    t.req(Call::Play("greeting".into()));
    assert_eq!(current_anim(&t), "Greeting.3");
    assert!(
        t.core
            .properties()
            .animation_names
            .contains(&"Greeting".to_string())
    );
}

#[test]
fn b_cfg_1_defaults() {
    let c = Config::default();
    assert_eq!(c.character, None);
    assert_eq!(c.language, LanguageSetting::Auto);
    assert!(c.sound_effects && c.balloon && c.idle);
    assert_eq!(c.balloon_font, "");
    assert_eq!(c.speaking_speed, 1.0);
    assert_eq!(c.double_click_ms, 500);
    // `idle` is the initial IdleOn.
    let cfg = Config {
        idle: false,
        ..Config::default()
    };
    let t = T::with_config(vec![character("c", 1)], None, vec![], cfg);
    assert!(!t.core.properties().idle_on);
}

#[test]
fn b_show_4_cause_codes() {
    let mut t = T::visible(character("c", 0));
    // Program: Shown 4, Hidden 3, Move 2; user: Shown 2 (tray), Hidden 1 (tray) and 7
    // (menu), Move 1 (drag); display change: Move 4.
    t.req(Call::Hide { fast: true });
    t.req(Call::Show { fast: true });
    t.req(Call::MoveTo {
        x: 10,
        y: 10,
        speed: 0,
    });
    t.ev(Event::Tray(TrayInput::Menu(MenuAction::Hide)));
    t.advance(t.now + 100);
    t.ev(Event::Tray(TrayInput::Activate { x: 0, y: 0 }));
    t.advance(t.now + 100);
    t.press(PointerKind::Press, Surface::Character, 2, 11, 11);
    t.press(PointerKind::Release, Surface::Character, 2, 11, 11);
    t.ev(Event::Menu(MenuInput::Activate(0)));
    t.advance(t.now + 100);
    t.ev(Event::Tray(TrayInput::Activate { x: 0, y: 0 }));
    t.advance(t.now + 100);
    t.now += 1000;
    t.press(PointerKind::Press, Surface::Character, 1, 11, 11);
    t.press(PointerKind::Motion, Surface::Character, 1, 21, 11);
    t.press(PointerKind::Release, Surface::Character, 1, 21, 11);
    t.ev(Event::Outputs(vec![output(50, 50)]));
    let causes: Vec<String> = t
        .signals()
        .into_iter()
        .filter_map(|(_, s)| match s {
            Signal::Shown { cause } => Some(format!("S{cause}")),
            Signal::Hidden { cause } => Some(format!("H{cause}")),
            Signal::Move { cause, .. } => Some(format!("M{cause}")),
            _ => None,
        })
        .collect();
    assert_eq!(
        causes,
        vec!["H3", "S4", "M2", "H1", "S2", "H7", "S2", "M1", "M4"]
    );
}

#[test]
fn r_ob_2_text_colours() {
    let mut t = T::visible(character("c", 100));
    t.req(Call::Ask(AskSpec {
        text: Some("body".into()),
        labels: Some(vec!["label".into()]),
        animation: Some(String::new()),
        ..Default::default()
    }));
    let s = t.core.scene().office_balloon.unwrap();
    assert_eq!(s.text[0].runs[0].color, [0, 0, 0]);
    assert_eq!(s.labels[0].lines[0].runs[0].color, [0, 0, 0x80]);
}

#[test]
fn b_ask_7_autodown_hide_closes_with_status_3() {
    let mut t = T::visible(character("c", 100));
    let id = t.req(Call::Ask(ask("autodown")));
    t.req(Call::Hide { fast: true });
    assert_eq!(ask_complete(&t, id).unwrap().0, 0);
    assert_eq!(
        t.complete_of(id).unwrap(),
        (t.now, 3, errors::HIDDEN.to_string())
    );
}

#[test]
fn r_move_2_drag_cancel_keeps_output_and_emits_no_target_move() {
    let mut t = T::with(
        vec![character("c", 0)],
        Some(StateFile {
            character: "c".into(),
            left: 500,
            top: 500,
            visible: true,
            chosen: true,
            ..Default::default()
        }),
        vec![],
    );
    t.ev(Event::Outputs(vec![
        output(1920, 1080),
        OutputInfo {
            id: 2,
            rect: Rect::new(1920, 0, 1920, 1080),
            scale: 1.0,
        },
    ]));
    t.advance(1000);
    let id = t.req(Call::MoveTo {
        x: 1500,
        y: 500,
        speed: 1000,
    });
    t.advance(t.now + 80);
    let (x, y) = t.pos();
    t.press(PointerKind::Press, Surface::Character, 1, x + 5, y + 5);
    t.press(PointerKind::Motion, Surface::Character, 1, x + 2500, y + 5);
    t.advance(t.now + 2000);
    let (_, st, reason) = t.complete_of(id).unwrap();
    assert_eq!((st, reason.as_str()), (1, errors::DRAGGED));
    // No Move to the target, and the output is not recomputed during the drag.
    assert_eq!(t.count(|s| matches!(s, Signal::Move { cause: 2, .. })), 0);
    assert_eq!(t.core.scene().character.unwrap().output, Some(1));
    t.press(PointerKind::Release, Surface::Character, 1, x + 2500, y + 5);
    assert_eq!(t.count(|s| matches!(s, Signal::Move { cause: 1, .. })), 1);
    assert_eq!(t.core.scene().character.unwrap().output, Some(2));
    // A slide that would begin while a drag runs fails with Dragged at once.
    let (x, y) = t.pos();
    t.now += 1000;
    t.press(PointerKind::Press, Surface::Character, 1, x + 5, y + 5);
    t.press(PointerKind::Motion, Surface::Character, 1, x + 50, y + 5);
    let id = t.req(Call::MoveTo {
        x: 0,
        y: 0,
        speed: 1000,
    });
    t.advance(t.now + 100);
    assert_eq!(t.complete_of(id).unwrap().2, errors::DRAGGED);
    assert_ne!(t.pos(), (0, 0));
}

fn gallery_open(t: &mut T) {
    let (x, y) = t.pos();
    t.press(PointerKind::Press, Surface::Character, 2, x + 1, y + 1);
    t.press(PointerKind::Release, Surface::Character, 2, x + 1, y + 1);
    t.ev(Event::Menu(MenuInput::Activate(3)));
}

fn sized(id: &str, w: u32, h: u32, rest: Option<(i32, i32, i32, i32)>) -> CharacterModel {
    let mut m = character(id, 100);
    m.display = (w, h);
    m.canvas = (w, h);
    m.rest_box = rest;
    m
}

#[test]
fn b_char_5_new_character_keeps_the_bottom_centre() {
    // a: foot (40, 90) from its rest box; b: no rest box, foot = frame bottom centre (25, 150);
    // c: 200 x 200, foot (100, 200).
    let chars = vec![
        sized("a", 100, 100, Some((20, 10, 61, 90))),
        sized("b", 50, 150, None),
        sized("c", 200, 200, None),
    ];
    let st = |left, top| StateFile {
        character: "a".into(),
        left,
        top,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(chars.clone(), Some(st(500, 500)), vec![]);
    t.advance(1000);
    t.call(Call::Select("b".into())).unwrap();
    assert_eq!(t.pos(), (540 - 25, 590 - 150));
    t.call(Call::Select("a".into())).unwrap();
    assert_eq!(t.pos(), (500, 500));
    // Pulled inside the output when the new frame would stick out (right edge here).
    let mut t = T::with(chars, Some(st(1820, 980)), vec![]);
    t.advance(1000);
    t.call(Call::Select("c".into())).unwrap();
    assert_eq!(t.pos(), (1920 - 200, 1070 - 200));
}

#[test]
fn b_gal_1_balloon_and_buttons_stay_while_browsing() {
    // All stand on (550, 600). The envelope of the catalog is 100 x 120 (c), so the
    // balloon is placed once above y 480, for every candidate. d's description is long: the
    // common body size is the one d needs, and the buttons sit at its bottom for all.
    let mut d = sized("d", 100, 40, None);
    d.info[0].description = "A long description that needs more lines than the others. ".repeat(4);
    let chars = vec![
        sized("a", 100, 100, None),
        sized("b", 96, 92, None),
        sized("c", 100, 120, Some((0, 30, 100, 120))),
        d,
    ];
    let st = StateFile {
        character: "a".into(),
        left: 500,
        top: 500,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(chars.clone(), Some(st.clone()), vec![]);
    t.advance(1000);
    open_gallery(&mut t);
    let scene = |t: &T| t.core.scene().office_balloon.unwrap();
    let rects = |t: &T| -> Vec<Rect> { scene(t).buttons.iter().map(|b| b.rect).collect() };
    let b0 = scene(&t).body;
    let r0 = rects(&t);
    assert_eq!(b0.bottom(), 600 - 120 - 4, "above the envelope");
    let next = |t: &mut T, id: &str, pos: (i32, i32)| {
        key(t, Key::Char('n'));
        assert_eq!(t.core.properties().character, id);
        assert_eq!(t.pos(), pos);
    };
    next(&mut t, "b", (502, 508));
    assert_eq!((scene(&t).body, rects(&t)), (b0, r0.clone()), "kept for b");
    // Focus and hover changes keep it there.
    key(&mut t, Key::Tab);
    let ok = r0[2];
    t.press(
        PointerKind::Motion,
        Surface::OfficeBalloon,
        0,
        ok.x + 1,
        ok.y + 1,
    );
    assert_eq!(scene(&t).body, b0, "kept after Tab and hover");
    next(&mut t, "c", (500, 480));
    assert_eq!((scene(&t).body, rects(&t)), (b0, r0.clone()), "kept for c");
    next(&mut t, "d", (500, 560));
    assert_eq!((scene(&t).body, rects(&t)), (b0, r0.clone()), "kept for d");
    // d's text fills the body down to the buttons; a's leaves room above them.
    let last = |t: &T| scene(t).text.last().unwrap().y;
    assert!(last(&t) + 13 > r0[0].y - 20, "d needs the full height");
    for id in ["c", "b", "a"] {
        key(&mut t, Key::Char('b'));
        assert_eq!(t.core.properties().character, id);
        assert_eq!(
            (scene(&t).body, rects(&t)),
            (b0, r0.clone()),
            "kept for {id}"
        );
    }
    assert!(last(&t) + 13 < r0[0].y - 20, "a leaves room");
    // A candidate too tall for room above: the envelope is pulled inside the output
    // (500, 0, 100 x 1000) and the balloon goes beside it, for every candidate.
    let mut chars = chars;
    chars.push(sized("e", 100, 1000, None));
    let mut t = T::with(chars, Some(st), vec![]);
    t.advance(1000);
    open_gallery(&mut t);
    let b0 = scene(&t).body;
    assert_eq!(
        (b0.x, b0.y),
        (600 + 4, 0),
        "beside the envelope, not B-OB-4"
    );
    assert_eq!(t.pos(), (500, 500));
    for (k, id) in [('n', "b"), ('n', "c"), ('n', "d"), ('n', "e"), ('b', "d")] {
        key(&mut t, Key::Char(k));
        assert_eq!(t.core.properties().character, id);
        assert_eq!(scene(&t).body, b0, "kept for {id}");
    }
}

#[test]
fn b_gal_1_balloon_stays_next_to_the_envelope() {
    // a stands on (550, 600). The envelope is w's frame, 900 x 100 (1800 x 200 at size 2,
    // pulled to x 0), far wider than the body, and n is narrow: the balloon stays at the
    // envelope's corner for every candidate, opens there again, and after a size change it
    // is placed once next to the new envelope and stays there.
    let chars = vec![
        sized("a", 100, 100, None),
        sized("n", 20, 40, None),
        sized("w", 900, 100, None),
    ];
    let st = StateFile {
        character: "a".into(),
        left: 500,
        top: 500,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(chars, Some(st), vec![]);
    t.advance(1000);
    let body = |t: &T| t.core.scene().office_balloon.unwrap().body;
    let walk = |t: &mut T, b0: Rect| {
        for (k, id) in [('n', "n"), ('n', "w"), ('b', "n"), ('b', "a")] {
            key(t, Key::Char(k));
            assert_eq!(t.core.properties().character, id);
            assert_eq!(body(t), b0, "kept for {id}");
        }
    };
    open_gallery(&mut t);
    let b0 = body(&t);
    assert_eq!(
        (b0.x, b0.bottom()),
        (100, 600 - 100 - 4),
        "above the envelope"
    );
    // Hovering Next does not move it (in 0.2.0 it was placed again next to a on hover or
    // press, and the release missed Next).
    let nb = t.core.scene().office_balloon.unwrap().buttons[1].rect;
    t.press(
        PointerKind::Motion,
        Surface::OfficeBalloon,
        0,
        nb.x + 1,
        nb.y + 1,
    );
    assert_eq!(body(&t), b0, "kept on hover");
    walk(&mut t, b0);
    key(&mut t, Key::Escape);
    t.advance(t.now + 1000);
    open_gallery(&mut t);
    assert_eq!(body(&t), b0, "opens at the same place");
    t.call(Call::SetScale(2)).unwrap();
    let b1 = body(&t);
    assert_eq!(
        (b1.x, b1.bottom()),
        (0, 600 - 200 - 4),
        "above the new envelope"
    );
    walk(&mut t, b1);
}

#[test]
fn b_gal_1_reopens_where_it_closed() {
    // a stands on (550, 1070) at the bottom of the output. p's rest picture ends 100 px
    // above its frame's bottom, so p is pulled up and its foot, and the a after it, stand
    // 90 px higher. The balloon stays for both, and reopens where it closed although the
    // envelope moved with the foot; after a move it is placed anew.
    let chars = vec![
        sized("a", 100, 100, None),
        sized("p", 100, 200, Some((0, 0, 100, 100))),
    ];
    let st = StateFile {
        character: "a".into(),
        left: 500,
        top: 970,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(chars, Some(st), vec![]);
    t.advance(1000);
    let body = |t: &T| t.core.scene().office_balloon.unwrap().body;
    open_gallery(&mut t);
    let b0 = body(&t);
    assert_eq!(b0.bottom(), 1070 - 200 - 4, "above the envelope");
    for (k, id) in [('n', "p"), ('b', "a")] {
        key(&mut t, Key::Char(k));
        assert_eq!(t.core.properties().character, id);
        assert_eq!(body(&t), b0, "kept for {id}");
    }
    assert_eq!(t.pos(), (500, 880), "a after p stands higher");
    key(&mut t, Key::Escape);
    t.advance(t.now + 1000);
    open_gallery(&mut t);
    assert_eq!(body(&t), b0, "opens where it closed");
    // Cancel from p (back to a), then OK on p.
    for (ok, id) in [(false, "a"), (true, "p")] {
        key(&mut t, Key::Char('n'));
        assert_eq!(body(&t), b0, "kept for p");
        if ok {
            let r = t.core.scene().office_balloon.unwrap().buttons[2].rect;
            t.press(
                PointerKind::Press,
                Surface::OfficeBalloon,
                1,
                r.x + 1,
                r.y + 1,
            );
            t.press(
                PointerKind::Release,
                Surface::OfficeBalloon,
                1,
                r.x + 1,
                r.y + 1,
            );
        } else {
            key(&mut t, Key::Escape);
        }
        assert!(t.core.scene().office_balloon.is_none(), "closed");
        assert_eq!(t.core.properties().character, id);
        t.advance(t.now + 1000);
        open_gallery(&mut t);
        assert_eq!(body(&t), b0, "opens where it closed on {id}");
    }
    key(&mut t, Key::Escape);
    t.req(Call::MoveTo {
        x: 500,
        y: 500,
        speed: 0,
    });
    t.advance(t.now + 1000);
    assert_eq!(t.pos(), (500, 500));
    open_gallery(&mut t);
    assert_eq!(body(&t).bottom(), 600 - 200 - 4, "placed anew after a move");
}

/// B-GAL-1: a candidate with ExtraData shows one of its intro phrases instead of the
/// description, drawn when it is shown; the common size covers every phrase.
#[test]
fn b_gal_1_intro_phrase() {
    let mut a = sized("a", 100, 100, None);
    a.info[0].extra = format!(
        "Short hello.~~{}^^A reminder.",
        "A long intro phrase that needs several lines. ".repeat(4)
    );
    let chars = vec![a, sized("b", 100, 100, None)];
    let mut t = T::with(
        chars,
        Some(StateFile {
            character: "a".into(),
            left: 500,
            top: 500,
            visible: true,
            chosen: true,
            ..Default::default()
        }),
        vec![],
    );
    t.advance(1000);
    let text = |t: &T| -> String {
        let s = t.core.scene().office_balloon.unwrap();
        s.text
            .iter()
            .flat_map(|l| l.runs.iter().map(|r| r.text.trim().to_string()))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let body = |t: &T| t.core.scene().office_balloon.unwrap().body;
    t.core.set_draws(Box::new(ScriptedDraws::new([1; 64])));
    open_gallery(&mut t);
    assert!(text(&t).starts_with("A long intro phrase"), "{}", text(&t));
    let b0 = body(&t);
    key(&mut t, Key::Char('n'));
    assert_eq!(text(&t), "Desc b", "no ExtraData: the description");
    assert_eq!(body(&t), b0);
    t.core.set_draws(Box::new(ScriptedDraws::new([0; 64])));
    key(&mut t, Key::Char('b'));
    assert_eq!(text(&t), "Short hello.");
    assert_eq!(body(&t), b0, "sized for the longest phrase");
}

/// B-GAL-1: the common size follows the output (a smaller one: too big for it, so each
/// balloon is sized for its own text) and an empty catalog keeps the own size.
#[test]
fn b_gal_1_common_size_follows_output_and_catalog() {
    let mut d = sized("d", 100, 40, None);
    d.info[0].description = "word ".repeat(1200);
    let mut t = T::with(
        vec![sized("a", 100, 100, None), d],
        Some(StateFile {
            character: "a".into(),
            left: 500,
            top: 400,
            visible: true,
            chosen: true,
            ..Default::default()
        }),
        vec![],
    );
    t.advance(1000);
    open_gallery(&mut t);
    let wide = t.core.scene().office_balloon.unwrap().body.w;
    assert!(wide > 800, "{wide}");
    let fits = |t: &T, m: Rect| {
        let s = t.core.scene().office_balloon.unwrap();
        let (w, b) = (s.window, s.body);
        assert!(w.x >= m.x && w.y >= m.y && w.right() <= m.right() && w.bottom() <= m.bottom());
        assert!(
            b.w > 0
                && s.buttons
                    .iter()
                    .all(|x| x.rect.x >= b.x && x.rect.right() <= b.right())
        );
    };
    t.ev(Event::Outputs(vec![output(800, 600)]));
    fits(&t, Rect::new(0, 0, 800, 600));
    assert_eq!(t.pos(), (500, 400), "no B-OB-4 move");
    t.ev(Event::Catalog(vec![]));
    fits(&t, Rect::new(0, 0, 800, 600));
}

#[test]
fn b_gal_1_hide_closes_as_cancel() {
    let st = StateFile {
        character: "a".into(),
        left: 500,
        top: 500,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    // User hide after Next: back to the original, which hides with cause 7.
    let mut t = T::with(
        vec![character("a", 100), character("b", 100)],
        Some(st.clone()),
        vec![],
    );
    t.advance(1000);
    gallery_open(&mut t);
    t.ev(Event::Key {
        key: Key::Char('n'),
        modifiers: 0,
    });
    assert_eq!(t.core.properties().character, "b");
    t.advance(t.now + 1000);
    let (x, y) = t.pos();
    t.press(PointerKind::Press, Surface::Character, 2, x + 1, y + 1);
    t.press(PointerKind::Release, Surface::Character, 2, x + 1, y + 1);
    t.ev(Event::Menu(MenuInput::Activate(0)));
    assert_eq!(t.core.properties().character, "a");
    assert!(t.core.scene().office_balloon.is_none());
    t.advance(t.now + 1000);
    assert!(
        t.signals()
            .iter()
            .any(|(_, s)| *s == Signal::Hidden { cause: 7 })
    );
    assert!(!t.core.properties().visible);
    t.advance(t.now + 10_000);
    assert!(!t.core.properties().visible);
    // Program Hide after Next: back to the original, hidden with cause 3, not re-shown.
    let mut t = T::with(
        vec![character("a", 100), character("b", 100)],
        Some(st),
        vec![],
    );
    t.advance(1000);
    gallery_open(&mut t);
    t.ev(Event::Key {
        key: Key::Char('n'),
        modifiers: 0,
    });
    t.advance(t.now + 1000);
    let id = t.req(Call::Hide { fast: false });
    t.advance(t.now + 1000);
    assert_eq!(t.core.properties().character, "a");
    assert_eq!(t.complete_of(id).unwrap().1, 0);
    assert!(
        t.signals()
            .iter()
            .any(|(_, s)| *s == Signal::Hidden { cause: 3 })
    );
    t.advance(t.now + 10_000);
    assert!(!t.core.properties().visible);
}

fn noexit_loop(m: &mut CharacterModel) {
    let mut f = fr(100);
    f.branches = vec![Branch::Prob { target: 0, p: 100 }];
    m.animations.push(anim("Spin", vec![f]));
}

#[test]
fn r_q_6_loop_without_exit_stop_then_next_request() {
    let mut m = character("c", 100);
    noexit_loop(&mut m);
    let mut t = T::visible(m.clone());
    let a = t.req(Call::Play("Spin".into()));
    t.advance(t.now + 300);
    t.call(Call::Stop(0)).unwrap();
    assert_eq!(t.complete_of(a).unwrap().1, 3);
    let h = t.req(Call::Hide { fast: true });
    t.advance(t.now + 3000);
    assert_eq!(t.complete_of(h).unwrap().1, 0);
    // B-UI-4 with the same loop.
    let mut t = T::visible(m);
    t.req(Call::Play("Spin".into()));
    t.advance(t.now + 300);
    t.press(PointerKind::Press, Surface::Character, 2, 510, 510);
    t.press(PointerKind::Release, Surface::Character, 2, 510, 510);
    t.ev(Event::Menu(MenuInput::Activate(0)));
    t.advance(t.now + 3000);
    assert!(
        t.signals()
            .iter()
            .any(|(_, s)| *s == Signal::Hidden { cause: 7 })
    );
}

// ---------- review regressions ----------

#[test]
fn b_gal_1_running_ask_is_interrupted_when_gallery_opens() {
    let st = StateFile {
        character: "a".into(),
        left: 500,
        top: 500,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(
        vec![character("a", 100), character("b", 100)],
        Some(st),
        vec![],
    );
    t.advance(1000);
    let mut spec = ask("modal");
    spec.animation = None; // Explain, 100 ms
    let id = t.req(Call::Ask(spec));
    gallery_open(&mut t);
    // B-Q-4 style: AskComplete 0 then RequestComplete 3.
    assert_eq!(ask_complete(&t, id).unwrap().0, 0);
    assert_eq!(t.complete_of(id).unwrap().1, 3);
    t.advance(t.now + 500);
    // The gallery is still the open balloon; Cancel closes it and Speak runs.
    assert_eq!(t.core.scene().office_balloon.unwrap().buttons.len(), 4);
    t.ev(Event::Key {
        key: Key::Escape,
        modifiers: 0,
    });
    let sp = t.req(Call::Speak("x".into()));
    assert_eq!(t.count(|s| *s == Signal::RequestStart { id: sp }), 1);
}

#[test]
fn b_ob_4_moves_once_not_on_refresh() {
    let mut t = T::visible(character("c", 100));
    let mut spec = ask("modal");
    spec.text = Some("word ".repeat(3000));
    t.req(Call::Ask(spec));
    let moves = t.count(|s| matches!(s, Signal::Move { cause: 2, .. }));
    let pos = t.pos();
    for _ in 0..4 {
        t.ev(Event::Key {
            key: Key::Tab,
            modifiers: 0,
        });
    }
    assert_eq!(
        t.count(|s| matches!(s, Signal::Move { cause: 2, .. })),
        moves
    );
    assert_eq!(t.pos(), pos);
}

#[test]
fn r_ui_2_hide_during_drag_forgets_press() {
    let mut t = T::visible(character("c", 0));
    t.press(PointerKind::Press, Surface::Character, 1, 510, 510);
    t.press(PointerKind::Motion, Surface::Character, 1, 530, 510);
    t.req(Call::Hide { fast: true });
    t.req(Call::Show { fast: true });
    assert!(!t.core.scene().character.unwrap().dragging);
    let id = t.req(Call::MoveTo {
        x: 0,
        y: 0,
        speed: 1000,
    });
    t.advance(t.now + 5000);
    assert_eq!(t.complete_of(id).unwrap().1, 0);
}

#[test]
fn b_ask_7_ask_shown_during_drag_is_placed_at_drag_end() {
    let mut t = T::visible(character("c", 0));
    t.press(PointerKind::Press, Surface::Character, 1, 510, 510);
    t.press(PointerKind::Motion, Surface::Character, 1, 530, 510);
    t.req(Call::Ask(ask("modal")));
    assert!(t.core.scene().office_balloon.is_none());
    t.press(PointerKind::Motion, Surface::Character, 1, 230, 510);
    t.press(PointerKind::Release, Surface::Character, 1, 230, 510);
    let b = t.core.scene().office_balloon.unwrap();
    let (x, _) = t.pos();
    assert!(
        b.window.x >= x - 300 && b.window.x <= x + 200,
        "{:?} vs {x}",
        b.window
    );
    assert_eq!(t.count(|s| *s == Signal::BalloonShown), 1);
}

#[test]
fn b_ui_4_user_hide_in_gallery_reports_hidden_by_user() {
    let st = StateFile {
        character: "a".into(),
        left: 500,
        top: 500,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with(
        vec![character("a", 100), character("b", 100)],
        Some(st),
        vec![],
    );
    t.advance(1000);
    gallery_open(&mut t);
    t.ev(Event::Key {
        key: Key::Char('n'),
        modifiers: 0,
    });
    t.advance(t.now + 1000);
    let p1 = t.req(Call::Play("Wave".into()));
    let p2 = t.req(Call::Play("Wave".into()));
    let (x, y) = t.pos();
    t.press(PointerKind::Press, Surface::Character, 2, x + 1, y + 1);
    t.press(PointerKind::Release, Surface::Character, 2, x + 1, y + 1);
    t.ev(Event::Menu(MenuInput::Activate(0)));
    assert_eq!(t.complete_of(p1).unwrap().2, errors::HIDDEN_BY_USER);
    assert_eq!(t.complete_of(p2).unwrap().2, errors::HIDDEN_BY_USER);
}

// ---------- size factor (B-SCALE-1) ----------

fn scale_state(left: i32, top: i32, scale: u32, scale_chosen: bool) -> StateFile {
    StateFile {
        character: "a".into(),
        left,
        top,
        visible: true,
        chosen: true,
        scale,
        scale_chosen,
        speech: None,
        smooth: None,
    }
}

fn persisted(t: &T) -> Option<StateFile> {
    t.log.iter().rev().find_map(|(_, o)| match o {
        Output::PersistState(s) => Some(s.clone()),
        _ => None,
    })
}

#[test]
fn b_scale_1_set_keeps_the_bottom_centre_and_persists() {
    // Foot at 1x: (40, 90) from the rest box; at 3x: ((60 + 183) / 2, 270) = (121, 270).
    let a = sized("a", 100, 100, Some((20, 10, 61, 90)));
    let mut t = T::with(vec![a], Some(scale_state(500, 500, 1, false)), vec![]);
    t.advance(1000);
    t.log.clear();
    assert_eq!(t.call(Call::SetScale(3)), Ok(ReplyValue::Unit));
    let p = t.core.properties();
    assert_eq!((p.scale, p.width, p.height), (3, 300, 300));
    assert_eq!(t.pos(), (540 - 121, 590 - 270));
    let c = t.core.scene().character.unwrap();
    assert_eq!((c.width, c.height, c.scale), (300, 300, 3));
    // Like a character switch (B-CHAR-5), the size change emits no Move.
    assert_eq!(t.count(|s| matches!(s, Signal::Move { .. })), 0);
    t.advance(t.now + 1000);
    let s = persisted(&t).expect("persisted");
    assert_eq!((s.scale, s.scale_chosen), (3, true));
    assert_eq!((s.left, s.top), (540 - 121, 590 - 270));
    // Back to 1x: the same place again.
    t.call(Call::SetScale(1)).unwrap();
    assert_eq!(t.pos(), (500, 500));
    for bad in [0, 5, 100] {
        assert_eq!(
            t.call(Call::SetScale(bad)).unwrap_err().name,
            errors::INVALID_ARGS
        );
    }
    assert_eq!(t.core.properties().scale, 1);
}

#[test]
fn b_scale_1_pulled_inside_the_output() {
    let a = sized("a", 100, 100, None);
    let mut t = T::with(vec![a], Some(scale_state(1800, 950, 1, false)), vec![]);
    t.advance(1000);
    t.call(Call::SetScale(4)).unwrap();
    // Foot (1850, 1050) would put the 400 x 400 frame at (1650, 650): right edge first.
    assert_eq!(t.pos(), (1920 - 400, 650));
    let mut t = T::with(
        vec![sized("a", 100, 100, None)],
        Some(scale_state(0, 0, 1, false)),
        vec![],
    );
    t.advance(1000);
    t.call(Call::SetScale(2)).unwrap();
    assert_eq!(t.pos(), (0, 0));
}

#[test]
fn b_scale_1_precedence_state_then_config() {
    let a = || sized("a", 100, 100, None);
    let cfg = |scale| Config {
        scale,
        ..Config::default()
    };
    // No state: the config key, also for the first-run position (B-CFG-3).
    let t = T::with_config(vec![a()], None, vec![], cfg(2));
    let p = t.core.properties();
    assert_eq!((p.scale, p.width), (2, 200));
    assert_eq!(t.pos(), (1920 - 48 - 200, 1080 - 96 - 200));
    // A chosen factor in the state wins over the config.
    let t = T::with_config(
        vec![a()],
        Some(scale_state(500, 500, 3, true)),
        vec![],
        cfg(2),
    );
    assert_eq!(t.core.properties().scale, 3);
    assert_eq!(t.pos(), (500, 500));
    // Not chosen: the config applies; the saved position (at 1x) keeps its bottom centre.
    let t = T::with_config(
        vec![a()],
        Some(scale_state(500, 500, 1, false)),
        vec![],
        cfg(2),
    );
    assert_eq!(t.core.properties().scale, 2);
    assert_eq!(t.pos(), (550 - 100, 600 - 200));
    // Out-of-range values are clamped.
    let t = T::with_config(vec![a()], None, vec![], cfg(9));
    assert_eq!(t.core.properties().scale, 4);
}

#[test]
fn b_scale_1_sighup_applies_until_the_user_chooses() {
    let mut t = T::with(
        vec![sized("a", 100, 100, None)],
        Some(scale_state(500, 500, 1, false)),
        vec![],
    );
    t.advance(1000);
    t.ev(Event::Config(Config {
        scale: 2,
        ..Config::default()
    }));
    assert_eq!(t.core.properties().scale, 2);
    assert_eq!(t.pos(), (450, 400));
    t.call(Call::SetScale(3)).unwrap();
    t.ev(Event::Config(Config {
        scale: 1,
        ..Config::default()
    }));
    assert_eq!(t.core.properties().scale, 3);
}

/// At 3x, a 100 x 100 character behaves like a 300 x 300 one at 1x: placement of both
/// balloons (mouth point, B-BAL-3, B-OB-3), MoveTo and GestureAt directions.
#[test]
fn b_scale_1_geometry_at_3x_equals_a_3x_character() {
    let mouths = |m: &mut CharacterModel| {
        let sp = m
            .animations
            .iter_mut()
            .find(|a| a.name == "SpeakingA")
            .unwrap();
        sp.frames[0].mouths = vec![Mouth {
            kind: 1,
            anchor: (10, 30),
        }];
    };
    let mut small = sized("a", 100, 100, Some((20, 10, 61, 90)));
    small.canvas = (50, 50);
    mouths(&mut small);
    let mut big = sized("a", 300, 300, Some((60, 30, 183, 270)));
    big.canvas = (50, 50);
    mouths(&mut big);
    let run = |m: CharacterModel, scale: u32| {
        let mut t = T::with(vec![m], Some(scale_state(400, 300, scale, true)), vec![]);
        t.advance(1000);
        t.req(Call::Speak("hello".into()));
        t.advance(t.now + 1000);
        let agent = t.core.scene().agent_balloon.unwrap();
        t.call(Call::Stop(0)).unwrap();
        t.advance(t.now + 3000);
        t.req(Call::Ask(AskSpec {
            text: Some("question".into()),
            animation: Some(String::new()),
            ..Default::default()
        }));
        t.advance(t.now + 100);
        let office = t.core.scene().office_balloon.unwrap();
        t.call(Call::Stop(0)).unwrap();
        t.advance(t.now + 3000);
        t.req(Call::GestureAt { x: 650, y: 310 });
        let gesture = t.core.scene().character.unwrap().picture;
        t.call(Call::Stop(0)).unwrap();
        t.advance(t.now + 3000);
        t.req(Call::MoveTo {
            x: 420,
            y: 590,
            speed: 1000,
        });
        let moving = t.core.scene().character.unwrap().picture;
        (agent, office.window, office.tail, gesture, moving, t.pos())
    };
    let (a3, o3, ot3, g3, m3, p3) = run(small, 3);
    let (a1, o1, ot1, g1, m1, p1) = run(big, 1);
    // The mouth point (10, 30) of the 50 x 50 canvas lands on the 300 x 300 frame.
    assert_eq!(a3, a1);
    assert_eq!((o3, ot3), (o1, ot1));
    assert_eq!(g3, g1);
    match &g3 {
        // Up from the 300 x 300 frame; from the 1x frame it would be GesturingLeft.
        Picture::Frame { animation, .. } => assert_eq!(animation, "GesturingUpA"),
        p => panic!("{p:?}"),
    }
    // (420, 590) lies inside the 300 x 300 frame: MovingLeft (R-MOVE-1); outside the
    // 1x frame it would be MovingDown.
    assert_eq!(m3, m1);
    match &m3 {
        Picture::Frame { animation, .. } => assert_eq!(animation, "MovingLeftA"),
        p => panic!("{p:?}"),
    }
    assert_eq!(p3, p1);
}

#[test]
fn b_scale_1_drag_at_3x_and_change_during_a_drag() {
    let mut t = T::with(
        vec![sized("a", 100, 100, None)],
        Some(scale_state(500, 500, 3, true)),
        vec![],
    );
    t.advance(1000);
    // A press far inside the 300 x 300 frame (outside the 1x one) drags 1:1.
    t.press(PointerKind::Press, Surface::Character, 1, 750, 750);
    t.press(PointerKind::Motion, Surface::Character, 1, 760, 740);
    assert_eq!(t.pos(), (510, 490));
    // A change during the drag re-anchors, and the drag goes on from there.
    t.call(Call::SetScale(1)).unwrap();
    let (x, y) = (510 + 150 - 50, 490 + 300 - 100);
    assert_eq!(t.pos(), (x, y));
    t.press(PointerKind::Motion, Surface::Character, 1, 770, 740);
    assert_eq!(t.pos(), (x + 10, y));
    t.press(PointerKind::Release, Surface::Character, 1, 770, 740);
    assert!(t.signals().iter().any(|(_, s)| *s
        == Signal::Move {
            x: x + 10,
            y,
            cause: 1
        }));
}

#[test]
fn b_scale_1_switch_and_output_change_use_the_factor() {
    let chars = vec![
        sized("a", 100, 100, Some((20, 10, 61, 90))),
        sized("b", 50, 150, None),
    ];
    let mut t = T::with(chars, Some(scale_state(500, 500, 2, true)), vec![]);
    t.advance(1000);
    // Foot of a at 2x: ((40 + 122) / 2, 180) = (81, 180) -> (581, 680); b at 2x: (50, 300).
    t.call(Call::Select("b".into())).unwrap();
    assert_eq!(t.pos(), (581 - 50, 680 - 300));
    assert_eq!(t.core.properties().width, 100);
    // B-WL-4 pulls the 2x frame inside a smaller output.
    t.ev(Event::Outputs(vec![output(600, 600)]));
    assert_eq!(t.pos(), (600 - 100, 600 - 300));
}

fn size_items(entries: &[MenuEntry]) -> Vec<(String, Option<bool>)> {
    // The tray has the speech item after it (B-TRAY-1).
    match entries
        .iter()
        .find(|e| matches!(e, MenuEntry::Submenu { .. }))
    {
        Some(MenuEntry::Submenu { entries, .. }) => entries
            .iter()
            .map(|e| match e {
                MenuEntry::Item { label, checked, .. } => (label.clone(), *checked),
                e => panic!("{e:?}"),
            })
            .collect(),
        e => panic!("{e:?}"),
    }
}

#[test]
fn b_scale_1_size_submenu_pointer_keys_and_tray() {
    let mut t = T::visible(sized("a", 100, 100, None));
    let right_click = |t: &mut T| {
        t.press(PointerKind::Press, Surface::Character, 2, 510, 520);
        t.press(PointerKind::Release, Surface::Character, 2, 510, 520);
        t.core.scene().menu.unwrap()
    };
    let m = right_click(&mut t);
    let size = m.entries.len() - 1;
    assert!(matches!(&m.entries[size], MenuEntry::Submenu { label, .. } if label == "&Size"));
    let items = size_items(&m.entries);
    assert_eq!(
        items,
        vec![
            ("&1x".to_string(), Some(true)),
            ("&2x".to_string(), Some(false)),
            ("&3x".to_string(), Some(false)),
            ("&4x".to_string(), Some(false)),
        ]
    );
    // Pointer: hovering Size opens it, the submenu item runs, the menu closes.
    t.ev(Event::Menu(MenuInput::Hover(Some(size))));
    let m = t.core.scene().menu.unwrap();
    assert_eq!((m.open, m.open_highlighted), (Some(size), None));
    // Between items the submenu stays open; another item closes it.
    t.ev(Event::Menu(MenuInput::Hover(None)));
    assert_eq!(t.core.scene().menu.unwrap().open, Some(size));
    t.ev(Event::Menu(MenuInput::Hover(Some(0))));
    assert_eq!(t.core.scene().menu.unwrap().open, None);
    // A click on Size opens it too and keeps the menu.
    t.ev(Event::Menu(MenuInput::Activate(size)));
    t.ev(Event::Menu(MenuInput::SubmenuHover(Some(2))));
    let m = t.core.scene().menu.unwrap();
    assert_eq!(
        (m.highlighted, m.open, m.open_highlighted),
        (Some(size), Some(size), Some(2))
    );
    t.ev(Event::Menu(MenuInput::SubmenuActivate(2)));
    assert!(t.core.scene().menu.is_none());
    assert_eq!(t.core.properties().scale, 3);
    t.advance(t.now + 1000);
    assert_eq!(
        persisted(&t).map(|s| (s.scale, s.scale_chosen)),
        Some((3, true))
    );
    // Keys: the mnemonic opens Size on its first item; Down, Enter.
    let m = right_click(&mut t);
    assert_eq!(size_items(&m.entries)[2].1, Some(true));
    key(&mut t, Key::Char('S'));
    let m = t.core.scene().menu.unwrap();
    assert_eq!((m.open, m.open_highlighted), (Some(size), Some(0)));
    key(&mut t, Key::Down);
    assert_eq!(t.core.scene().menu.unwrap().open_highlighted, Some(1));
    // Escape (or Left) closes only the submenu; Right opens it again.
    key(&mut t, Key::Escape);
    let m = t.core.scene().menu.unwrap();
    assert_eq!((m.highlighted, m.open), (Some(size), None));
    key(&mut t, Key::Right);
    key(&mut t, Key::Up);
    assert_eq!(t.core.scene().menu.unwrap().open_highlighted, Some(3));
    key(&mut t, Key::Left);
    assert_eq!(t.core.scene().menu.unwrap().open, None);
    key(&mut t, Key::Enter);
    key(&mut t, Key::Char('2'));
    assert!(t.core.scene().menu.is_none());
    assert_eq!(t.core.properties().scale, 2);
    // Tray: the same submenu; a choice from it.
    assert_eq!(size_items(&t.core.scene().tray.menu)[1].1, Some(true));
    t.ev(Event::Tray(TrayInput::Menu(MenuAction::Scale(4))));
    assert_eq!(t.core.properties().scale, 4);
    t.ev(Event::Tray(TrayInput::Menu(MenuAction::Scale(9))));
    assert_eq!(t.core.properties().scale, 4);
}

#[test]
fn b_scale_1_size_menu_german() {
    let cfg = Config {
        language: LanguageSetting::De,
        ..Config::default()
    };
    let mut t = T::with_config(vec![sized("a", 100, 100, None)], None, vec![], cfg);
    t.advance(1000);
    let (x, y) = t.pos();
    t.press(PointerKind::Press, Surface::Character, 2, x + 1, y + 1);
    t.press(PointerKind::Release, Surface::Character, 2, x + 1, y + 1);
    let m = t.core.scene().menu.unwrap();
    assert!(
        matches!(m.entries.last(), Some(MenuEntry::Submenu { label, .. }) if label == "&Größe")
    );
    key(&mut t, Key::Char('g'));
    key(&mut t, Key::Char('4'));
    assert_eq!(t.core.properties().scale, 4);
}

#[test]
fn b_scale_1_change_during_a_drag_onto_another_output_is_not_pulled_back() {
    let mut t = T::with(
        vec![sized("a", 100, 100, None)],
        Some(scale_state(500, 500, 1, true)),
        vec![],
    );
    let mut o2 = output(1000, 1080);
    o2.id = 2;
    o2.rect.x = 1920;
    t.ev(Event::Outputs(vec![output(1920, 1080), o2]));
    t.advance(1000);
    t.press(PointerKind::Press, Surface::Character, 1, 550, 550);
    t.press(PointerKind::Motion, Surface::Character, 1, 2550, 550);
    assert_eq!(t.pos(), (2500, 500));
    let out = t.core.scene().character.unwrap().output;
    t.call(Call::SetScale(2)).unwrap();
    // Bottom centre (2550, 600) kept, not pulled onto the drag's first output.
    assert_eq!(t.pos(), (2450, 400));
    assert_eq!(t.core.scene().character.unwrap().output, out);
    t.press(PointerKind::Motion, Surface::Character, 1, 2560, 550);
    assert_eq!(t.pos(), (2460, 400));
    t.press(PointerKind::Release, Surface::Character, 1, 2560, 550);
    assert_eq!(t.core.scene().character.unwrap().output, Some(2));
}

#[test]
fn b_scale_1_without_outputs_keeps_the_bottom_centre_unclamped() {
    let mut t = T::with(
        vec![sized("a", 100, 100, None)],
        Some(scale_state(500, 500, 1, true)),
        vec![],
    );
    t.advance(1000);
    t.ev(Event::Outputs(vec![]));
    t.req(Call::MoveTo {
        x: 3000,
        y: 500,
        speed: 0,
    });
    t.advance(t.now + 1000);
    assert_eq!(t.pos(), (3000, 500));
    t.call(Call::SetScale(2)).unwrap();
    assert_eq!(t.pos(), (3000 + 50 - 100, 500 + 100 - 200));
}

#[test]
fn b_scale_1_open_menu_shows_the_new_check_mark() {
    let mut t = T::visible(sized("a", 100, 100, None));
    t.press(PointerKind::Press, Surface::Character, 2, 510, 520);
    t.press(PointerKind::Release, Surface::Character, 2, 510, 520);
    t.call(Call::SetScale(3)).unwrap();
    let m = t.core.scene().menu.expect("menu stays open");
    let checked: Vec<_> = size_items(&m.entries).into_iter().map(|i| i.1).collect();
    assert_eq!(
        checked,
        vec![Some(false), Some(false), Some(true), Some(false)]
    );
}

// ---------- speech output (B-TTS) ----------

/// A character whose Speaking frame has all seven mouths.
fn talker(id: &str) -> CharacterModel {
    let mut m = character(id, 100);
    m.animations
        .iter_mut()
        .find(|a| a.name == "SpeakingA")
        .unwrap()
        .frames[0]
        .mouths = (0..7)
        .map(|kind| Mouth {
            kind,
            anchor: (50, 40),
        })
        .collect();
    m
}

fn speech_on() -> Config {
    Config {
        speech: true,
        ..Config::default()
    }
}

/// Started, visible characters (the first one shown) with `config`, log cleared.
fn speaking(chars: Vec<CharacterModel>, config: Config) -> T {
    let st = StateFile {
        character: chars[0].id.clone(),
        left: 500,
        top: 500,
        visible: true,
        chosen: true,
        ..Default::default()
    };
    let mut t = T::with_config(chars, Some(st), vec![0; 8], config);
    t.run_until_idle_armed();
    t.log.clear();
    t
}

/// The SpeechStart outputs so far: (serial, text, voice).
fn speech_starts(t: &T) -> Vec<(u64, String, VoiceSpec)> {
    t.log
        .iter()
        .filter_map(|(_, o)| match o {
            Output::SpeechStart {
                serial,
                text,
                voice,
            } => Some((*serial, text.clone(), voice.clone())),
            _ => None,
        })
        .collect()
}

fn speech_stops(t: &T) -> usize {
    t.log
        .iter()
        .filter(|(_, o)| *o == Output::SpeechStop)
        .count()
}

fn mouth(t: &T) -> Option<u8> {
    match t.core.scene().character.unwrap().picture {
        Picture::Frame { mouth, .. } => mouth,
        _ => None,
    }
}

fn balloon_lines(t: &T) -> Vec<String> {
    t.core
        .scene()
        .agent_balloon
        .map(|b| b.lines)
        .unwrap_or_default()
}

fn ph(p: &str) -> SpeechMark {
    SpeechMark::Phoneme(p.into())
}

/// The fake engine answers the last SpeechStart with `marks`; returns its time.
fn answer(t: &mut T, marks: Vec<(Ms, SpeechMark)>) -> Ms {
    let (serial, ..) = speech_starts(t).pop().expect("SpeechStart");
    t.ev(Event::Speech { serial, marks });
    t.now
}

#[test]
fn b_tts_2_r_lip_1_b_tts_4_fake_engine_drives_balloon_and_mouth() {
    use SpeechMark::*;
    let mut t = speaking(vec![talker("c")], speech_on());
    let id = t.req(Call::Speak("Hello big world".into()));
    t.advance(t.now + 100);
    assert_eq!(current_anim(&t), "SpeakingA");
    let s = speech_starts(&t);
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].1, "Hello big world");
    assert_eq!(
        s[0].2,
        VoiceSpec {
            language: "en".into(),
            gender: None,
            pitch: None,
            words_per_minute: 170,
        }
    );
    // R-BAL-7: shown, and empty until the engine reports the first word.
    assert!(t.core.scene().agent_balloon.is_some());
    assert!(balloon_lines(&t).is_empty());
    t.advance(t.now + 5000);
    assert!(balloon_lines(&t).is_empty());
    assert!(t.complete_of(id).is_none());
    let t0 = answer(
        &mut t,
        vec![
            (0, Word(0)),
            (10, ph("h")),
            (60, ph("ˈɛ")),
            (120, ph("ˈ")),
            (300, Word(6)),
            (310, ph("b")),
            (600, Word(10)),
            (650, ph("w")),
            (900, ph("_")),
            (1000, End),
        ],
    );
    t.advance(t0);
    assert_eq!(balloon_lines(&t), ["Hello"]);
    assert_eq!(mouth(&t), None);
    let at = |t: &mut T, dt: Ms| {
        t.advance(t0 + dt);
        (balloon_lines(t).join("|"), mouth(t))
    };
    assert_eq!(at(&mut t, 10), ("Hello".into(), Some(4)));
    assert_eq!(at(&mut t, 60), ("Hello".into(), Some(3)));
    // Unknown: keeps the previous mouth.
    assert_eq!(at(&mut t, 120), ("Hello".into(), Some(3)));
    assert_eq!(at(&mut t, 299), ("Hello".into(), Some(3)));
    assert_eq!(at(&mut t, 300), ("Hello big".into(), Some(3)));
    assert_eq!(at(&mut t, 310), ("Hello big".into(), Some(0)));
    assert_eq!(at(&mut t, 650), ("Hello big world".into(), Some(6)));
    assert_eq!(at(&mut t, 900), ("Hello big world".into(), Some(0)));
    assert!(t.complete_of(id).is_none());
    assert_eq!(at(&mut t, 1000), ("Hello big world".into(), None));
    assert_eq!(t.complete_of(id).unwrap(), (t0 + 1000, 0, String::new()));
    // R-BAL-10 AutoHide from the end of speech; a normal end sends no SpeechStop.
    t.advance(t0 + 2499);
    assert!(t.core.scene().agent_balloon.is_some());
    t.advance(t0 + 2500);
    assert!(t.core.scene().agent_balloon.is_none());
    assert_eq!(speech_stops(&t), 0);
}

/// R-LIP-1: a mouth type the current frame does not have is not drawn.
#[test]
fn r_lip_1_mouth_only_where_the_frame_has_it() {
    let mut m = talker("c");
    m.animations
        .iter_mut()
        .find(|a| a.name == "SpeakingA")
        .unwrap()
        .frames[0]
        .mouths
        .retain(|m| m.kind != 4);
    let mut t = speaking(vec![m], speech_on());
    t.req(Call::Speak("ah".into()));
    t.advance(t.now + 100);
    let t0 = answer(
        &mut t,
        vec![(0, ph("a")), (10, ph("o")), (20, SpeechMark::End)],
    );
    t.advance(t0);
    assert_eq!(mouth(&t), None);
    t.advance(t0 + 10);
    assert_eq!(mouth(&t), Some(6));
}

/// B-TTS-4: an engine that fails at once gives exactly the text-only Speak.
#[test]
fn b_tts_4_failed_engine_is_the_text_only_speak() {
    let run = |config: Config| {
        let mut t = speaking(vec![talker("c")], config);
        let id = t.req(Call::Speak("one \\Mrk=3\\two three".into()));
        t.advance(t.now + 100);
        if let Some((serial, ..)) = speech_starts(&t).pop() {
            t.ev(Event::SpeechFailed { serial });
        }
        t.advance(t.now + 5000);
        assert_eq!(t.complete_of(id).unwrap().1, 0);
        t.log
            .into_iter()
            .filter(|(_, o)| !matches!(o, Output::SpeechStart { .. }))
            .collect::<Vec<_>>()
    };
    let text = run(Config::default());
    assert!(
        text.iter()
            .any(|(_, o)| is_sig(o, |s| *s == Signal::Bookmark { n: 3 }))
    );
    assert_eq!(run(speech_on()), text);
    // Sound off with speech on: the text-only pacer, no speech at all.
    let mut t = speaking(
        vec![talker("c")],
        Config {
            sound_effects: false,
            ..speech_on()
        },
    );
    t.req(Call::Speak("one two".into()));
    t.advance(t.now + 5000);
    assert!(speech_starts(&t).is_empty());
}

#[test]
fn b_tts_4_map_bookmarks_and_auto_pace_off() {
    use SpeechMark::*;
    let mut t = speaking(vec![talker("c")], speech_on());
    t.call_as(
        ":1.9",
        Call::Speak("Stop \\Mrk=4\\me \\Map=\"spoken\"=\"shown text\"\\ now \\Mrk=5\\".into()),
    )
    .unwrap();
    t.advance(t.now + 100);
    assert_eq!(speech_starts(&t)[0].1, "Stop me spoken now ");
    let t0 = answer(
        &mut t,
        vec![
            (0, Word(0)),
            (200, Word(5)),
            (400, Word(8)),
            (600, Word(11)),
            (800, Word(15)),
            (1000, End),
        ],
    );
    t.advance(t0);
    assert_eq!(balloon_lines(&t).join(" "), "Stop");
    t.advance(t0 + 200);
    assert_eq!(balloon_lines(&t).join(" "), "Stop me");
    assert!(t.signals().contains(&(t0 + 200, Signal::Bookmark { n: 4 })));
    // The Map's balloon words appear with its spoken part.
    t.advance(t0 + 400);
    assert_eq!(balloon_lines(&t).join(" "), "Stop me shown text");
    t.advance(t0 + 800);
    assert_eq!(balloon_lines(&t).join(" "), "Stop me shown text now");
    assert_eq!(t.count(|s| *s == Signal::Bookmark { n: 5 }), 0);
    t.advance(t0 + 1000);
    assert!(
        t.signals()
            .contains(&(t0 + 1000, Signal::Bookmark { n: 5 }))
    );

    // AutoPace off: the whole text at once, the end is the engine's.
    let mut m = talker("c");
    m.balloon.auto_pace = false;
    let mut t = speaking(vec![m], speech_on());
    let id = t.req(Call::Speak("a b c".into()));
    t.advance(t.now + 100);
    assert_eq!(balloon_lines(&t).join(" "), "a b c");
    let t0 = answer(&mut t, vec![(0, Word(0)), (5000, End)]);
    t.advance(t0 + 4999);
    assert!(t.complete_of(id).is_none());
    t.advance(t0 + 5000);
    assert_eq!(t.complete_of(id).unwrap().0, t0 + 5000);
}

/// B-TTS-1: turning speech off stops the audio, the rest is paced as text; the choice
/// is persisted and wins over the config key.
#[test]
fn b_tts_1_speech_off_mid_utterance_and_persisted() {
    use SpeechMark::*;
    let mut t = speaking(vec![talker("c")], Config::default());
    assert!(!t.core.properties().speech);
    t.call(Call::SetSpeech(true)).unwrap();
    assert!(t.core.properties().speech);
    t.advance(t.now + 1000);
    assert_eq!(persisted(&t).unwrap().speech, Some(true));
    // A SIGHUP config without `speech` does not undo the user's choice.
    t.ev(Event::Config(Config::default()));
    assert!(t.core.properties().speech);
    let id = t.req(Call::Speak("a b c d".into()));
    t.advance(t.now + 100);
    let t0 = answer(
        &mut t,
        vec![(0, Word(0)), (300, Word(2)), (600, Word(4)), (2000, End)],
    );
    t.advance(t0 + 300);
    assert_eq!(balloon_lines(&t).join(" "), "a b");
    t.advance(t0 + 350);
    t.call(Call::SetSpeech(false)).unwrap();
    assert_eq!(speech_stops(&t), 1);
    // The next word at once, then R-BAL-8's interval.
    assert_eq!(balloon_lines(&t).join(" "), "a b c");
    t.advance(t0 + 350 + 352);
    assert_eq!(balloon_lines(&t).join(" "), "a b c d");
    t.advance(t0 + 350 + 2 * 352);
    assert_eq!(t.complete_of(id).unwrap().0, t0 + 350 + 2 * 352);
    t.advance(t.now + 1000);
    assert_eq!(persisted(&t).unwrap().speech, Some(false));
    assert!(!t.core.properties().speech);

    // A state file with the choice wins over the config at start; without one the
    // config key applies, also on SIGHUP.
    let st = |speech| StateFile {
        character: "c".into(),
        speech,
        ..Default::default()
    };
    let t = T::with_config(
        vec![talker("c")],
        Some(st(Some(true))),
        vec![],
        Config::default(),
    );
    assert!(t.core.properties().speech);
    let mut t = T::with_config(vec![talker("c")], Some(st(None)), vec![], Config::default());
    assert!(!t.core.properties().speech);
    t.ev(Event::Config(speech_on()));
    assert!(t.core.properties().speech);
    t.advance(t.now + 1000);
    assert_eq!(persisted(&t).map(|s| s.speech), Some(None));
}

#[test]
fn b_tts_1_b_tray_1_speak_with_and_tray_item() {
    // SpeakWith overrides the setting both ways.
    let mut t = speaking(vec![talker("c")], Config::default());
    t.req(Call::SpeakWith {
        text: "hi".into(),
        speech: Some(true),
    });
    t.advance(t.now + 100);
    assert_eq!(speech_starts(&t).len(), 1);
    let mut t = speaking(vec![talker("c")], speech_on());
    t.req(Call::SpeakWith {
        text: "hi".into(),
        speech: Some(false),
    });
    t.req(Call::SpeakWith {
        text: "ho".into(),
        speech: None,
    });
    t.advance(t.now + 3000);
    assert_eq!(speech_starts(&t).len(), 1);
    assert_eq!(speech_starts(&t)[0].1, "ho");

    // The tray's check item, last; not in the character's own menu.
    let mut t = speaking(vec![talker("c")], Config::default());
    let item = |t: &T| t.core.scene().tray.menu.last().cloned();
    assert_eq!(
        item(&t),
        Some(MenuEntry::Item {
            label: "S&peech".into(),
            action: MenuAction::Speech,
            checked: Some(false),
        })
    );
    t.ev(Event::Tray(TrayInput::Menu(MenuAction::Speech)));
    assert!(t.core.properties().speech);
    assert!(matches!(
        item(&t),
        Some(MenuEntry::Item {
            checked: Some(true),
            ..
        })
    ));
    t.press(PointerKind::Press, Surface::Character, 2, 510, 510);
    t.press(PointerKind::Release, Surface::Character, 2, 510, 510);
    let menu = t.core.scene().menu.unwrap().entries;
    assert!(!menu.iter().any(|e| matches!(
        e,
        MenuEntry::Item {
            action: MenuAction::Speech,
            ..
        }
    )));
}

/// B-SMOOTH-1: off by default; the tray item and the `Smooth` property set it at once in
/// the scene, it is persisted and wins over the config key; without a choice the config
/// key applies, also on SIGHUP.
#[test]
fn b_smooth_1_setting_tray_property_and_persistence() {
    let smooth = |t: &T| {
        let c = t.core.scene().character.unwrap();
        assert_eq!(c.smooth, t.core.properties().smooth);
        c.smooth
    };
    let item = |t: &T| {
        t.core.scene().tray.menu.into_iter().find(|e| {
            matches!(
                e,
                MenuEntry::Item {
                    action: MenuAction::Smooth,
                    ..
                }
            )
        })
    };
    let mut t = speaking(vec![talker("c")], Config::default());
    assert!(!smooth(&t));
    assert_eq!(
        item(&t),
        Some(MenuEntry::Item {
            label: "S&mooth Edges".into(),
            action: MenuAction::Smooth,
            checked: Some(false),
        })
    );
    t.ev(Event::Tray(TrayInput::Menu(MenuAction::Smooth)));
    assert!(smooth(&t));
    assert!(matches!(
        item(&t),
        Some(MenuEntry::Item {
            checked: Some(true),
            ..
        })
    ));
    t.advance(t.now + 1000);
    assert_eq!(persisted(&t).unwrap().smooth, Some(true));
    // A SIGHUP config without `smooth` does not undo the user's choice.
    t.ev(Event::Config(Config::default()));
    assert!(smooth(&t));
    assert_eq!(t.call(Call::SetSmooth(false)), Ok(ReplyValue::Unit));
    assert!(!smooth(&t));
    t.advance(t.now + 1000);
    assert_eq!(persisted(&t).unwrap().smooth, Some(false));
    // Not in the character's own menu.
    t.press(PointerKind::Press, Surface::Character, 2, 510, 510);
    t.press(PointerKind::Release, Surface::Character, 2, 510, 510);
    let menu = t.core.scene().menu.unwrap().entries;
    assert!(!menu.iter().any(|e| matches!(
        e,
        MenuEntry::Item {
            action: MenuAction::Smooth,
            ..
        }
    )));

    let on = Config {
        smooth: true,
        ..Config::default()
    };
    let st = |smooth| StateFile {
        character: "c".into(),
        smooth,
        ..Default::default()
    };
    let t = T::with_config(vec![talker("c")], Some(st(Some(false))), vec![], on.clone());
    assert!(!smooth(&t));
    let mut t = T::with_config(vec![talker("c")], Some(st(None)), vec![], Config::default());
    assert!(!smooth(&t));
    t.ev(Event::Config(on));
    assert!(smooth(&t));
    t.advance(t.now + 1000);
    assert_eq!(persisted(&t).map(|s| s.smooth), Some(None));
}

#[test]
fn b_tts_3_voice_from_the_manifest() {
    let mut m = talker("c");
    m.voice = Voice {
        language: Some("en-US".into()),
        gender: Some(2),
        pitch: Some(50),
        speed: Some(156),
    };
    let mut t = speaking(
        vec![m],
        Config {
            speaking_speed: 1.5,
            ..speech_on()
        },
    );
    t.req(Call::Speak("hi".into()));
    t.advance(t.now + 100);
    assert_eq!(
        speech_starts(&t)[0].2,
        VoiceSpec {
            language: "en-US".into(),
            gender: Some(2),
            pitch: Some(50),
            words_per_minute: 234,
        }
    );
    // Agent 1.5's "default" values, unknown genders and a tag no voice can have count as
    // absent.
    let mut m = talker("c");
    m.voice = Voice {
        language: Some(format!("en-{}", "x".repeat(30))),
        gender: Some(0),
        pitch: Some(65535),
        speed: Some(4294967295),
    };
    let mut t = speaking(vec![m], speech_on());
    t.req(Call::Speak("hi".into()));
    t.advance(t.now + 100);
    assert_eq!(
        speech_starts(&t)[0].2,
        VoiceSpec {
            language: "en".into(),
            gender: None,
            pitch: None,
            words_per_minute: 170,
        }
    );
}

/// B-TTS-5: every way a spoken Speak or Ask ends early stops its audio.
#[test]
fn b_tts_5_stop_hide_switch_gallery_and_ask_close_stop_speech() {
    let started = |t: &mut T, text: &str| -> u32 {
        let n = speech_starts(t).len();
        let id = t.req(Call::Speak(text.into()));
        t.advance(t.now + 100);
        assert_eq!(speech_starts(t).len(), n + 1);
        id
    };
    let chars = || vec![talker("c"), talker("d")];
    // Stop, StopAll.
    let mut t = speaking(chars(), speech_on());
    let id = started(&mut t, "a b");
    t.call(Call::Stop(id)).unwrap();
    assert_eq!(speech_stops(&t), 1);
    started(&mut t, "a b");
    t.call(Call::StopAll(vec!["speak".into()])).unwrap();
    assert_eq!(speech_stops(&t), 2);
    // A late answer for a stopped utterance does nothing.
    let (serial, ..) = speech_starts(&t).pop().unwrap();
    t.ev(Event::Speech {
        serial,
        marks: vec![(0, ph("a")), (10, SpeechMark::End)],
    });
    t.advance(t.now + 10);
    assert_eq!(mouth(&t), None);
    // User Hide (tray).
    started(&mut t, "a b");
    t.ev(Event::Tray(TrayInput::Menu(MenuAction::Hide)));
    assert_eq!(speech_stops(&t), 3);
    t.advance(t.now + 1000);
    t.ev(Event::Tray(TrayInput::Menu(MenuAction::Show)));
    t.advance(t.now + 1000);
    // A character switch.
    started(&mut t, "a b");
    t.call(Call::Select("d".into())).unwrap();
    assert_eq!(speech_stops(&t), 4);
    t.advance(t.now + 1000);
    // Browsing the gallery during a spoken say (Back from d to c).
    started(&mut t, "a b");
    open_gallery(&mut t);
    assert_eq!(speech_stops(&t), 4);
    key(&mut t, Key::Char('b'));
    assert_eq!(t.core.properties().character, "c");
    assert_eq!(speech_stops(&t), 5);
    key(&mut t, Key::Escape);
    t.advance(t.now + 1000);

    // A spoken ask: heading and text without markup; closing it stops the speech.
    let ask = |t: &mut T| {
        t.req(Call::Ask(AskSpec {
            heading: Some("Hi".into()),
            text: Some("Ready {ul 1}now{ul 0}?".into()),
            animation: Some(String::new()),
            ..Default::default()
        }))
    };
    let mut t = speaking(chars(), speech_on());
    let id = ask(&mut t);
    t.advance(t.now + 10);
    assert_eq!(speech_starts(&t)[0].1, "Hi\nReady now?");
    t.call(Call::Stop(id)).unwrap();
    assert_eq!(speech_stops(&t), 1);
    // Opening the gallery closes a spoken ask; the gallery itself is not spoken.
    ask(&mut t);
    t.advance(t.now + 10);
    assert_eq!(speech_starts(&t).len(), 2);
    open_gallery(&mut t);
    assert_eq!(speech_stops(&t), 2);
    t.advance(t.now + 1000);
    assert_eq!(speech_starts(&t).len(), 2);
    // An answered ask stops its speech too.
    t.ev(Event::Key {
        key: Key::Escape,
        modifiers: 0,
    });
    t.advance(t.now + 1000);
    ask(&mut t);
    t.advance(t.now + 10);
    assert_eq!(speech_starts(&t).len(), 3);
    t.ev(Event::Key {
        key: Key::Enter,
        modifiers: 0,
    });
    assert!(t.core.scene().office_balloon.is_none());
    assert_eq!(speech_stops(&t), 3);
    // A program Hide closes a spoken ask.
    ask(&mut t);
    t.advance(t.now + 10);
    assert_eq!(speech_starts(&t).len(), 4);
    t.req(Call::Hide { fast: true });
    assert!(t.core.scene().office_balloon.is_none());
    assert_eq!(speech_stops(&t), 4);
}

/// B-TTS-5, B-ADDON-5: Quit stops a running utterance before the daemon's Quit output (after
/// which it waits for its bridges); without one it emits no SpeechStop.
#[test]
fn b_tts_5_quit_stops_speech_first() {
    let mut t = speaking(vec![talker("c")], speech_on());
    t.req(Call::Speak("a b".into()));
    t.advance(t.now + 100);
    answer(&mut t, vec![(0, ph("a")), (5000, SpeechMark::End)]);
    t.advance(t.now + 10);
    t.log.clear();
    t.call(Call::Quit).unwrap();
    let stop = t.log.iter().position(|(_, o)| *o == Output::SpeechStop);
    let quit = t.log.iter().position(|(_, o)| *o == Output::Quit);
    assert!(stop.is_some() && stop < quit, "{:?}", t.log);
    let mut t = speaking(vec![talker("c")], speech_on());
    t.call(Call::Quit).unwrap();
    assert_eq!(speech_stops(&t), 0);
}

/// B-MENU-4, B-TTS-5: a client Speak that ends an Animate! play is spoken itself, and
/// nothing of the ended play reaches the engine.
#[test]
fn b_menu_4_b_tts_5_client_speak_ending_animate_is_spoken() {
    let mut t = speaking(vec![talker("c")], speech_on());
    t.press(PointerKind::Press, Surface::Character, 2, 510, 510);
    t.press(PointerKind::Release, Surface::Character, 2, 510, 510);
    t.ev(Event::Menu(MenuInput::Activate(4)));
    let id = t.req(Call::Speak("now".into()));
    t.advance(t.now + 300);
    assert_eq!(speech_starts(&t).len(), 1);
    assert_eq!(speech_starts(&t)[0].1, "now");
    let t0 = answer(
        &mut t,
        vec![(0, SpeechMark::Word(0)), (100, SpeechMark::End)],
    );
    t.advance(t0 + 100);
    assert_eq!(t.complete_of(id).unwrap(), (t0 + 100, 0, String::new()));
    assert_eq!(speech_stops(&t), 0);
}
