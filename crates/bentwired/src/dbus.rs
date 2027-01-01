//! D-Bus layer (spec 5.1 to 5.4, T-4 Test1). Method calls are dispatched by hand, not
//! through zbus's object server, so that the daemon controls the order of replies and
//! signals (B-Q-1) and can address signals to one unique name (B-Q-2).

use bentwire_core::api::{
    AskButtons as Buttons, AskSpec, Call as CoreCall, MethodError as CallError, Properties, Signal,
    errors,
};
use std::collections::HashMap;
use zbus::Connection;
use zbus::message::{Header, Message, Type};
use zbus::{OwnedVariant, Variant};

pub const BUS_NAME: &str = "org.bentwire.Agent";
pub const AGENT_PATH: &str = "/org/bentwire/Agent";
pub const CHAR_PATH: &str = "/org/bentwire/Character";
pub const TEST_PATH: &str = "/org/bentwire/Test";
pub const AGENT_IFACE: &str = "org.bentwire.Agent1";
pub const CHAR_IFACE: &str = "org.bentwire.Character1";
pub const TEST_IFACE: &str = "org.bentwire.Test1";
const PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";

#[derive(Debug, Clone, PartialEq)]
pub enum TestCall {
    Advance(u32),
    Pointer(String, u32, i32, i32),
    Key(String),
    SetDraws(Vec<u32>),
    AddOutput(String),
    RemoveOutput(u32),
    Snapshot,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    Core(CoreCall),
    Test(TestCall),
    Get(String, String),
    GetAll(String),
    Introspect(String),
    /// Agent1.Reload: what SIGHUP does (B-ADDON-3).
    Reload,
    Ping,
    GetMachineId,
}

pub fn err(name: &str, message: impl Into<String>) -> CallError {
    CallError {
        name: name.into(),
        message: message.into(),
    }
}

fn invalid(msg: impl Into<String>) -> CallError {
    err(errors::INVALID_ARGS, msg)
}

fn body<T>(msg: &Message) -> Result<T, CallError>
where
    T: for<'d> serde::Deserialize<'d> + zbus::Type,
{
    msg.body()
        .deserialize::<T>()
        .map_err(|e| invalid(format!("wrong arguments: {e}")))
}

