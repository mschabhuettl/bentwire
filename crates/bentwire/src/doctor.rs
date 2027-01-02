//! `bentwire doctor` (spec B-DOC-1): whether this machine can run bentwire well. The
//! daemon's view (Wayland globals and outputs, audio, speech, paths) comes from
//! `bentwired --probe`; the session bus parts (daemon, tray host, activation) are asked
//! here. Every line is ok, warning or problem, with one sentence on what to do for the
//! latter two. Home paths become `~`; user and host names are replaced.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use zbus::Connection;
use zbus::OwnedVariant;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Ok,
    Warning,
    Problem,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Level::Ok => "ok",
            Level::Warning => "warning",
            Level::Problem => "problem",
        }
    }
}

#[derive(Debug)]
pub struct Check {
    pub id: String,
    pub level: Level,
    pub summary: String,
    pub hint: Option<String>,
}

fn check(id: &str, level: Level, summary: impl Into<String>, hint: Option<&str>) -> Check {
    Check {
        id: id.into(),
        level,
        summary: summary.into(),
        hint: hint.map(str::to_string),
    }
}

/// What the session bus says, gathered by `bus_info`.
#[derive(Default, Debug)]
pub struct Bus {
    pub error: Option<String>,
    /// The daemon's name has an owner.
    pub running: bool,
    pub activatable: bool,
    /// Agent1 and Character1 properties of the running daemon.
    pub daemon: HashMap<String, String>,
    pub watcher: bool,
    pub host: bool,
    /// The daemon's item is registered with the watcher.
    pub item: bool,
    /// How many characters the running daemon lists (ListCharacters).
    pub characters: Option<usize>,
    /// This CLI runs inside the Flatpak sandbox.
    pub flatpak: bool,
}

/// Required globals besides layer-shell (B-WL-2).
const REQUIRED: [&str; 5] = [
    "wl_compositor",
    "wl_subcompositor",
    "wl_shm",
    "wl_seat",
    "xdg_wm_base",
];

/// Optional globals bentwired uses, and what is missing without them.
const USED: [(&str, &str, &str, &str); 4] = [
    (
        "viewporter",
        "wp_viewporter",
        "fractional scale",
        "Characters on a fractionally scaled output are drawn at the next integer scale and look larger; a compositor update may add wp_viewporter.",
    ),
    (
        "xdg-output",
        "zxdg_output_manager_v1",
        "logical output sizes",
        "Fractional scales cannot be told apart from integer ones; a compositor update may add xdg-output.",
    ),
    (
        "relative-pointer",
        "zwp_relative_pointer_manager_v1",
        "smooth drags",
        "Drags use absolute motion, which can lag at output edges; nothing to do unless dragging misbehaves.",
    ),
    (
        "wl-output",
        "wl_output",
        "outputs",
        "Without outputs the character has nowhere to appear; check the compositor's display setup.",
    ),
];

/// Globals reported, never a warning: one bentwired does not use yet, and the cursor shape
/// (B-WL-10), which is cosmetic.
const WANTED: [(&str, &str, &str, &str); 2] = [
    (
        "fractional-scale",
        "wp_fractional_scale_manager_v1",
        "exact fractional scale",
        "not used yet",
    ),
    (
        "cursor-shape",
        "wp_cursor_shape_manager_v1",
        "cursor shape",
        "the arrow over the character",
    ),
];

