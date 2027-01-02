//! The daemon: one thread owns the core and drives it from D-Bus calls, the clock, the
//! backend's input and Unix signals. Replies and signals are sent from here, in the
//! order the core returns them (B-Q-1).

use crate::config::{self, State};
use crate::dbus::{self, Call, TestCall};
use crate::discovery;
use crate::library::{self, Shared};
use crate::present::{self, Hit, Rendered};
use bentwire_core::Core;
use bentwire_core::api::{
    self, Event, Key, MenuInput, Output, OutputInfo, PointerEvent, PointerKind, Properties,
    ReplyValue, Scene,
};
use bentwire_render::font::Fonts;
use bentwire_render::theme::Theme;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use zbus::Connection;
use zbus::Variant;
use zbus::message::Message;

pub enum Clock {
    Real(Instant),
    Fake(u64),
}

impl Clock {
    pub fn now(&self) -> u64 {
        match self {
            Clock::Real(t) => t.elapsed().as_millis() as u64,
            Clock::Fake(t) => *t,
        }
    }
}

/// Backends (Wayland, headless) present surfaces and report input as core events.
pub trait Backend {
    fn present(&mut self, r: &Rendered, scene: &Scene);
    /// Events gathered since the last call.
    fn poll(&mut self) -> Vec<Event>;
    /// Send buffered requests before the loop sleeps.
    fn flush(&mut self) {}
    /// B-WL-7: how drags are read (Agent1 `DragMode`).
    fn drag_mode(&self) -> String {
        "headless: no compositor drags".into()
    }
    /// What the backend has actually requested from the compositor (Test1.Snapshot).
    fn snapshot(&self) -> serde_json::Value {
        serde_json::Value::Null
    }
    /// When the backend wants `poll` called again without an event (B-WL-2 retry).
    fn deadline(&self) -> Option<Instant> {
        None
    }
}

pub struct App {
    pub core: Core,
    pub lib: Shared,
    pub conn: Connection,
    pub clock: Clock,
    pub test: bool,
    pub test_full: bool,
    pub outputs: Vec<OutputInfo>,
    pub next_output_id: u32,
    pub backend: Box<dyn Backend>,
    pub audio: Option<crate::audio::Audio>,
    /// B-TTS-6: espeak-ng on its thread and the second output its speech plays on; none
    /// in headless mode and with `--no-audio`.
    pub speech: Option<(crate::speech::Speech, crate::audio::Audio)>,
    /// The utterance the engine works on for the core.
    pub speech_pending: Option<u64>,
    /// No audio device by design (headless, `--no-audio`): sounds count as played, so
    /// timing is as with sound. A device that failed to open reports failures instead.
    pub silent: bool,
    pub tray: Option<crate::tray::Tray>,
    pub fonts: Fonts,
    pub theme: Option<Theme>,
    /// Where `theme` came from; a rescan that finds another one reloads it.
    pub theme_dir: Option<PathBuf>,
    pub trace: Option<std::fs::File>,
    pub dump_frames: Option<PathBuf>,
    pub dump_seq: u64,
    pub roots_cli: Vec<PathBuf>,
    pub config_paths: Vec<PathBuf>,
    pub state_path: PathBuf,
    /// B-CHAR-6 flag, kept in every state file written.
    pub install_hint_shown: bool,
    pub placeholder_hint_shown: bool,
    pub next_token: u64,
    /// Calls waiting for the core's reply: the message and its trace record.
    pub pending: HashMap<u64, (Message, serde_json::Value)>,
    pub last_scene: Option<Scene>,
    pub rendered: Rendered,
    pub last_props: Option<Properties>,
    pub quit: bool,
    pub menu_serial: u32,
    /// Surface holding the implicit grab of a Test1 press.
    pub grab: Option<Hit>,
    /// Events raised while processing a batch, fed in after it.
    pub deferred: Vec<Event>,
    /// Inside a batch of backend events: the scene is updated once at its end.
    pub batch: bool,
    /// Bridge add-ons (B-ADDON-5).
    pub bridges: crate::addons::Bridges,
}

impl App {
    pub fn trace(&mut self, mut v: serde_json::Value) {
        let t = self.clock.now();
        if let Some(f) = &mut self.trace {
            v["t"] = serde_json::json!(t);
            let _ = writeln!(f, "{v}");
        }
    }