/// Parse a method call. `test` enables `org.bentwire.Test1` (headless or
/// `--test-interface`), `test_full` the headless-only members.
pub fn parse(msg: &Message, test: bool, test_full: bool) -> Option<Result<Call, CallError>> {
    let h = msg.header();
    if h.message_type() != Type::MethodCall {
        return None;
    }
    let path = h.path().map(|p| p.as_str().to_string()).unwrap_or_default();
    let iface = h
        .interface()
        .map(|i| i.as_str().to_string())
        .unwrap_or_default();
    let member = h
        .member()
        .map(|m| m.as_str().to_string())
        .unwrap_or_default();
    let unknown_method = || {
        Err(err(
            "org.freedesktop.DBus.Error.UnknownMethod",
            format!("no method {iface}.{member} on {path}"),
        ))
    };
    let known_path = matches!(
        path.as_str(),
        AGENT_PATH | CHAR_PATH | "/" | "/org" | "/org/bentwire"
    ) || (test && path == TEST_PATH);
    if !known_path {
        return Some(Err(err(
            "org.freedesktop.DBus.Error.UnknownObject",
            format!("no object {path}"),
        )));
    }
    let r = (|| -> Result<Call, CallError> {
        Ok(match (iface.as_str(), member.as_str()) {
            ("org.freedesktop.DBus.Introspectable", "Introspect") => Call::Introspect(path.clone()),
            ("org.freedesktop.DBus.Peer", "Ping") => Call::Ping,
            ("org.freedesktop.DBus.Peer", "GetMachineId") => Call::GetMachineId,
            (PROPS_IFACE, "Get") => {
                let (i, n): (String, String) = body(msg)?;
                Call::Get(i, n)
            }
            (PROPS_IFACE, "GetAll") => {
                let (i,): (String,) = body(msg)?;
                Call::GetAll(i)
            }
            (PROPS_IFACE, "Set") => {
                let (i, n, v): (String, String, OwnedVariant) = body(msg)?;
                match (path.as_str(), i.as_str(), n.as_str()) {
                    (CHAR_PATH, CHAR_IFACE, "IdleOn") => {
                        let b =
                            bool::try_from(&*v).map_err(|_| invalid("IdleOn takes a boolean"))?;
                        Call::Core(CoreCall::SetIdleOn(b))
                    }
                    (AGENT_PATH, AGENT_IFACE, "Scale") => {
                        let s = u32::try_from(&*v)
                            .map_err(|_| invalid("Scale takes an unsigned integer (u)"))?;
                        Call::Core(CoreCall::SetScale(s))
                    }
                    (AGENT_PATH, AGENT_IFACE, "Speech") => {
                        let b =
                            bool::try_from(&*v).map_err(|_| invalid("Speech takes a boolean"))?;
                        Call::Core(CoreCall::SetSpeech(b))
                    }
                    (AGENT_PATH, AGENT_IFACE, "Smooth") => {
                        let b =
                            bool::try_from(&*v).map_err(|_| invalid("Smooth takes a boolean"))?;
                        Call::Core(CoreCall::SetSmooth(b))
                    }
                    _ => {
                        let x = introspect(&path, false, false);
                        let known = x.contains(&format!("<interface name=\"{i}\">"))
                            && x.contains(&format!("<property name=\"{n}\" "));
                        return Err(if known {
                            err(
                                "org.freedesktop.DBus.Error.PropertyReadOnly",
                                format!("{i}.{n} is read-only"),
                            )
                        } else {
                            err(
                                "org.freedesktop.DBus.Error.UnknownProperty",
                                format!("no property {i}.{n}"),
                            )
                        });
                    }
                }
            }
            (AGENT_IFACE, m) if path == AGENT_PATH => match m {
                "ListCharacters" => Call::Core(CoreCall::ListCharacters),
                "Select" => Call::Core(CoreCall::Select(body::<(String,)>(msg)?.0)),
                "Quit" => Call::Core(CoreCall::Quit),
                "Reload" => Call::Reload,
                _ => return unknown_method(),
            },
            (CHAR_IFACE, m) if path == CHAR_PATH => Call::Core(match m {
                "Show" => CoreCall::Show {
                    fast: body::<(bool,)>(msg)?.0,
                },
                "Hide" => CoreCall::Hide {
                    fast: body::<(bool,)>(msg)?.0,
                },
                "Play" => CoreCall::Play(body::<(String,)>(msg)?.0),
                "Speak" => CoreCall::Speak(body::<(String,)>(msg)?.0),
                "SpeakWith" => {
                    let (text, o): (String, HashMap<String, OwnedVariant>) = body(msg)?;
                    parse_speak_with(text, &o)?
                }
                "Ask" => CoreCall::Ask(parse_ask(
                    &body::<(HashMap<String, OwnedVariant>,)>(msg)?.0,
                )?),
                "MoveTo" => {
                    let (x, y, s): (i32, i32, u32) = body(msg)?;
                    CoreCall::MoveTo { x, y, speed: s }
                }
                "GestureAt" => {
                    let (x, y): (i32, i32) = body(msg)?;
                    CoreCall::GestureAt { x, y }
                }
                "Stop" => CoreCall::Stop(body::<(u32,)>(msg)?.0),
                "StopAll" => {
                    let t = body::<(Vec<String>,)>(msg)?.0;
                    if let Some(bad) = t
                        .iter()
                        .find(|t| !["play", "move", "speak", "ask"].contains(&t.as_str()))
                    {
                        return Err(invalid(format!("unknown request type {bad:?} (B-Q-5)")));
                    }
                    CoreCall::StopAll(t)
                }
                _ => return unknown_method(),
            }),
            (TEST_IFACE, m) if test && path == TEST_PATH => Call::Test(match m {
                "Pointer" => {
                    let (k, b, x, y): (String, u32, i32, i32) = body(msg)?;
                    if !["press", "release", "motion", "leave"].contains(&k.as_str()) {
                        return Err(invalid(format!("unknown pointer kind {k:?}")));
                    }
                    TestCall::Pointer(k, b, x, y)
                }
                "Key" => TestCall::Key(body::<(String,)>(msg)?.0),
                "Snapshot" => TestCall::Snapshot,
                "Advance" if test_full => TestCall::Advance(body::<(u32,)>(msg)?.0),
                "SetDraws" if test_full => TestCall::SetDraws(body::<(Vec<u32>,)>(msg)?.0),
                "AddOutput" if test_full => TestCall::AddOutput(body::<(String,)>(msg)?.0),
                "RemoveOutput" if test_full => TestCall::RemoveOutput(body::<(u32,)>(msg)?.0),
                _ => return unknown_method(),
            }),
            _ => return unknown_method(),
        })
    })();
    Some(r)
}