pub fn checks(
    cli_version: &str,
    probe: Option<&Value>,
    probe_error: &str,
    bus: &Bus,
) -> Vec<Check> {
    use Level::*;
    let mut v = Vec::new();
    let Some(p) = probe else {
        v.push(check(
            "version",
            Problem,
            format!("bentwire {cli_version}; bentwired not found ({probe_error})"),
            Some("Install bentwired next to bentwire or on PATH (the packages install both)."),
        ));
        bus_checks(&mut v, cli_version, bus);
        return v;
    };
    let dv = p["version"].as_str().unwrap_or("?");
    v.push(if dv == cli_version {
        check(
            "version",
            Ok,
            format!("bentwire {cli_version}, bentwired {dv}"),
            None,
        )
    } else {
        check(
            "version",
            Warning,
            format!("bentwire {cli_version}, bentwired {dv}"),
            Some("Install both from the same release so the CLI and the daemon match."),
        )
    });

    let env = &p["env"];
    let s = |k: &str| env[k].as_str().unwrap_or("").to_string();
    let wl = &p["wayland"];
    let comp = match (
        wl["compositor"]["name"].as_str(),
        wl["compositor"]["version"].as_str(),
    ) {
        (Some(n), Some(ver)) => format!("{n} ({ver})"),
        (Some(n), None) => n.to_string(),
        _ => "unknown".into(),
    };
    let desk = if s("XDG_CURRENT_DESKTOP").is_empty() {
        String::new()
    } else {
        format!(", desktop {}", s("XDG_CURRENT_DESKTOP"))
    };
    let st = if s("XDG_SESSION_TYPE").is_empty() {
        "session type unset".to_string()
    } else {
        format!("{} session", s("XDG_SESSION_TYPE"))
    };
    if let Some(e) = wl["error"].as_str() {
        let hint = if s("WAYLAND_DISPLAY").is_empty() {
            "Run this inside a Wayland session (WAYLAND_DISPLAY is not set); bentwire does not support X11."
        } else {
            "Check that WAYLAND_DISPLAY names the running compositor's socket."
        };
        v.push(check(
            "session",
            Problem,
            format!("{st}{desk}; {e}"),
            Some(hint),
        ));
    } else {
        v.push(check(
            "session",
            Ok,
            format!("{st}{desk}, compositor {comp}"),
            None,
        ));
        let globals: HashMap<&str, u64> = wl["globals"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|g| Some((g["interface"].as_str()?, g["version"].as_u64()?)))
            .collect();
        v.push(match globals.get("zwlr_layer_shell_v1") {
            Some(&ver) if ver >= 4 => check("layer-shell", Ok, format!("zwlr_layer_shell_v1 version {ver}"), None),
            Some(&ver) => check(
                "layer-shell",
                Problem,
                format!("zwlr_layer_shell_v1 version {ver}, bentwired needs 4 or later"),
                Some("Update the compositor (KDE Plasma 6, sway 1.8, Hyprland and others offer version 4)."),
            ),
            None => check(
                "layer-shell",
                Problem,
                "no zwlr_layer_shell_v1",
                Some(if s("FLATPAK_ID").is_empty() {
                    "Use a compositor with wlr-layer-shell, such as KDE Plasma, sway or Hyprland; GNOME has none."
                } else {
                    "This compositor hides layer-shell from Flatpak apps (sway does); install the package instead."
                }),
            ),
        });
        let missing: Vec<&str> = REQUIRED
            .iter()
            .copied()
            .filter(|g| !globals.contains_key(g))
            .collect();
        if !missing.is_empty() {
            v.push(check(
                "globals",
                Problem,
                format!("missing {}", missing.join(", ")),
                Some("bentwired cannot run on this compositor; please report it with this output."),
            ));
        }
        for (id, g, what, hint) in USED {
            v.push(match globals.get(g) {
                Some(ver) => check(id, Ok, format!("{what}: {g} version {ver}"), None),
                None => check(id, Warning, format!("{what}: no {g}"), Some(hint)),
            });
        }
        for (id, g, what, note) in WANTED {
            v.push(match globals.get(g) {
                Some(ver) => check(
                    id,
                    Ok,
                    format!("{what}: {g} version {ver} offered ({note})"),
                    None,
                ),
                None => check(id, Ok, format!("{what}: no {g} ({note})"), None),
            });
        }
        if let Some(e) = wl["connect_error"].as_str() {
            v.push(check(
                "wayland",
                Problem,
                format!("bentwired cannot start here: {e}"),
                Some("Fix the problems above; bentwired exits at start with this message."),
            ));
        }
        for (i, o) in wl["outputs"].as_array().into_iter().flatten().enumerate() {
            let name = o["name"].as_str().unwrap_or("?");
            let mode = match o["mode"].as_array() {
                Some(m) if m.len() == 2 => format!("{}x{}", m[0], m[1]),
                _ => "?".into(),
            };
            let scale = o["scale"].as_f64().unwrap_or(1.0);
            let frac = scale.fract() != 0.0;
            // The scale is derived from the logical size (1280 / 853 = 1.5006): two decimals.
            let shown = (scale * 100.0).round() / 100.0;
            let mut sum = format!(
                "{name}: {mode} at {},{}, scale {shown}, logical {}x{}{}",
                o["x"],
                o["y"],
                o["w"],
                o["h"],
                if i == 0 {
                    ", new characters appear here"
                } else {
                    ""
                }
            );
            if o["transform"].as_str().is_some_and(|t| t != "Normal") {
                sum += &format!(", {}", o["transform"].as_str().unwrap_or(""));
            }
            v.push(if frac && !globals.contains_key("wp_viewporter") {
                check("output", Warning, sum, Some("Without wp_viewporter this fractional scale is drawn at the next integer scale."))
            } else {
                check("output", Ok, sum, None)
            });
        }
    }

    // Sound and speech (B-SND, A-DESK-7, B-TTS-6).
    let audio: Vec<&Value> = p["audio"].as_array().into_iter().flatten().collect();
    match audio.iter().find(|a| a["ok"] == true) {
        Some(a) => {
            let skipped: Vec<String> = audio
                .iter()
                .take_while(|b| b["ok"] != true)
                .map(|b| format!("{} ({})", b["backend"].as_str().unwrap_or("?"), b["error"].as_str().unwrap_or("")))
                .collect();
            let mut sum = format!("{} at {}", a["backend"].as_str().unwrap_or("?"), a["target"].as_str().unwrap_or("?"));
            if !skipped.is_empty() {
                sum += &format!("; before it failed: {}", skipped.join(", "));
            }
            v.push(check("sound", Ok, sum, None));
        }
        None => v.push(check(
            "sound",
            Warning,
            format!(
                "no backend works ({})",
                audio
                    .iter()
                    .map(|b| format!("{}: {}", b["backend"].as_str().unwrap_or("?"), b["error"].as_str().unwrap_or("")))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            Some("Start PipeWire or PulseAudio (or install their client libraries); the character stays silent otherwise."),
        )),
    }
    if p["speech"]["ok"] == true {
        v.push(check("speech", Ok, "espeak-ng loads", None));
    } else {
        v.push(check(
            "speech",
            Warning,
            p["speech"]["error"].as_str().unwrap_or("espeak-ng does not load"),
            Some("Install espeak-ng (package espeak-ng) for speech output; everything else works without it."),
        ));
    }

    // Config and characters (B-CFG-1, A-PACK-1).
    let cfg = &p["config"];
    let cfg_path = cfg["path"].as_str().unwrap_or("?");
    if let Some(e) = cfg["error"].as_str() {
        v.push(check(
            "config",
            Problem,
            format!("config {cfg_path}: {e}"),
            Some("Fix the file or move it away; bentwired uses defaults while it cannot be read."),
        ));
    } else if cfg["exists"] == true {
        v.push(check("config", Ok, format!("config {cfg_path}"), None));
    } else {
        v.push(check(
            "config",
            Ok,
            format!("config {cfg_path} (not created, defaults)"),
            None,
        ));
    }
    if let Some(c) = cfg["character"].as_str()
        && cfg["character_found"] != true
    {
        v.push(check(
            "config-character",
            Warning,
            format!("config character {c:?} is not installed"),
            Some("Install it or change `character` in the config; the default is used."),
        ));
    }
    let n = p["characters"].as_u64().unwrap_or(0);
    let roots: Vec<String> = p["roots"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["exists"] == true)
        .map(|r| {
            format!(
                "{} ({})",
                r["path"].as_str().unwrap_or("?"),
                r["characters"]
            )
        })
        .collect();
    let where_ = if roots.is_empty() {
        "no search root exists".to_string()
    } else {
        roots.join(", ")
    };
    if let Some(n) = bus.characters.filter(|_| bus.running) {
        // #58: the daemon's own search roots (its --characters too), not the default ones.
        v.push(if n == 0 {
            check("characters", Problem, "the running daemon lists no characters", Some("Install the builtin characters (the packages do), or copy characters/builtin to ~/.local/share/bentwire/characters/."))
        } else {
            check(
                "characters",
                Ok,
                format!("{n} characters (as the running daemon lists them)"),
                None,
            )
        });
    } else if n == 0 {
        v.push(check("characters", Problem, format!("no characters found; {where_}"), Some("Install the builtin characters (the packages do), or copy characters/builtin to ~/.local/share/bentwire/characters/.")));
    } else {
        v.push(check(
            "characters",
            Ok,
            format!("{n} characters ({} builtin) in {where_}", p["builtin"]),
            None,
        ));
    }
    let theme = match bus.daemon.get("BalloonTheme").filter(|_| bus.running) {
        Some(d) if d.is_empty() => {
            "no Office balloon theme in the running daemon (the own look-alike is drawn)".into()
        }
        Some(d) => format!("Office balloon theme {d} (running daemon)"),
        None if p["theme"] == true => "Office balloon theme found".into(),
        None => "no Office balloon theme (the own look-alike is drawn)".to_string(),
    };
    v.push(check("theme", Ok, theme, None));
    let state = &p["state"];
    v.push(check(
        "state",
        Ok,
        format!(
            "state {}{}",
            state["path"].as_str().unwrap_or("?"),
            if state["exists"] == true {
                ""
            } else {
                " (not created yet)"
            }
        ),
        None,
    ));
    bus_checks(&mut v, cli_version, bus);
    v
}

fn bus_checks(v: &mut Vec<Check>, cli_version: &str, bus: &Bus) {
    use Level::*;
    if let Some(e) = &bus.error {
        v.push(check(
            "bus",
            Problem,
            format!("session bus: {e}"),
            Some("bentwire needs a D-Bus session bus; start the desktop session normally."),
        ));
        return;
    }
    if bus.running {
        let d = |k: &str| bus.daemon.get(k).cloned().unwrap_or_default();
        let mut sum = format!(
            "daemon {} running, character {:?}",
            d("Version"),
            d("Character")
        );
        if !d("Visible").is_empty() {
            sum += &format!(
                ", visible {} at {},{}, size {}x, speech {}",
                d("Visible"),
                d("Left"),
                d("Top"),
                d("Scale"),
                d("Speech")
            );
        }
        v.push(if d("Version") == cli_version {
            check("daemon", Ok, sum, None)
        } else {
            check("daemon", Warning, sum, Some("A daemon of another version is running; run `bentwire quit` so the next command starts the installed one."))
        });
        // B-WL-7: how the daemon reads drags here, inferred from the compositor's events.
        if !d("DragMode").is_empty() {
            v.push(check("drag", Ok, d("DragMode"), None));
        }
    } else if bus.activatable {
        v.push(check(
            "daemon",
            Ok,
            "daemon not running; D-Bus starts it on the first command",
            None,
        ));
    } else {
        v.push(check("daemon", Warning, "daemon not running and not D-Bus activatable", Some(if !bus.flatpak {
            "Start bentwired yourself or install org.bentwire.Agent.service (see docs/desktop.md)."
        } else {
            "The session bus does not see Flatpak's exported D-Bus services yet: log out and in once after installing flatpak."
        })));
    }
    v.push(match (bus.watcher, bus.host) {
        (true, true) => check(
            "tray",
            Ok,
            format!("tray host answers{}", if bus.running { if bus.item { ", bentwire's item registered" } else { ", bentwire's item not registered" } } else { "" }),
            None,
        ),
        (true, false) => check("tray", Warning, "StatusNotifierWatcher without a registered host", Some("The panel shows no tray items; add a system tray widget to the panel.")),
        (false, _) => check("tray", Warning, "no StatusNotifierWatcher on the session bus", Some("No tray icon (on GNOME install the AppIndicator extension); the right-click menu works without it.")),
    });
}

/// Ask the session bus without starting anything.
pub fn bus_info() -> Bus {
    // The connection does its work inside zbus::block_on on this thread: in each call.
    let conn = match zbus::block_on(Connection::session()) {
        Ok(c) => c,
        Err(e) => {
            return Bus {
                error: Some(e.to_string()),
                ..Bus::default()
            };
        }
    };
    let dbus = |method: &str, arg: Option<&str>| -> Option<zbus::message::Message> {
        let r = match arg {
            Some(a) => zbus::block_on(conn.call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                method,
                &(a,),
            )),
            None => zbus::block_on(conn.call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                method,
                &(),
            )),
        };
        r.ok()
    };
    let has = |name: &str| -> bool {
        dbus("NameHasOwner", Some(name))
            .and_then(|m| m.body().deserialize::<bool>().ok())
            .unwrap_or(false)
    };
    let mut b = Bus {
        running: has("org.bentwire.Agent"),
        watcher: has("org.kde.StatusNotifierWatcher"),
        ..Bus::default()
    };
    b.activatable = dbus("ListActivatableNames", None)
        .and_then(|m| m.body().deserialize::<Vec<String>>().ok())
        .is_some_and(|v| v.iter().any(|n| n == "org.bentwire.Agent"));
    let get_all = |dest: &str, path: &str, iface: &str| -> HashMap<String, OwnedVariant> {
        zbus::block_on(conn.call_method(
            Some(dest),
            path,
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &(iface,),
        ))
        .ok()
        .and_then(|m| m.body().deserialize::<HashMap<String, OwnedVariant>>().ok())
        .unwrap_or_default()
    };
    if b.watcher {
        let w = get_all(
            "org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.kde.StatusNotifierWatcher",
        );
        b.host = w
            .get("IsStatusNotifierHostRegistered")
            .and_then(|v| bool::try_from(v).ok())
            .unwrap_or(false);
        if b.running {
            // ksni registers from its own connection, so the item is matched by process.
            let pid = |name: &str| -> Option<u32> {
                dbus("GetConnectionUnixProcessID", Some(name))
                    .and_then(|m| m.body().deserialize::<u32>().ok())
            };
            let daemon = pid("org.bentwire.Agent");
            b.item = w
                .get("RegisteredStatusNotifierItems")
                .and_then(|v| Vec::<String>::try_from(v.try_clone().ok()?).ok())
                .is_some_and(|items| {
                    // An item is "service[/path]".
                    items.iter().any(|i| {
                        daemon.is_some() && pid(i.split('/').next().unwrap_or_default()) == daemon
                    })
                });
        }
    }
    if b.running {
        b.characters = zbus::block_on(conn.call_method(
            Some("org.bentwire.Agent"),
            "/org/bentwire/Agent",
            Some("org.bentwire.Agent1"),
            "ListCharacters",
            &(),
        ))
        .ok()
        .and_then(|m| m.body().deserialize::<Vec<(String, String, String)>>().ok())
        .map(|l| l.len());
        for (path, iface) in [
            ("/org/bentwire/Agent", "org.bentwire.Agent1"),
            ("/org/bentwire/Character", "org.bentwire.Character1"),
        ] {
            for (k, v) in get_all("org.bentwire.Agent", path, iface) {
                use zbus::Variant as V;
                let s = match &*v {
                    V::Str(s) => s.to_string(),
                    V::Bool(x) => x.to_string(),
                    V::I32(x) => x.to_string(),
                    V::U32(x) => x.to_string(),
                    other => other.to_string(),
                };
                b.daemon.insert(k, s);
            }
        }
    }
    b
}