    /// Feed one event to the core and process what comes out.
    pub fn event(&mut self, ev: Event) {
        let now = self.clock.now();
        let out = self.core.handle(now, ev);
        self.process(out);
    }

    pub fn handle_dbus(&mut self, msg: Message) {
        let Some(parsed) = dbus::parse(&msg, self.test, self.test_full) else {
            return;
        };
        let h = msg.header();
        let call = match parsed {
            Ok(c) => c,
            Err(e) => return dbus::reply_error(&self.conn, &h, &e),
        };
        let conn = self.conn.clone();
        match call {
            Call::Ping => dbus::reply(&conn, &h, &()),
            Call::Reload => {
                self.reload();
                dbus::reply(&conn, &h, &())
            }
            Call::GetMachineId => {
                let id = std::fs::read_to_string("/etc/machine-id").unwrap_or_default();
                dbus::reply(&conn, &h, &(id.trim(),))
            }
            Call::Introspect(p) => dbus::reply(
                &conn,
                &h,
                &(dbus::introspect(&p, self.test, self.test_full),),
            ),
            Call::Get(iface, name) => {
                match self
                    .prop_map(&iface)
                    .and_then(|m| m.get(name.as_str()).cloned())
                {
                    Some(v) => dbus::reply(&conn, &h, &(v,)),
                    None => dbus::reply_error(
                        &conn,
                        &h,
                        &dbus::err(
                            "org.freedesktop.DBus.Error.UnknownProperty",
                            format!("no property {iface}.{name}"),
                        ),
                    ),
                }
            }
            Call::GetAll(iface) => match self.prop_map(&iface) {
                Some(m) => dbus::reply(&conn, &h, &(m,)),
                None => dbus::reply_error(
                    &conn,
                    &h,
                    &dbus::err(
                        "org.freedesktop.DBus.Error.UnknownInterface",
                        format!("no interface {iface}"),
                    ),
                ),
            },
            Call::Core(c) => {
                let token = self.next_token;
                self.next_token += 1;
                let sender = h.sender().map(|s| s.to_string()).unwrap_or_default();
                let rec = serde_json::json!({"type": "call", "sender": sender,
                    "method": call_method(&c), "args": call_args(&c)});
                self.pending.insert(token, (msg.clone(), rec));
                self.event(Event::Call {
                    token,
                    sender,
                    call: c,
                });
            }
            Call::Test(t) => self.handle_test(&msg, t),
        }
    }

    fn handle_test(&mut self, msg: &Message, t: TestCall) {
        let conn = self.conn.clone();
        let h = msg.header();
        match t {
            TestCall::Advance(ms) => {
                let target = self.clock.now() + ms as u64;
                // Deadline by deadline, so traces carry the exact time of each step.
                while let Some(d) = self.core.next_deadline().filter(|d| *d <= target) {
                    self.clock = Clock::Fake(d.max(self.clock.now()));
                    let out = self.core.tick(d);
                    self.process(out);
                }
                self.clock = Clock::Fake(target);
                let out = self.core.advance_to(target);
                self.process(out);
                dbus::reply(&conn, &h, &());
            }
            TestCall::Pointer(kind, button, x, y) => {
                dbus::reply(&conn, &h, &());
                let kind = match kind.as_str() {
                    "press" => PointerKind::Press,
                    "release" => PointerKind::Release,
                    "motion" => PointerKind::Motion,
                    _ => PointerKind::Leave,
                };
                self.synthetic_pointer(kind, button, x, y);
            }
            TestCall::Key(k) => match parse_key(&k) {
                Some((key, modifiers)) => {
                    dbus::reply(&conn, &h, &());
                    self.event(Event::Key { key, modifiers });
                }
                None => dbus::reply_error(
                    &conn,
                    &h,
                    &dbus::err(api::errors::INVALID_ARGS, format!("unknown key {k:?}")),
                ),
            },
            TestCall::SetDraws(d) => {
                self.core
                    .set_draws(Box::new(bentwire_core::draws::ScriptedDraws::new(d)));
                dbus::reply(&conn, &h, &());
            }
            TestCall::AddOutput(spec) => match crate::args::parse_output(&spec) {
                Ok(o) => {
                    let id = self.next_output_id;
                    self.next_output_id += 1;
                    self.outputs.push(OutputInfo {
                        id,
                        rect: api::Rect::new(o.x, o.y, o.w as i32, o.h as i32),
                        scale: o.scale,
                    });
                    dbus::reply(&conn, &h, &(id,));
                    self.trace(serde_json::json!({"type": "output_added", "id": id, "spec": spec}));
                    self.event(Event::Outputs(self.outputs.clone()));
                }
                Err(e) => dbus::reply_error(&conn, &h, &dbus::err(api::errors::INVALID_ARGS, e)),
            },
            TestCall::RemoveOutput(id) => {
                if !self.outputs.iter().any(|o| o.id == id) {
                    return dbus::reply_error(
                        &conn,
                        &h,
                        &dbus::err(api::errors::INVALID_ARGS, format!("no output {id}")),
                    );
                }
                self.outputs.retain(|o| o.id != id);
                dbus::reply(&conn, &h, &());
                self.trace(serde_json::json!({"type": "output_removed", "id": id}));
                self.event(Event::Outputs(self.outputs.clone()));
            }
            TestCall::Snapshot => {
                let s = self.snapshot();
                dbus::reply(&conn, &h, &(s,));
            }
        }
    }