fn get_str(v: &Variant, key: &str) -> Result<String, CallError> {
    String::try_from(v.try_clone().map_err(|_| invalid(key.to_string()))?)
        .map_err(|_| invalid(format!("Ask key {key:?} must be a string")))
}

fn get_strs(v: &Variant, key: &str) -> Result<Vec<String>, CallError> {
    let v = v.try_clone().map_err(|_| invalid(key.to_string()))?;
    <Vec<String>>::try_from(v)
        .map_err(|_| invalid(format!("Ask key {key:?} must be a string array")))
}

/// B-ASK-1 keys and types. Unknown keys are InvalidArgs (bentwire decision, spec 3.14).
pub fn parse_ask(m: &HashMap<String, OwnedVariant>) -> Result<AskSpec, CallError> {
    let mut a = AskSpec::default();
    for (k, v) in m {
        // Unwrap a nested variant (`v` inside `v`) as some clients send it.
        let v: &Variant = match &**v {
            Variant::Variant(inner) => inner,
            other => other,
        };
        match k.as_str() {
            "heading" => a.heading = Some(get_str(v, k)?),
            "text" => a.text = Some(get_str(v, k)?),
            "icon" => a.icon = Some(get_str(v, k)?),
            "label_type" => a.label_type = Some(get_str(v, k)?),
            "mode" => a.mode = Some(get_str(v, k)?),
            "animation" => a.animation = Some(get_str(v, k)?),
            "labels" => a.labels = Some(get_strs(v, k)?),
            "checkboxes" => a.checkboxes = Some(get_strs(v, k)?),
            "buttons" => {
                a.buttons = Some(match v {
                    Variant::Str(_) => Buttons::Set(get_str(v, k)?),
                    _ => Buttons::Custom(get_strs(v, k)?),
                })
            }
            other => return Err(invalid(format!("unknown Ask key {other:?}"))),
        }
    }
    Ok(a)
}

/// `SpeakWith` options (B-TTS-1): `speech` (b). Unknown keys are InvalidArgs, as for Ask.
pub fn parse_speak_with(
    text: String,
    m: &HashMap<String, OwnedVariant>,
) -> Result<CoreCall, CallError> {
    let mut speech = None;
    for (k, v) in m {
        let v: &Variant = match &**v {
            Variant::Variant(inner) => inner,
            other => other,
        };
        match k.as_str() {
            "speech" => {
                speech = Some(
                    bool::try_from(v)
                        .map_err(|_| invalid("SpeakWith key \"speech\" must be a boolean"))?,
                )
            }
            other => return Err(invalid(format!("unknown SpeakWith key {other:?}"))),
        }
    }
    Ok(CoreCall::SpeakWith { text, speech })
}

pub fn reply_error(conn: &Connection, h: &Header<'_>, e: &CallError) {
    if let Err(err) = zbus::block_on(conn.reply_error(h, e.name.as_str(), &safe(&e.message))) {
        log::warn!("D-Bus error reply failed: {err}");
    }
}

pub fn reply<B: serde::Serialize + zbus::DynamicType>(conn: &Connection, h: &Header<'_>, b: &B) {
    if let Err(err) = zbus::block_on(conn.reply(h, b)) {
        log::warn!("D-Bus reply failed: {err}");
    }
}

