//! `bentwired --probe` (B-DOC-1) without a compositor: it reports the Wayland error and
//! still lists paths, roots and characters, and takes no bus name.

use std::process::Command;

#[test]
fn b_doc_1_probe_without_compositor() {
    let t = std::env::temp_dir().join(format!("bw-probe-{}", std::process::id()));
    let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/characters");
    std::fs::create_dir_all(&t).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_bentwired"))
        .args(["--probe", "--characters", fixtures])
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("PULSE_SERVER")
        .env("XDG_RUNTIME_DIR", &t)
        .env("XDG_CONFIG_HOME", t.join("cfg"))
        .env("XDG_STATE_HOME", t.join("state"))
        .env("XDG_DATA_HOME", t.join("data"))
        .env("XDG_DATA_DIRS", t.join("none"))
        .env("XDG_CACHE_HOME", t.join("cache"))
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(j["version"], env!("CARGO_PKG_VERSION"));
    assert!(
        j["wayland"]["error"]
            .as_str()
            .unwrap()
            .starts_with("Wayland:")
    );
    assert!(j["wayland"].get("globals").is_none());
    assert_eq!(j["roots"][0]["path"], fixtures);
    assert!(j["characters"].as_u64().unwrap() > 0);
    assert_eq!(j["roots"][0]["characters"], j["characters"]);
    assert_eq!(j["config"]["exists"], false);
    assert!(j["config"]["error"].is_null());
    // No pulse or pipewire socket in the empty runtime dir: only ALSA is tried.
    assert_eq!(j["audio"].as_array().unwrap().len(), 1);
    assert_eq!(j["audio"][0]["backend"], "alsa");
    // Nothing was written.
    assert!(!t.join("cache").exists() && !t.join("state").exists());
    std::fs::remove_dir_all(&t).unwrap();
}