    /// A Test1 pointer event: hit-tested like a compositor would, with an implicit grab
    /// from press to release, and menu clicks mapped to items (B-WL-5, B-WL-9).
    pub fn synthetic_pointer(&mut self, kind: PointerKind, button: u32, x: i32, y: i32) {
        let target = match kind {
            PointerKind::Press => {
                let h = present::hit(&self.rendered, x, y);
                self.menu_serial += 1;
                if self.rendered.menu.is_some()
                    && !matches!(h, Some(Hit::Menu(_) | Hit::Submenu(_)))
                {
                    // A press outside the grabbed popup: popup_done.
                    return self.event(Event::Menu(MenuInput::Dismiss));
                }
                self.grab = h;
                h
            }
            PointerKind::Release => self.grab.take().map(|g| match g {
                Hit::Menu(_) | Hit::Submenu(_) => match present::hit(&self.rendered, x, y) {
                    Some(h @ (Hit::Menu(_) | Hit::Submenu(_))) => h,
                    _ => Hit::Menu(None),
                },
                other => other,
            }),
            _ => self.grab.or_else(|| present::hit(&self.rendered, x, y)),
        };
        match target {
            Some(Hit::Menu(i)) => match kind {
                PointerKind::Release => {
                    if let Some(i) = i {
                        self.event(Event::Menu(MenuInput::Activate(i)))
                    }
                }
                PointerKind::Motion => self.event(Event::Menu(MenuInput::Hover(i))),
                _ => {}
            },
            Some(Hit::Submenu(i)) => match kind {
                PointerKind::Release => {
                    if let Some(i) = i {
                        self.event(Event::Menu(MenuInput::SubmenuActivate(i)))
                    }
                }
                PointerKind::Motion => self.event(Event::Menu(MenuInput::SubmenuHover(i))),
                _ => {}
            },
            Some(Hit::Surface(surface)) => self.event(Event::Pointer(PointerEvent {
                kind,
                surface,
                button,
                modifiers: 0,
                x,
                y,
            })),
            None => {}
        }
    }