pub fn signal_member(s: &Signal) -> &'static str {
    match s {
        Signal::RequestStart { .. } => "RequestStart",
        Signal::RequestComplete { .. } => "RequestComplete",
        Signal::AskComplete { .. } => "AskComplete",
        Signal::Bookmark { .. } => "Bookmark",
        Signal::Click { .. } => "Click",
        Signal::DblClick { .. } => "DblClick",
        Signal::DragStart { .. } => "DragStart",
        Signal::DragComplete { .. } => "DragComplete",
        Signal::Move { .. } => "Move",
        Signal::Shown { .. } => "Shown",
        Signal::Hidden { .. } => "Hidden",
        Signal::IdleStart => "IdleStart",
        Signal::IdleComplete => "IdleComplete",
        Signal::BalloonShown => "BalloonShown",
        Signal::BalloonHidden => "BalloonHidden",
    }
}

pub fn signal_args(s: &Signal) -> serde_json::Value {
    use serde_json::json;
    match s {
        Signal::RequestStart { id } => json!([id]),
        Signal::RequestComplete { id, status, reason } => json!([id, status, reason]),
        Signal::AskComplete {
            id,
            result,
            checked,
        } => json!([id, result, checked]),
        Signal::Bookmark { n } => json!([n]),
        Signal::Click {
            button,
            modifiers,
            x,
            y,
            from_tray,
        }
        | Signal::DblClick {
            button,
            modifiers,
            x,
            y,
            from_tray,
        } => {
            json!([button, modifiers, x, y, from_tray])
        }
        Signal::DragStart {
            button,
            modifiers,
            x,
            y,
        }
        | Signal::DragComplete {
            button,
            modifiers,
            x,
            y,
        } => json!([button, modifiers, x, y]),
        Signal::Move { x, y, cause } => json!([x, y, cause]),
        Signal::Shown { cause } | Signal::Hidden { cause } => json!([cause]),
        _ => json!([]),
    }
}

/// In a Flatpak sandbox the D-Bus proxy drops signals sent to a unique name, so the
/// unicast signals go out as broadcasts there (docs/flatpak.md).
/// `BENTWIRE_BROADCAST_SIGNALS` does the same outside a sandbox (tests).
static SANDBOXED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
    std::path::Path::new("/.flatpak-info").exists()
        || std::env::var_os("BENTWIRE_BROADCAST_SIGNALS").is_some()
});

pub fn emit(conn: &Connection, dest: Option<&str>, s: &Signal) {
    let dest = dest.filter(|_| !*SANDBOXED);
    let m = signal_member(s);
    let r = zbus::block_on(async {
        match s {
            Signal::RequestStart { id } => {
                conn.emit_signal(dest, CHAR_PATH, CHAR_IFACE, m, &(id,))
                    .await
            }
            Signal::RequestComplete { id, status, reason } => {
                conn.emit_signal(dest, CHAR_PATH, CHAR_IFACE, m, &(id, status, reason))
                    .await
            }
            Signal::AskComplete {
                id,
                result,
                checked,
            } => {
                conn.emit_signal(dest, CHAR_PATH, CHAR_IFACE, m, &(id, result, checked))
                    .await
            }
            Signal::Bookmark { n } => {
                conn.emit_signal(dest, CHAR_PATH, CHAR_IFACE, m, &(n,))
                    .await
            }
            Signal::Click {
                button,
                modifiers,
                x,
                y,
                from_tray,
            }
            | Signal::DblClick {
                button,
                modifiers,
                x,
                y,
                from_tray,
            } => {
                conn.emit_signal(
                    dest,
                    CHAR_PATH,
                    CHAR_IFACE,
                    m,
                    &(button, modifiers, x, y, from_tray),
                )
                .await
            }
            Signal::DragStart {
                button,
                modifiers,
                x,
                y,
            }
            | Signal::DragComplete {
                button,
                modifiers,
                x,
                y,
            } => {
                conn.emit_signal(dest, CHAR_PATH, CHAR_IFACE, m, &(button, modifiers, x, y))
                    .await
            }
            Signal::Move { x, y, cause } => {
                conn.emit_signal(dest, CHAR_PATH, CHAR_IFACE, m, &(x, y, cause))
                    .await
            }
            Signal::Shown { cause } | Signal::Hidden { cause } => {
                conn.emit_signal(dest, CHAR_PATH, CHAR_IFACE, m, &(cause,))
                    .await
            }
            _ => conn.emit_signal(dest, CHAR_PATH, CHAR_IFACE, m, &()).await,
        }
    });
    if let Err(err) = r {
        log::warn!("emitting {m} failed: {err}");
    }
}