/// `bentwired --probe`: next to this binary, else on PATH, else the Flatpak's.
pub fn probe() -> Result<Value, String> {
    let own = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("bentwired")))
        .filter(|p| p.is_file());
    let path_hit = std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p)
            .map(|d| d.join("bentwired"))
            .find(|p| p.is_file())
    });
    let mut cmd = match own.or(path_hit) {
        Some(p) => {
            let mut c = Command::new(p);
            c.arg("--probe");
            c
        }
        None if Command::new("flatpak")
            .args(["info", "org.bentwire.Agent"])
            .output()
            .is_ok_and(|o| o.status.success()) =>
        {
            let mut c = Command::new("flatpak");
            c.args([
                "run",
                "--command=bentwired",
                "org.bentwire.Agent",
                "--probe",
            ]);
            c
        }
        None => return Err("no bentwired next to bentwire or on PATH".into()),
    };
    let out = cmd
        .stderr(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("cannot run bentwired: {e}"))?;
    serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("bentwired --probe: {e} (older than 0.12?)"))
}

/// Replace the home directory with `~` and the user and host names with placeholders.
pub fn scrub(s: &str, home: Option<&Path>, user: Option<&str>, host: Option<&str>) -> String {
    let mut s = s.to_string();
    if let Some(h) = home.and_then(|h| h.to_str()).filter(|h| h.len() > 1) {
        let h = h.trim_end_matches('/');
        s = s.replace(&format!("{h}/"), "~/");
        s = replace_word(&s, h, "~");
    }
    for (name, placeholder) in [(user, "<user>"), (host, "<host>")] {
        if let Some(n) = name.filter(|n| n.len() >= 2) {
            s = replace_word(&s, n, placeholder);
        }
    }
    s
}