    pub fn snapshot(&self) -> String {
        use serde_json::json;
        let s = self.last_scene.clone().unwrap_or_else(|| self.core.scene());
        let r = &self.rendered;
        let rect = |q: api::Rect| json!({"x": q.x, "y": q.y, "w": q.w, "h": q.h});
        let mut surfaces = Vec::new();
        if let Some(c) = &r.character {
            // Bounding box of the input region, the alpha > 0 shape (B-PIX-3), on screen.
            let i = &c.buf.input;
            let opaque = (!i.is_empty()).then(|| {
                let x0 = i.iter().map(|q| q.x).min().unwrap_or(0);
                let y0 = i.iter().map(|q| q.y).min().unwrap_or(0);
                let x1 = i.iter().map(|q| q.x + q.w).max().unwrap_or(0);
                let y1 = i.iter().map(|q| q.y + q.h).max().unwrap_or(0);
                rect(api::Rect::new(c.x + x0, c.y + y0, x1 - x0, y1 - y0))
            });
            surfaces.push(
                json!({"kind": "character", "x": c.x, "y": c.y, "w": c.buf.w,
                "h": c.buf.h, "mapped": true, "output": c.output, "buffer_scale": c.buf.scale,
                "opaque": opaque}),
            );
        }
        for b in r.balloons.iter().flatten() {
            let kind = if b.office {
                "office_balloon"
            } else {
                "agent_balloon"
            };
            surfaces.push(
                json!({"kind": kind, "x": b.x, "y": b.y, "w": b.buf.w, "h": b.buf.h,
                "mapped": true}),
            );
        }
        for (kind, m) in [("menu", &r.menu), ("submenu", &r.submenu)] {
            if let Some(m) = m {
                surfaces.push(
                    json!({"kind": kind, "x": m.x, "y": m.y, "w": m.buf.w, "h": m.buf.h,
                    "mapped": true}),
                );
            }
        }
        let office = s.office_balloon.as_ref().map(|b| {
            json!({
                "buttons": b.buttons.iter().map(|x| json!({"caption": x.caption,
                    "rect": rect(x.rect), "state": format!("{:?}", x.state)})).collect::<Vec<_>>(),
                "labels": b.labels.iter().map(|x| json!({"rect": rect(x.rect),
                    "clickable": x.clickable})).collect::<Vec<_>>(),
                "checkboxes": b.checkboxes.iter().map(|x| json!({"rect": rect(x.rect),
                    "checked": x.checked})).collect::<Vec<_>>(),
                // #58: the A-THEME-1 theme drawn, null for the look-alike.
                "theme": self.theme_in_use().map(|d| json!({
                    "id": d.file_name().map(|n| n.to_string_lossy()),
                    "dir": d,
                })),
            })
        });
        let items = |m: &present::MenuSurface| {
            m.entries
                .iter()
                .zip(&m.geometry.items)
                .map(|(e, q)| match e {
                    api::MenuEntry::Item { label, checked, .. } => {
                        json!({"label": label, "x": m.x + q.x, "y": m.y + q.y, "w": q.w, "h": q.h,
                            "checked": checked})
                    }
                    api::MenuEntry::Submenu { label, .. } => {
                        json!({"label": label, "x": m.x + q.x, "y": m.y + q.y, "w": q.w, "h": q.h,
                            "submenu": true})
                    }
                    api::MenuEntry::Separator => json!({"separator": true}),
                })
                .collect::<Vec<_>>()
        };
        let menu = r.menu.as_ref().map(items);
        let submenu = r.submenu.as_ref().map(items);
        let p = self.core.properties();
        // B-CHAR-5: the opaque box of the rest picture at the current position and size
        // factor (B-SCALE-1), through the renderer's alpha shape (B-PIX-3).
        let rest_opaque = library::rest_picture(&self.lib.borrow(), &p.character).and_then(|pic| {
            let (w, h) = (pic.width * p.scale, pic.height * p.scale);
            let b = bentwire_render::picture::picture_buffer(&pic, w, h, 1);
            let i = &b.input_region;
            let x0 = i.iter().map(|q| q.x).min()?;
            let y0 = i.iter().map(|q| q.y).min()?;
            let x1 = i.iter().map(|q| q.x + q.w).max()?;
            let y1 = i.iter().map(|q| q.y + q.h).max()?;
            Some(rect(api::Rect::new(
                p.left + x0,
                p.top + y0,
                x1 - x0,
                y1 - y0,
            )))
        });
        json!({
            "character": p.character,
            "visible": p.visible,
            "left": p.left,
            "top": p.top,
            "scale": p.scale,
            "rest_opaque": rest_opaque,
            // R-LIP-1: the frame and the mouth drawn on it.
            "picture": s.character.as_ref().and_then(|c| match &c.picture {
                api::Picture::Frame { animation, frame, mouth } =>
                    Some(json!({"animation": animation, "frame": frame, "mouth": mouth})),
                _ => None,
            }),
            "keyboard_interactivity": if r.keyboard { "on_demand" } else { "none" },
            "surfaces": surfaces,
            "office_balloon": office,
            "agent_balloon_lines": s.agent_balloon.as_ref().map(|b| b.lines.clone()),
            "menu": menu,
            "submenu": submenu,
            "tray": {"title": s.tray.title, "tooltip": s.tray.tooltip},
            "backend": self.backend.snapshot(),
            "outputs": self.outputs.iter().map(|o| json!({"id": o.id, "x": o.rect.x,
                "y": o.rect.y, "w": o.rect.w, "h": o.rect.h, "scale": o.scale})).collect::<Vec<_>>(),
        })
        .to_string()
    }