/// D-Bus strings must not contain U+0000; the bus disconnects a sender that sends one.
/// Character data can (a Bob actor's description does), so every string that comes from
/// a character goes through this before it is sent.
pub fn safe(s: &str) -> String {
    s.replace('\0', "")
}

pub fn char_props_map(p: &Properties) -> HashMap<&'static str, Variant<'static>> {
    let mut m = HashMap::new();
    m.insert("Id", Variant::from(safe(&p.character)));
    m.insert("Name", Variant::from(safe(&p.name)));
    m.insert("Description", Variant::from(safe(&p.description)));
    m.insert("Visible", Variant::from(p.visible));
    m.insert("Left", Variant::from(p.left));
    m.insert("Top", Variant::from(p.top));
    m.insert("Width", Variant::from(p.width));
    m.insert("Height", Variant::from(p.height));
    m.insert("IdleOn", Variant::from(p.idle_on));
    m.insert("MoveCause", Variant::from(p.move_cause));
    m.insert("VisibilityCause", Variant::from(p.visibility_cause));
    m.insert("BalloonEnabled", Variant::from(p.balloon_enabled));
    m.insert(
        "AnimationNames",
        Variant::from(
            p.animation_names
                .iter()
                .map(|n| safe(n))
                .collect::<Vec<_>>(),
        ),
    );
    m
}

pub fn agent_props_map(p: &Properties) -> HashMap<&'static str, Variant<'static>> {
    let mut m = HashMap::new();
    m.insert("Character", Variant::from(safe(&p.character)));
    m.insert("Scale", Variant::from(p.scale));
    m.insert("Speech", Variant::from(p.speech));
    m.insert("Smooth", Variant::from(p.smooth));
    m.insert(
        "Version",
        Variant::from(env!("CARGO_PKG_VERSION").to_string()),
    );
    m
}

/// PropertiesChanged for the keys whose values differ.
pub fn emit_props_changed(
    conn: &Connection,
    path: &str,
    iface: &str,
    old: &HashMap<&'static str, Variant<'static>>,
    new: &HashMap<&'static str, Variant<'static>>,
) {
    let changed: HashMap<&str, &Variant> = new
        .iter()
        .filter(|(k, v)| old.get(*k) != Some(*v))
        .map(|(k, v)| (*k, v))
        .collect();
    if changed.is_empty() {
        return;
    }
    let invalidated: Vec<&str> = Vec::new();
    if let Err(e) = zbus::block_on(conn.emit_signal(
        None::<&str>,
        path,
        PROPS_IFACE,
        "PropertiesChanged",
        &(iface, changed, invalidated),
    )) {
        log::warn!("PropertiesChanged failed: {e}");
    }
}

