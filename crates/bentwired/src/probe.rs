//! `bentwired --probe` (B-DOC-1): what the daemon would find on this machine, as one JSON
//! object on stdout, for `bentwire doctor`. It uses the daemon's own code paths (Wayland
//! connect, audio backend order, espeak-ng load, search roots) but shows nothing, plays
//! nothing and takes no bus name. Paths are printed as they are; the CLI shortens them.

use crate::{audio, config, discovery, speech, wayland};
use serde_json::{Value, json};
use std::path::PathBuf;

pub fn run(cli_roots: &[PathBuf]) -> Value {
    let mut wl = wayland::Wayland::probe();
    if let Some(pid) = wl["compositor_pid"].as_i64() {
        wl["compositor"] = compositor(pid as i32);
    }
    let speech = match speech::load() {
        Ok(_) => json!({"ok": true}),
        Err(e) => json!({"ok": false, "error": e}),
    };
    let cfg_path = config::config_path();
    let (cfg, cfg_error) = match config::Config::load(&cfg_path) {
        Ok(c) => (c, None),
        Err(e) => (config::Config::default(), Some(e)),
    };
    let state_path = config::state_path();
    let state = config::State::load(&state_path);
    let roots = discovery::roots(cli_roots, &cfg.character_paths);
    let mut cache = discovery::Cache::new();
    let entries = discovery::discover_cached(&roots, &mut cache);
    let roots_json: Vec<Value> = roots
        .iter()
        .map(|r| {
            json!({
                "path": r,
                "exists": r.exists(),
                "characters": entries.iter().filter(|e| e.path.starts_with(r)).count(),
            })
        })
        .collect();
    let has = |id: &Option<String>| {
        id.as_ref()
            .map(|i| entries.iter().any(|e| &e.id == i))
            .unwrap_or(false)
    };
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "env": {
            "XDG_SESSION_TYPE": std::env::var("XDG_SESSION_TYPE").ok(),
            "XDG_CURRENT_DESKTOP": std::env::var("XDG_CURRENT_DESKTOP").ok(),
            "WAYLAND_DISPLAY": std::env::var("WAYLAND_DISPLAY").ok(),
            "DISPLAY": std::env::var("DISPLAY").ok(),
            "FLATPAK_ID": std::env::var("FLATPAK_ID").ok(),
        },
        "wayland": wl,
        "audio": audio::probe(),
        "speech": speech,
        "config": {
            "path": cfg_path,
            "exists": cfg_path.exists(),
            "error": cfg_error,
            "character": cfg.character,
            "character_found": has(&cfg.character),
            "speech": cfg.speech,
            "sound_effects": cfg.sound_effects,
        },
        "state": {
            "path": state_path,
            "exists": state_path.exists(),
            "character": state.character,
            "character_found": has(&state.character),
            "visible": state.visible,
        },
        "roots": roots_json,
        "characters": entries.len(),
        "builtin": config::BUILTIN.iter().filter(|b| entries.iter().any(|e| e.id == **b)).count(),
        "theme": discovery::find_theme(&roots).is_some(),
        "cache": config::sheet_cache_dir(),
    })
}

/// The compositor's process name and, for the compositors whose version flag is known
/// to only print, its version line.
fn compositor(pid: i32) -> Value {
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .map(|s| s.trim().to_string())
        .ok();
    let flag = match comm.as_deref() {
        Some("sway" | "kwin_wayland" | "Hyprland" | "niri" | "wayfire" | "weston") => {
            Some("--version")
        }
        Some("labwc") => Some("-v"),
        Some("river") => Some("-version"),
        _ => None,
    };
    let version = flag.and_then(|f| {
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
        let mut cmd = std::process::Command::new("timeout");
        cmd.arg("2").arg(exe).arg(f);
        crate::addons::unblock_signals(&mut cmd);
        let o = cmd.stderr(std::process::Stdio::null()).output().ok()?;
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(str::to_string)
    });
    json!({"name": comm, "version": version})
}