    /// The directory of the A-THEME-1 balloon theme drawn, if one loaded.
    fn theme_in_use(&self) -> Option<&std::path::Path> {
        self.theme.as_ref().and(self.theme_dir.as_deref())
    }

    fn prop_map(&self, iface: &str) -> Option<HashMap<&'static str, Variant<'static>>> {
        let p = self.core.properties();
        match iface {
            dbus::AGENT_IFACE => {
                let mut m = dbus::agent_props_map(&p);
                m.insert("DragMode", Variant::from(self.backend.drag_mode()));
                let theme = self.theme_in_use().map(|d| d.display().to_string());
                m.insert("BalloonTheme", Variant::from(theme.unwrap_or_default()));
                Some(m)
            }
            dbus::CHAR_IFACE => Some(dbus::char_props_map(&p)),
            _ => None,
        }
    }

    /// Every event the backend has, then one scene update (B-WL-7): a scene update draws
    /// the character at the buffer scale, so updating after each pointer motion of a drag
    /// fell behind the pointer on a fractionally scaled output (buffer scale 2).
    pub fn backend_events(&mut self) {
        let evs = self.backend.poll();
        if evs.is_empty() {
            return;
        }
        self.batch = true;
        for ev in evs {
            if let Event::Outputs(o) = &ev {
                self.outputs = o.clone();
            }
            self.event(ev);
        }
        self.batch = false;
        self.update();
    }

    /// Run the core's outputs in order, then update properties and the scene.
    pub fn process(&mut self, out: Vec<Output>) {
        for o in out {
            match o {
                Output::Reply { token, result } => {
                    let Some((msg, mut rec)) = self.pending.remove(&token) else {
                        continue;
                    };
                    match &result {
                        Ok(ReplyValue::RequestId(id)) => rec["id"] = serde_json::json!(id),
                        Err(e) => rec["error"] = serde_json::json!(e.name),
                        _ => {}
                    }
                    self.trace(rec);
                    let h = msg.header();
                    match result {
                        Ok(ReplyValue::Unit) => dbus::reply(&self.conn, &h, &()),
                        Ok(ReplyValue::RequestId(id)) => dbus::reply(&self.conn, &h, &(id,)),
                        Ok(ReplyValue::Characters(v)) => {
                            let v: Vec<(String, String, String)> = v
                                .iter()
                                .map(|(a, b, c)| (dbus::safe(a), dbus::safe(b), dbus::safe(c)))
                                .collect();
                            dbus::reply(&self.conn, &h, &(v,))
                        }
                        Err(e) => dbus::reply_error(&self.conn, &h, &e),
                    }
                }
                Output::Signal { target, signal } => {
                    self.trace(serde_json::json!({"type": "signal",
                        "member": dbus::signal_member(&signal),
                        "args": dbus::signal_args(&signal), "dest": target}));
                    dbus::emit(&self.conn, target.as_deref(), &signal);
                }
                Output::SoundStart { sound } => self.start_sound(&sound),
                Output::SpeechStart {
                    serial,
                    text,
                    voice,
                } => {
                    self.trace(serde_json::json!({"type": "speech_start", "serial": serial,
                        "text": text, "voice": {"language": voice.language,
                        "gender": voice.gender, "pitch": voice.pitch,
                        "words_per_minute": voice.words_per_minute}}));
                    let job = crate::speech::Job {
                        serial,
                        text,
                        voice,
                    };
                    if self.speech.as_ref().is_some_and(|(s, _)| s.say(job)) {
                        self.speech_pending = Some(serial);
                    } else {
                        let e = self.speech_failed(serial);
                        self.deferred.push(e);
                    }
                }
                Output::SpeechStop => {
                    self.trace(serde_json::json!({"type": "speech_stop"}));
                    self.speech_pending = None;
                    if let Some((s, a)) = &mut self.speech {
                        s.cancel();
                        a.stop();
                    }
                }
                Output::SoundStop => {
                    self.trace(serde_json::json!({"type": "sound_stop"}));
                    if let Some(a) = &mut self.audio {
                        a.stop();
                    }
                }
                Output::PersistState(s) => {
                    let st = State {
                        character: Some(s.character).filter(|c| !c.is_empty()),
                        left: Some(s.left),
                        top: Some(s.top),
                        visible: Some(s.visible),
                        chosen: Some(s.chosen),
                        install_hint_shown: self.install_hint_shown,
                        placeholder_hint_shown: self.placeholder_hint_shown,
                        scale: Some(s.scale),
                        scale_chosen: Some(s.scale_chosen),
                        speech: s.speech,
                        smooth: s.smooth,
                    };
                    if let Err(e) = st.save(&self.state_path) {
                        log::warn!("writing {}: {e}", self.state_path.display());
                    }
                }
                Output::OpenConfig => open_options(),
                Output::Quit => {
                    log::debug!("exit: quit requested");
                    self.quit = true;
                }
            }
        }
        if !self.batch {
            self.update();
        }
        for ev in std::mem::take(&mut self.deferred) {
            self.event(ev);
        }
    }