/// [`scrub`] on the string values of JSON text; keys stay as they are.
fn scrub_json(s: &str, home: Option<&Path>, user: Option<&str>, host: Option<&str>) -> String {
    fn walk(v: &mut Value, f: &dyn Fn(&str) -> String) {
        match v {
            Value::String(t) => *t = f(t),
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, f)),
            Value::Object(m) => m.values_mut().for_each(|x| walk(x, f)),
            _ => {}
        }
    }
    let Ok(mut v) = serde_json::from_str::<Value>(s) else {
        return scrub(s, home, user, host);
    };
    walk(&mut v, &|t| scrub(t, home, user, host));
    serde_json::to_string_pretty(&v).unwrap_or_default() + "\n"
}

/// Replace `word` where it is not part of a longer name (letters, digits, `-`, `_`).
fn replace_word(s: &str, word: &str, with: &str) -> String {
    let is_name = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(word) {
        let before = rest[..i].chars().next_back();
        let after = rest[i + word.len()..].chars().next();
        out += &rest[..i];
        if before.is_some_and(is_name) || after.is_some_and(is_name) {
            out += word;
        } else {
            out += with;
        }
        rest = &rest[i + word.len()..];
    }
    out + rest
}

pub fn render_text(version: &str, v: &[Check]) -> String {
    let mut s = format!("bentwire doctor {version}\n");
    for c in v {
        s += &format!("{:<8} {:<17} {}\n", c.level.name(), c.id, c.summary);
        if let Some(h) = &c.hint {
            s += &format!("{:<8} {:<17} -> {h}\n", "", "");
        }
    }
    let worst = v.iter().map(|c| c.level).max().unwrap_or(Level::Ok);
    let count = |l| v.iter().filter(|c| c.level == l).count();
    s += &format!(
        "result: {} ({} problem(s), {} warning(s))\n",
        worst.name(),
        count(Level::Problem),
        count(Level::Warning)
    );
    s
}