pub fn introspect(path: &str, test: bool, test_full: bool) -> String {
    let std_ifaces = r#"<interface name="org.freedesktop.DBus.Introspectable"><method name="Introspect"><arg type="s" direction="out"/></method></interface>
<interface name="org.freedesktop.DBus.Peer"><method name="Ping"/><method name="GetMachineId"><arg type="s" direction="out"/></method></interface>
<interface name="org.freedesktop.DBus.Properties"><method name="Get"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method><method name="GetAll"><arg type="s" direction="in"/><arg type="a{sv}" direction="out"/></method><method name="Set"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="in"/></method><signal name="PropertiesChanged"><arg type="s"/><arg type="a{sv}"/><arg type="as"/></signal></interface>"#;
    let body = match path {
        AGENT_PATH => r#"<interface name="org.bentwire.Agent1">
<method name="ListCharacters"><arg name="characters" type="a(sss)" direction="out"/></method>
<method name="Select"><arg name="id" type="s" direction="in"/></method>
<method name="Quit"/>
<method name="Reload"/>
<property name="Character" type="s" access="read"/>
<property name="Version" type="s" access="read"/>
<property name="Scale" type="u" access="readwrite"/>
<property name="Speech" type="b" access="readwrite"/>
<property name="Smooth" type="b" access="readwrite"/>
<property name="DragMode" type="s" access="read"><annotation name="org.freedesktop.DBus.Property.EmitsChangedSignal" value="false"/></property>
<property name="BalloonTheme" type="s" access="read"><annotation name="org.freedesktop.DBus.Property.EmitsChangedSignal" value="false"/></property>
</interface>"#
            .to_string(),
        CHAR_PATH => {
            let mut s = String::from(r#"<interface name="org.bentwire.Character1">"#);
            // Argument names as in spec 5.3 and 5.4.
            for (name, ins, names) in [
                ("Show", "b", "fast"),
                ("Hide", "b", "fast"),
                ("Play", "s", "name"),
                ("Speak", "s", "text"),
                ("Ask", "a{sv}", "spec"),
                ("MoveTo", "iiu", "x y speed_ms"),
                ("GestureAt", "ii", "x y"),
            ] {
                s += &format!("<method name=\"{name}\">");
                for (c, a) in sig_parts(ins).into_iter().zip(names.split(' ')) {
                    s += &format!("<arg name=\"{a}\" type=\"{c}\" direction=\"in\"/>");
                }
                s += "<arg name=\"id\" type=\"u\" direction=\"out\"/></method>";
                if name == "Speak" {
                    s += r#"<method name="SpeakWith"><arg name="text" type="s" direction="in"/><arg name="options" type="a{sv}" direction="in"/><arg name="id" type="u" direction="out"/></method>"#;
                }
            }
            s += r#"<method name="Stop"><arg name="id" type="u" direction="in"/></method><method name="StopAll"><arg name="types" type="as" direction="in"/></method>"#;
            for (n, t, names) in [
                ("RequestStart", "u", "id"),
                ("RequestComplete", "uus", "id status reason"),
                ("AskComplete", "uiab", "id result checked"),
                ("Bookmark", "i", "n"),
                ("Click", "uuiib", "button modifiers x y from_tray"),
                ("DblClick", "uuiib", "button modifiers x y from_tray"),
                ("DragStart", "uuii", "button modifiers x y"),
                ("DragComplete", "uuii", "button modifiers x y"),
                ("Move", "iiu", "x y cause"),
                ("Shown", "u", "cause"),
                ("Hidden", "u", "cause"),
                ("IdleStart", "", ""),
                ("IdleComplete", "", ""),
                ("BalloonShown", "", ""),
                ("BalloonHidden", "", ""),
            ] {
                s += &format!("<signal name=\"{n}\">");
                for (c, a) in sig_parts(t).into_iter().zip(names.split(' ')) {
                    s += &format!("<arg name=\"{a}\" type=\"{c}\"/>");
                }
                s += "</signal>";
            }
            for (n, t) in [
                ("Id", "s"),
                ("Name", "s"),
                ("Description", "s"),
                ("Visible", "b"),
                ("Left", "i"),
                ("Top", "i"),
                ("Width", "u"),
                ("Height", "u"),
                ("MoveCause", "u"),
                ("VisibilityCause", "u"),
                ("BalloonEnabled", "b"),
                ("AnimationNames", "as"),
            ] {
                s += &format!("<property name=\"{n}\" type=\"{t}\" access=\"read\"/>");
            }
            s += r#"<property name="IdleOn" type="b" access="readwrite"/></interface>"#;
            s
        }
        TEST_PATH if test => {
            let mut s = String::from(
                r#"<interface name="org.bentwire.Test1"><method name="Pointer"><arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="i" direction="in"/><arg type="i" direction="in"/></method><method name="Key"><arg type="s" direction="in"/></method><method name="Snapshot"><arg type="s" direction="out"/></method>"#,
            );
            if test_full {
                s += r#"<method name="Advance"><arg type="u" direction="in"/></method><method name="SetDraws"><arg type="au" direction="in"/></method><method name="AddOutput"><arg type="s" direction="in"/><arg type="u" direction="out"/></method><method name="RemoveOutput"><arg type="u" direction="in"/></method>"#;
            }
            s + "</interface>"
        }
        _ => String::new(),
    };
    let children = match path {
        "/" => "<node name=\"org\"/>".to_string(),
        "/org" => "<node name=\"bentwire\"/>".to_string(),
        "/org/bentwire" => {
            let mut c = "<node name=\"Agent\"/><node name=\"Character\"/>".to_string();
            if test {
                c += "<node name=\"Test\"/>";
            }
            c
        }
        _ => String::new(),
    };
    format!(
        "<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\" \
         \"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">\n<node>\n{std_ifaces}\n{body}\n{children}</node>\n"
    )
}

/// Split a signature into complete types (only the shapes used above).
fn sig_parts(s: &str) -> Vec<&str> {
    let mut v = Vec::new();
    let mut i = 0;
    let b = s.as_bytes();
    while i < b.len() {
        let start = i;
        while b[i] == b'a' {
            i += 1;
        }
        if b[i] == b'{' {
            while b[i] != b'}' {
                i += 1;
            }
        }
        i += 1;
        v.push(&s[start..i]);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `bentwire --wait` recognises the headless fake clock by this element (spec 5.5).
    #[test]
    fn test1_advance_only_headless() {
        let adv = r#"<method name="Advance">"#;
        assert!(introspect(TEST_PATH, true, true).contains(adv));
        assert!(!introspect(TEST_PATH, true, false).contains(adv));
    }

    #[test]
    fn spec_5_2_strings_without_nul() {
        assert_eq!(safe("a\0b\0"), "ab");
        assert_eq!(safe("ok"), "ok");
    }

    #[test]
    fn sig_parts_split() {
        assert_eq!(sig_parts("a{sv}"), ["a{sv}"]);
        assert_eq!(sig_parts("uiab"), ["u", "i", "ab"]);
        assert_eq!(sig_parts(""), Vec::<&str>::new());
    }

    #[test]
    fn b_ask_1_parse_types() {
        let mut m: HashMap<String, OwnedVariant> = HashMap::new();
        m.insert(
            "text".into(),
            OwnedVariant::try_from(Variant::from("hi")).unwrap(),
        );
        m.insert(
            "buttons".into(),
            OwnedVariant::try_from(Variant::from("yes-no")).unwrap(),
        );
        m.insert(
            "labels".into(),
            OwnedVariant::try_from(Variant::from(vec!["a".to_string()])).unwrap(),
        );
        let a = parse_ask(&m).unwrap();
        assert_eq!(a.text.as_deref(), Some("hi"));
        assert_eq!(a.buttons, Some(Buttons::Set("yes-no".into())));
        assert_eq!(a.labels, Some(vec!["a".to_string()]));
        m.insert(
            "buttons".into(),
            OwnedVariant::try_from(Variant::from(vec!["X".to_string(), "Y".to_string()])).unwrap(),
        );
        assert_eq!(
            parse_ask(&m).unwrap().buttons,
            Some(Buttons::Custom(vec!["X".into(), "Y".into()]))
        );
        m.insert("heading".into(), OwnedVariant::from(3u32));
        assert_eq!(parse_ask(&m).unwrap_err().name, errors::INVALID_ARGS);
        m.remove("heading");
        m.insert("bogus".into(), OwnedVariant::from(3u32));
        assert_eq!(parse_ask(&m).unwrap_err().name, errors::INVALID_ARGS);
    }

    #[test]
    fn b_tts_1_speak_with_options() {
        let mut m: HashMap<String, OwnedVariant> = HashMap::new();
        let call = |m: &HashMap<String, OwnedVariant>| parse_speak_with("hi".into(), m);
        assert_eq!(
            call(&m).unwrap(),
            CoreCall::SpeakWith {
                text: "hi".into(),
                speech: None
            }
        );
        m.insert("speech".into(), OwnedVariant::from(true));
        assert_eq!(
            call(&m).unwrap(),
            CoreCall::SpeakWith {
                text: "hi".into(),
                speech: Some(true)
            }
        );
        m.insert("speech".into(), OwnedVariant::from(1u32));
        assert_eq!(call(&m).unwrap_err().name, errors::INVALID_ARGS);
        m.remove("speech");
        m.insert("voice".into(), OwnedVariant::from(true));
        assert_eq!(call(&m).unwrap_err().name, errors::INVALID_ARGS);
    }
}