    /// Sounds are logged with their decoded duration (T-4); a failure is reported to
    /// the core so completion does not wait for it (R-ANIM-8).
    fn start_sound(&mut self, sound: &str) {
        let id = self.core.properties().character;
        let pcm = self
            .lib
            .borrow()
            .get(&id)
            .and_then(|c| c.sound(sound).cloned());
        let dur = pcm.as_ref().map(|p| p.duration_ms());
        self.trace(serde_json::json!({"type": "sound_start", "sound": sound, "duration_ms": dur}));
        let decoded = pcm.is_some();
        let device = match (&mut self.audio, pcm) {
            (Some(a), Some(p)) => Some(a.play(&p)),
            _ => None,
        };
        let ok = sound_played(device, self.silent, decoded);
        if !ok {
            log::warn!("sound {sound} could not be played");
            self.deferred.push(Event::SoundFailed);
        }
    }

    /// B-TTS-2: the engine's answer. The audio starts with the timeline; an utterance the
    /// core stopped in the meantime stays silent.
    pub fn speech_answer(&mut self, a: crate::speech::Answer) {
        match a {
            Ok(u) if self.speech_pending == Some(u.serial) => {
                self.speech_pending = None;
                log::debug!(
                    "speech {}: {} ms of audio, {} marks",
                    u.serial,
                    u.pcm.duration_ms(),
                    u.marks.len()
                );
                let played = self.speech.as_mut().is_some_and(|(_, a)| a.play(&u.pcm));
                let e = if played {
                    Event::Speech {
                        serial: u.serial,
                        marks: u.marks,
                    }
                } else {
                    self.speech_failed(u.serial)
                };
                self.event(e);
            }
            Err(serial) if self.speech_pending == Some(serial) => {
                self.speech_pending = None;
                let e = self.speech_failed(serial);
                self.event(e);
            }
            _ => {}
        }
    }

    fn speech_failed(&mut self, serial: u64) -> Event {
        self.trace(serde_json::json!({"type": "speech_failed", "serial": serial}));
        Event::SpeechFailed { serial }
    }

    /// Use a tray item that registered after the start, with the current scene's menu.
    pub fn set_tray(&mut self, t: crate::tray::Tray) {
        self.tray = Some(t);
        self.last_scene = None;
        self.update();
    }

    /// PropertiesChanged and the scene, after every batch of outputs.
    fn update(&mut self) {
        let p = self.core.properties();
        if let Some(old) = &self.last_props
            && old != &p
        {
            dbus::emit_props_changed(
                &self.conn,
                dbus::AGENT_PATH,
                dbus::AGENT_IFACE,
                &dbus::agent_props_map(old),
                &dbus::agent_props_map(&p),
            );
            dbus::emit_props_changed(
                &self.conn,
                dbus::CHAR_PATH,
                dbus::CHAR_IFACE,
                &dbus::char_props_map(old),
                &dbus::char_props_map(&p),
            );
        }
        self.last_props = Some(p);
        let dir = self.lib.borrow().theme.clone();
        if dir != self.theme_dir {
            self.theme = load_theme(dir.as_deref());
            self.theme_dir = dir;
            // Redraw the balloons with the new theme.
            self.last_scene = None;
        }
        let scene = self.core.scene();
        if self.last_scene.as_ref() == Some(&scene) {
            return;
        }
        if let Some(t) = &mut self.tray {
            let icon = scene.tray.icon_character.as_ref().and_then(|id| {
                let lib = self.lib.borrow();
                let i = lib
                    .get(id)?
                    .icon
                    .as_ref()
                    .filter(|i| i.width > 0 && i.height > 0)?;
                Some(crate::tray::sni_icon(i.width, i.height, &i.data))
            });
            t.update(&scene.tray, icon);
        }
        let r = match present::moved(self.last_scene.as_ref(), &scene, &self.rendered) {
            Some(r) => r,
            None => present::render(&scene, &self.lib.borrow(), &self.fonts, self.theme.as_ref()),
        };
        for q in present::requests(&self.rendered, &r, &scene.outputs, self.menu_serial) {
            self.trace(q);
        }
        if r != self.rendered {
            self.backend.present(&r, &scene);
            self.dump(&scene);
        }
        self.rendered = r;
        self.last_scene = Some(scene);
    }