pub fn render_json(version: &str, v: &[Check], probe: Option<&Value>) -> String {
    let worst = v.iter().map(|c| c.level).max().unwrap_or(Level::Ok);
    let j = json!({
        "bentwire": version,
        "result": worst.name(),
        "checks": v.iter().map(|c| json!({"id": c.id, "level": c.level.name(), "summary": c.summary, "hint": c.hint})).collect::<Vec<_>>(),
        "probe": probe,
    });
    serde_json::to_string_pretty(&j).unwrap_or_default() + "\n"
}

/// The whole command: exit status 1 when a problem was found.
pub fn run(json_out: bool) -> u8 {
    let version = env!("CARGO_PKG_VERSION");
    let (probe, err) = match probe() {
        Ok(p) => (Some(p), String::new()),
        Err(e) => (None, e),
    };
    let mut bus = bus_info();
    bus.flatpak = std::env::var_os("FLATPAK_ID").is_some();
    let v = checks(version, probe.as_ref(), &err, &bus);
    let out = if json_out {
        render_json(version, &v, probe.as_ref())
    } else {
        render_text(version, &v)
    };
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let user = std::env::var("USER").ok().or_else(|| {
        home.as_ref()
            .and_then(|h| h.file_name())
            .map(|n| n.to_string_lossy().into_owned())
    });
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .map(|h| h.trim().to_string());
    let (home, user, host) = (home.as_deref(), user.as_deref(), host.as_deref());
    print!(
        "{}",
        if json_out {
            scrub_json(&out, home, user, host)
        } else {
            scrub(&out, home, user, host)
        }
    );
    u8::from(v.iter().any(|c| c.level == Level::Problem))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B-DOC-1: a user or host named like a key leaves the keys of `--json` alone.
    #[test]
    fn b_doc_1_scrub_json_values_only() {
        let text = render_json(
            "1.0",
            &[],
            Some(&json!({"result": "/home/result/x", "level": 1})),
        );
        let out = scrub_json(
            &text,
            Some(Path::new("/home/result")),
            Some("result"),
            Some("level"),
        );
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["result"], "ok");
        assert_eq!(v["probe"]["result"], "~/x");
        assert_eq!(v["probe"]["level"], 1);
    }

    #[test]
    fn b_doc_1_scrub() {
        let s = "/home/ann/.config/bentwire x /home/ann; ann@box tcp:box:4713 /home/annie bananas";
        assert_eq!(
            scrub(s, Some(Path::new("/home/ann")), Some("ann"), Some("box")),
            "~/.config/bentwire x ~; <user>@<host> tcp:<host>:4713 /home/annie bananas"
        );
    }

    fn probe_fixture() -> Value {
        json!({
            "version": "1.0.0",
            "env": {"XDG_SESSION_TYPE": "wayland", "XDG_CURRENT_DESKTOP": "KDE", "WAYLAND_DISPLAY": "wayland-0"},
            "wayland": {
                "compositor": {"name": "kwin_wayland", "version": "kwin 6.6.7"},
                "globals": [
                    {"interface": "wl_compositor", "version": 6}, {"interface": "wl_subcompositor", "version": 1},
                    {"interface": "wl_shm", "version": 2}, {"interface": "wl_seat", "version": 9},
                    {"interface": "xdg_wm_base", "version": 6}, {"interface": "zwlr_layer_shell_v1", "version": 5},
                    {"interface": "wl_output", "version": 4}, {"interface": "zxdg_output_manager_v1", "version": 3},
                    {"interface": "zwp_relative_pointer_manager_v1", "version": 1}
                ],
                "outputs": [{"name": "DP-1", "x": 0, "y": 0, "w": 2048, "h": 1152, "mode": [2560, 1440], "scale": 1.25, "transform": "Normal"}]
            },
            "audio": [{"backend": "pulse", "target": "unix:/run/user/1000/pulse/native", "ok": false, "error": "refused"},
                      {"backend": "alsa", "target": "default", "ok": true, "error": null}],
            "speech": {"ok": true},
            "config": {"path": "/home/ann/.config/bentwire/config.toml", "exists": false, "error": null, "character": "merlin", "character_found": false},
            "state": {"path": "/s", "exists": true},
            "roots": [{"path": "/usr/share/bentwire", "exists": true, "characters": 14}],
            "characters": 14, "builtin": 14, "theme": false
        })
    }

    #[test]
    fn b_doc_1_levels() {
        let bus = Bus {
            running: false,
            activatable: true,
            watcher: true,
            host: true,
            ..Bus::default()
        };
        let v = checks("1.0.0", Some(&probe_fixture()), "", &bus);
        let level = |id: &str| v.iter().find(|c| c.id == id).map(|c| c.level);
        assert_eq!(level("version"), Some(Level::Ok));
        assert_eq!(level("layer-shell"), Some(Level::Ok));
        // Fractional 1.25 without wp_viewporter: the global and the output warn.
        assert_eq!(level("viewporter"), Some(Level::Warning));
        assert_eq!(level("output"), Some(Level::Warning));
        assert_eq!(level("cursor-shape"), Some(Level::Ok));
        assert_eq!(level("sound"), Some(Level::Ok));
        assert!(
            v.iter()
                .find(|c| c.id == "sound")
                .unwrap()
                .summary
                .contains("alsa at default; before it failed: pulse (refused)")
        );
        assert_eq!(level("config-character"), Some(Level::Warning));
        assert_eq!(level("characters"), Some(Level::Ok));
        assert_eq!(level("daemon"), Some(Level::Ok));
        assert_eq!(level("tray"), Some(Level::Ok));
        // Every warning and problem says what to do.
        assert!(v.iter().all(|c| (c.level == Level::Ok) == c.hint.is_none()));
        assert!(
            render_text("1.0.0", &v).ends_with("result: warning (0 problem(s), 3 warning(s))\n")
        );
    }

    /// #58: with a daemon running, characters and theme are the daemon's (its own search
    /// roots, `--characters` included), not what the probe finds in the default roots.
    #[test]
    fn b_doc_1_characters_and_theme_of_the_running_daemon() {
        let mut p = probe_fixture();
        p["characters"] = json!(0);
        p["roots"] = json!([]);
        let mut bus = Bus {
            running: true,
            characters: Some(61),
            ..Bus::default()
        };
        bus.daemon.insert(
            "BalloonTheme".into(),
            "/p/classics/balloon-themes/office".into(),
        );
        let v = checks("1.0.0", Some(&p), "", &bus);
        let c = |id: &str| v.iter().find(|c| c.id == id).unwrap();
        assert_eq!(c("characters").level, Level::Ok);
        assert_eq!(
            c("characters").summary,
            "61 characters (as the running daemon lists them)"
        );
        assert_eq!(
            c("theme").summary,
            "Office balloon theme /p/classics/balloon-themes/office (running daemon)"
        );
        // A daemon without a theme, and one older than the property: the probe's view.
        bus.daemon.insert("BalloonTheme".into(), String::new());
        let v = checks("1.0.0", Some(&p), "", &bus);
        let theme = &v.iter().find(|c| c.id == "theme").unwrap().summary;
        assert_eq!(
            theme,
            "no Office balloon theme in the running daemon (the own look-alike is drawn)"
        );
        bus.daemon.remove("BalloonTheme");
        bus.characters = None;
        let v = checks("1.0.0", Some(&p), "", &bus);
        let c = |id: &str| v.iter().find(|c| c.id == id).unwrap();
        assert_eq!(c("characters").level, Level::Problem);
        assert_eq!(
            c("theme").summary,
            "no Office balloon theme (the own look-alike is drawn)"
        );
    }

    /// In the Flatpak, a daemon that is not activatable means the session bus does not see
    /// Flatpak's exported service files yet (flatpak installed, no new login since).
    #[test]
    fn b_doc_1_flatpak_not_activatable() {
        let mut p = probe_fixture();
        p["env"]["FLATPAK_ID"] = json!("org.bentwire.Agent");
        p["wayland"]["compositor"] = json!(null);
        let bus = Bus {
            flatpak: true,
            ..Bus::default()
        };
        let v = checks("1.0.0", Some(&p), "", &bus);
        let c = |id: &str| v.iter().find(|c| c.id == id).unwrap();
        assert!(
            c("session").summary.ends_with(", compositor unknown"),
            "{}",
            c("session").summary
        );
        let hint = c("daemon").hint.as_deref().unwrap();
        assert!(hint.contains("log out and in"), "{hint}");
        assert!(!hint.contains("org.bentwire.Agent.service"), "{hint}");
    }

    #[test]
    fn b_doc_1_problems() {
        let mut p = probe_fixture();
        p["wayland"]["globals"] = json!([{"interface": "wl_compositor", "version": 6}]);
        p["wayland"]["connect_error"] = json!("no layer shell");
        p["characters"] = json!(0);
        let v = checks(
            "1.0.0",
            Some(&p),
            "",
            &Bus {
                error: Some("no bus".into()),
                ..Bus::default()
            },
        );
        let problems: Vec<&str> = v
            .iter()
            .filter(|c| c.level == Level::Problem)
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(
            problems,
            ["layer-shell", "globals", "wayland", "characters", "bus"]
        );
        let v = checks("1.0.0", None, "not found", &Bus::default());
        assert_eq!(v[0].level, Level::Problem);
        assert_eq!(
            v.iter().find(|c| c.id == "tray").unwrap().level,
            Level::Warning
        );
    }
}