    fn dump(&mut self, scene: &Scene) {
        let Some(dir) = self.dump_frames.clone() else {
            return;
        };
        self.dump_seq += 1;
        for o in &scene.outputs {
            let k = bentwire_render::scene::buffer_scale(o.scale);
            let pic = present::character_picture(scene, &self.lib.borrow(), k);
            let img = bentwire_render::scene::compose_output(
                scene,
                o,
                pic.as_ref(),
                &self.fonts,
                self.theme.as_ref(),
            );
            let p = dir.join(format!(
                "{:06}-t{:08}-out{}.png",
                self.dump_seq,
                self.clock.now(),
                o.id
            ));
            if let Err(e) = bentwire_render::scene::write_png(&p, &img) {
                log::warn!("dump {}: {e}", p.display());
            }
        }
    }

    /// Time until the next core deadline (real clock only) or bridge restart (always real
    /// time, B-ADDON-5).
    pub fn timeout(&self) -> Option<Duration> {
        let core = match self.clock {
            Clock::Real(_) => self
                .core
                .next_deadline()
                .map(|d| Duration::from_millis(d.saturating_sub(self.clock.now()))),
            Clock::Fake(_) => None,
        };
        let bridge = self
            .bridges
            .next_restart()
            .map(|t| t.saturating_duration_since(Instant::now()));
        let backend = self
            .backend
            .deadline()
            .map(|t| t.saturating_duration_since(Instant::now()));
        core.into_iter().chain(bridge).chain(backend).min()
    }

    /// Run due timers on the real clock.
    pub fn tick(&mut self) {
        if let Clock::Real(_) = self.clock {
            let now = self.clock.now();
            if self.core.next_deadline().is_some_and(|d| d <= now) {
                let out = self.core.tick(now);
                self.process(out);
            }
        }
    }

    /// SIGHUP and Agent1.Reload: reload config, rediscover characters (B-CFG-1) and add-ons
    /// (B-ADDON-3).
    pub fn reload(&mut self) {
        match config::Config::load(&config::config_path()) {
            Ok(c) => {
                self.config_paths = c.character_paths.clone();
                self.event(Event::Config(c.to_core()));
            }
            Err(e) => log::warn!("config not reloaded: {e}"),
        }
        let roots = discovery::roots(&self.roots_cli, &self.config_paths);
        self.lib.borrow_mut().roots = roots;
        self.lib.borrow_mut().scan();
        let catalog = self.lib.borrow().catalog();
        self.event(Event::Catalog(catalog));
        self.bridges.reconcile(crate::addons::enabled(
            &config::addons_dir(),
            &config::addons_file(),
        ));
    }
}

/// A-THEME-1: the balloon theme in `dir`, if any loads.
pub fn load_theme(dir: Option<&std::path::Path>) -> Option<Theme> {
    let dir = dir?;
    // The theme loader rejects hostile files; a panic it missed still only drops the theme.
    std::panic::catch_unwind(|| Theme::load(dir))
        .unwrap_or_else(|_| Err(bentwire_render::theme::ThemeError("loader panicked".into())))
        .map_err(|e| log::warn!("balloon theme {}: {}", dir.display(), e.0))
        .ok()
}

fn call_method(c: &api::Call) -> &'static str {
    use api::Call::*;
    match c {
        ListCharacters => "ListCharacters",
        Select(_) => "Select",
        Quit => "Quit",
        Show { .. } => "Show",
        Hide { .. } => "Hide",
        Play(_) => "Play",
        Speak(_) => "Speak",
        SpeakWith { .. } => "SpeakWith",
        Ask(_) => "Ask",
        MoveTo { .. } => "MoveTo",
        GestureAt { .. } => "GestureAt",
        Stop(_) => "Stop",
        StopAll(_) => "StopAll",
        SetIdleOn(_) => "SetIdleOn",
        SetScale(_) => "SetScale",
        SetSpeech(_) => "SetSpeech",
        SetSmooth(_) => "SetSmooth",
    }
}

/// Call arguments for the trace (A-DESK-4); Ask is recorded with its text and heading.
fn call_args(c: &api::Call) -> serde_json::Value {
    use api::Call::*;
    use serde_json::json;
    match c {
        Select(s) | Play(s) | Speak(s) => json!([s]),
        Show { fast } | Hide { fast } => json!([fast]),
        Ask(a) => json!([{"heading": a.heading, "text": a.text}]),
        MoveTo { x, y, speed } => json!([x, y, speed]),
        GestureAt { x, y } => json!([x, y]),
        Stop(id) => json!([id]),
        StopAll(t) => json!([t]),
        SetIdleOn(b) => json!([b]),
        SetScale(n) => json!([n]),
        SetSpeech(b) | SetSmooth(b) => json!([b]),
        SpeakWith { text, speech } => json!([text, {"speech": speech}]),
        ListCharacters | Quit => json!([]),
    }
}

/// R-ANIM-8: does a started sound count as playing? `device` is the audio device's
/// result, None without a device. Without a device only an intentionally silent daemon
/// (headless, `--no-audio`) keeps the sound's timing; a missing device is a failure.
fn sound_played(device: Option<bool>, silent: bool, decoded: bool) -> bool {
    decoded && device.unwrap_or(silent)
}
/// `Test1.Key` names: `Escape`, `Enter` (`Return`), `Tab`, `space`, `Up`, `Down`, `Left`,
/// `Right`, or one character; `Alt+`, `Ctrl+` and `Shift+` prefixes set modifiers.
pub fn parse_key(s: &str) -> Option<(Key, u32)> {
    let mut mods = 0;
    let mut rest = s;
    'prefix: loop {
        for (p, m) in [("shift+", 1), ("ctrl+", 2), ("alt+", 4)] {
            if rest.len() > p.len()
                && rest
                    .get(..p.len())
                    .is_some_and(|x| x.eq_ignore_ascii_case(p))
            {
                mods |= m;
                rest = &rest[p.len()..];
                continue 'prefix;
            }
        }
        break;
    }
    let key = match rest.to_ascii_lowercase().as_str() {
        "escape" | "esc" => Key::Escape,
        "enter" | "return" => Key::Enter,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        _ => {
            let mut it = rest.chars();
            let c = it.next()?;
            if it.next().is_some() {
                return None;
            }
            Key::Char(c)
        }
    };
    Some((key, mods))
}

/// B-MENU-3: write a default config if none exists, then xdg-open it.
fn open_options() {
    let p = config::config_path();
    if !p.exists() {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Err(e) = std::fs::write(&p, config::DEFAULT_CONFIG_TEXT) {
            log::warn!("writing {}: {e}", p.display());
        }
    }
    let mut cmd = std::process::Command::new("xdg-open");
    crate::addons::unblock_signals(&mut cmd);
    if let Err(e) = cmd.arg(&p).spawn() {
        log::warn!("xdg-open {}: {e}", p.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r_anim_8_sound_failed_without_device() {
        assert!(sound_played(Some(true), false, true));
        assert!(!sound_played(Some(false), false, true));
        // Audio device failed to open: SoundFailed.
        assert!(!sound_played(None, false, true));
        // Headless or --no-audio: the sound keeps its timing.
        assert!(sound_played(None, true, true));
        // Not decodable: always failed.
        assert!(!sound_played(None, true, false));
    }

    #[test]
    fn t_4_key_names() {
        assert_eq!(parse_key("Escape"), Some((Key::Escape, 0)));
        assert_eq!(parse_key("Return"), Some((Key::Enter, 0)));
        assert_eq!(parse_key("Alt+n"), Some((Key::Char('n'), 4)));
        assert_eq!(parse_key("ä"), Some((Key::Char('ä'), 0)));
        assert_eq!(parse_key("Alt+ä"), Some((Key::Char('ä'), 4)));
        assert_eq!(parse_key("äää+x"), None);
        assert_eq!(parse_key("+"), Some((Key::Char('+'), 0)));
        assert_eq!(parse_key("bogus"), None);
    }
}
