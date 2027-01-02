//! Config file (B-CFG-1, A-PACK-1 `character_paths`) and state file (B-CFG-2).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub character: Option<String>,
    pub language: String,
    pub sound_effects: bool,
    pub balloon: bool,
    pub balloon_font: String,
    pub speaking_speed: f64,
    pub idle: bool,
    pub double_click_ms: u32,
    pub character_paths: Vec<PathBuf>,
    /// B-SCALE-1 size factor, 1 to 4.
    pub scale: u32,
    /// B-TTS-1 speech output.
    pub speech: bool,
    /// B-SMOOTH-1 smooth edges.
    pub smooth: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            character: None,
            language: "auto".into(),
            sound_effects: true,
            balloon: true,
            balloon_font: String::new(),
            speaking_speed: 1.0,
            idle: true,
            double_click_ms: 500,
            character_paths: Vec::new(),
            scale: 1,
            speech: false,
            smooth: false,
        }
    }
}

/// Written by "Options..." when no config file exists (B-MENU-3).
pub const DEFAULT_CONFIG_TEXT: &str = "\
# bentwire configuration (all keys optional). Send SIGHUP to bentwired to reload.
# character = \"clippit\"
# language = \"auto\"        # auto, de, en
# sound_effects = true
# balloon = true
# balloon_font = \"\"        # empty: each character's own font
# speaking_speed = 1.0      # 0.5 to 1.5
# idle = true
# double_click_ms = 500
# character_paths = []      # extra search roots (A-PACK-1)
# scale = 1                 # character size: 1, 2, 3 or 4 (the Size menu wins once used)
# speech = false            # speak with espeak-ng (the tray item wins once used)
# smooth = false            # smooth edges of vector characters (the tray item wins once used)
";

impl Config {
    /// Missing file gives the defaults; a broken file is an error (the caller logs it
    /// and keeps the previous config).
    pub fn load(path: &Path) -> Result<Config, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let mut c: Config =
                    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
                c.speaking_speed = if c.speaking_speed.is_nan() {
                    1.0
                } else {
                    c.speaking_speed.clamp(0.5, 1.5)
                };
                Ok(c)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn to_core(&self) -> bentwire_core::api::Config {
        use bentwire_core::api::LanguageSetting;
        bentwire_core::api::Config {
            character: self.character.clone(),
            language: match self.language.as_str() {
                "de" => LanguageSetting::De,
                "en" => LanguageSetting::En,
                _ => LanguageSetting::Auto,
            },
            sound_effects: self.sound_effects,
            balloon: self.balloon,
            balloon_font: self.balloon_font.clone(),
            speaking_speed: self.speaking_speed,
            idle: self.idle,
            double_click_ms: self.double_click_ms,
            scale: self.scale,
            speech: self.speech,
            smooth: self.smooth,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct State {
    pub character: Option<String>,
    pub left: Option<i32>,
    pub top: Option<i32>,
    pub visible: Option<bool>,
    /// The user chose `character` (B-CHAR-4); absent in files of 0.1.1, see [`State::chosen`].
    pub chosen: Option<bool>,
    /// B-CHAR-6: the install hint was shown.
    pub install_hint_shown: bool,
    /// A copied `bentwire-placeholder` was reported as removable.
    pub placeholder_hint_shown: bool,
    /// B-SCALE-1: the size factor of `left`/`top` (absent: 1) and whether the user chose it.
    pub scale: Option<u32>,
    pub scale_chosen: Option<bool>,
    /// B-TTS-1: speech output as the user set it; absent until then.
    pub speech: Option<bool>,
    /// B-SMOOTH-1: smooth edges as the user set them; absent until then.
    pub smooth: Option<bool>,
}

/// The characters of the builtin pack (A-CHAR-1, B-CHAR-6).
pub const BUILTIN: [&str; 14] = [
    "wire",
    "wire-retro",
    "quack",
    "quack-retro",
    "hermit",
    "hermit-retro",
    "cron",
    "cron-retro",
    "blink",
    "blink-retro",
    "greybeard",
    "greybeard-retro",
    "floppy",
    "floppy-retro",
];
/// The builtin character up to 0.3, which a 0.1.1 state file names (B-CFG-2 upgrade rule).
pub const PLACEHOLDER: &str = "bentwire-placeholder";

impl State {
    /// B-CFG-2 upgrade rule: a file without `chosen` (0.1.1) counts as chosen unless its
    /// character is absent or the placeholder.
    pub fn chosen(&self) -> bool {
        self.chosen
            .unwrap_or_else(|| self.character.as_deref().is_some_and(|c| c != PLACEHOLDER))
    }

    pub fn load(path: &Path) -> State {
        let st: State = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default();
        st.upgraded()
    }

    /// B-CFG-2 upgrade rule: the placeholder (up to 0.3) is now `wire`; a file without
    /// `chosen` keeps counting as not chosen.
    fn upgraded(mut self) -> State {
        if self.character.as_deref() == Some(PLACEHOLDER) {
            self.chosen = Some(self.chosen());
            self.character = Some(BUILTIN[0].into());
        }
        self
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, toml::to_string(self).expect("state serializes"))?;
        std::fs::rename(tmp, path)
    }
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if Path::new(&v).is_absolute() => PathBuf::from(v),
        _ => home().join(fallback),
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/".into())
}

pub fn config_path() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("bentwire/config.toml")
}

pub fn state_path() -> PathBuf {
    xdg("XDG_STATE_HOME", ".local/state").join("bentwire/state.toml")
}

/// The sheet cache (B-CHAR-7), beside other users of `$XDG_CACHE_HOME/bentwire`.
pub fn sheet_cache_dir() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache").join("bentwire/sheets")
}

/// The discovery cache (B-CHAR-1).
pub fn discovery_cache_file() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache").join("bentwire/discovery.json")
}

/// Installed add-ons (B-ADDON-2).
pub fn addons_dir() -> PathBuf {
    data_home().join("bentwire/addons")
}

/// The list of enabled add-ons (B-ADDON-3).
pub fn addons_file() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("bentwire/addons.toml")
}

pub fn data_home() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share")
}

pub fn data_dirs() -> Vec<PathBuf> {
    dirs_list(&std::env::var("XDG_DATA_DIRS").unwrap_or_default())
}

/// The entries of a `$XDG_DATA_DIRS` value; empty gives the default.
fn dirs_list(v: &str) -> Vec<PathBuf> {
    let v = if v.is_empty() {
        "/usr/local/share:/usr/share"
    } else {
        v
    };
    // XDG base directory spec: relative entries are invalid and ignored.
    v.split(':')
        .filter(|s| s.starts_with('/'))
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// B-CFG-2: config.toml and state.toml as every earlier version with its own set of keys
    /// wrote them (tests/fixtures/upgrade, never edited) load with their meaning unchanged.
    #[test]
    fn b_cfg_2_files_of_earlier_versions_load() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/upgrade");
        for v in ["0.1.0", "0.1.2", "0.3.0", "0.5.0"] {
            // Each default text names the keys of its version with their default values,
            // and `character = "clippit"` as an example.
            let c = Config::load(&dir.join(format!("config-{v}.toml")))
                .unwrap_or_else(|e| panic!("config of {v}: {e}"));
            let want = Config {
                character: Some("clippit".into()),
                ..Config::default()
            };
            assert_eq!(c, want, "config of {v}");
            let s = State::load(&dir.join(format!("state-{v}.toml")));
            // The versions in the list compare correctly as strings.
            let since = |first: &str| v >= first;
            let want = State {
                character: Some("merlin".into()),
                left: Some(100),
                top: Some(200),
                visible: Some(true),
                chosen: since("0.1.2").then_some(true),
                install_hint_shown: since("0.1.2"),
                placeholder_hint_shown: since("0.5.0"),
                scale: since("0.1.2").then_some(2),
                scale_chosen: since("0.1.2").then_some(true),
                speech: since("0.3.0").then_some(true),
                smooth: since("0.5.0").then_some(true),
            };
            assert_eq!(s, want, "state of {v}");
            assert!(s.chosen(), "state of {v}");
        }
    }

    #[test]
    fn data_dirs_take_absolute_entries() {
        assert_eq!(
            dirs_list("rel:/a::b/c:/d"),
            [PathBuf::from("/a"), PathBuf::from("/d")]
        );
        assert_eq!(
            dirs_list(""),
            [
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share")
            ]
        );
    }

    #[test]
    fn b_cfg_1_defaults_and_parse() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c, Config::default());
        let c: Config =
            toml::from_str("character = \"x\"\nspeaking_speed = 9.0\ndouble_click_ms = 300")
                .unwrap();
        assert_eq!(c.character.as_deref(), Some("x"));
        assert_eq!(c.double_click_ms, 300);
        let dir = tempdir();
        let p = dir.join("config.toml");
        std::fs::write(&p, "speaking_speed = 9.0").unwrap();
        assert_eq!(Config::load(&p).unwrap().speaking_speed, 1.5);
        assert_eq!(
            Config::load(&dir.join("missing")).unwrap(),
            Config::default()
        );
        std::fs::write(&p, "speaking_speed = nan").unwrap();
        assert_eq!(Config::load(&p).unwrap().speaking_speed, 1.0);
        std::fs::write(&p, "nonsense = [").unwrap();
        assert!(Config::load(&p).is_err());
        let d: Config = toml::from_str(DEFAULT_CONFIG_TEXT).unwrap();
        assert_eq!(d, Config::default());
    }

    #[test]
    fn b_cfg_2_state_round_trip() {
        let dir = tempdir();
        let p = dir.join("sub/state.toml");
        let s = State {
            character: Some("a".into()),
            left: Some(-5),
            top: Some(7),
            visible: Some(true),
            chosen: Some(false),
            install_hint_shown: true,
            placeholder_hint_shown: true,
            scale: Some(3),
            scale_chosen: Some(true),
            speech: Some(true),
            smooth: Some(false),
        };
        s.save(&p).unwrap();
        assert_eq!(State::load(&p), s);
        assert!(!s.chosen());
    }

    #[test]
    fn b_scale_1_config_and_state_keys() {
        let c: Config = toml::from_str("scale = 3").unwrap();
        assert_eq!((c.scale, c.to_core().scale), (3, 3));
        assert_eq!(Config::default().to_core().scale, 1);
        // State files of 0.1.x have no factor: 1, not chosen.
        let st: State = toml::from_str("character = \"a\"\nleft = 1").unwrap();
        assert_eq!((st.scale, st.scale_chosen), (None, None));
    }

    #[test]
    fn b_tts_1_config_and_state_keys() {
        assert!(!Config::default().to_core().speech);
        let c: Config = toml::from_str("speech = true").unwrap();
        assert!(c.to_core().speech);
        // Not set by the user: not written, so older state files stay as they were.
        let st = State {
            character: Some("a".into()),
            ..Default::default()
        };
        assert!(!toml::to_string(&st).unwrap().contains("speech"));
        let st: State = toml::from_str("speech = false").unwrap();
        assert_eq!(st.speech, Some(false));
    }

    #[test]
    fn b_smooth_1_config_and_state_keys() {
        assert!(!Config::default().to_core().smooth);
        let c: Config = toml::from_str("smooth = true").unwrap();
        assert!(c.to_core().smooth);
        // Not set by the user: not written, so older state files stay as they were.
        let st = State {
            character: Some("a".into()),
            ..Default::default()
        };
        assert!(!toml::to_string(&st).unwrap().contains("smooth"));
        let st: State = toml::from_str("smooth = true").unwrap();
        assert_eq!(st.smooth, Some(true));
    }

    #[test]
    fn b_cfg_2_b_char_4_chosen_upgrade_from_0_1_1() {
        let st = |t: &str| -> State { toml::from_str(t).unwrap() };
        // 0.1.1 wrote character, left, top and visible only.
        assert!(st("character = \"merlin\"\nleft = 1\ntop = 2\nvisible = true").chosen());
        assert!(!st("character = \"bentwire-placeholder\"\nleft = 1").chosen());
        assert!(!st("").chosen());
        assert!(!st("character = \"merlin\"\nchosen = false").chosen());
        assert!(st("character = \"bentwire-placeholder\"\nchosen = true").chosen());
        assert!(!st("").install_hint_shown);
        // The placeholder becomes wire, chosen as before.
        let up = |t: &str| st(t).upgraded();
        let a = up("character = \"bentwire-placeholder\"\nleft = 1");
        assert_eq!((a.character.as_deref(), a.chosen()), (Some("wire"), false));
        let b = up("character = \"bentwire-placeholder\"\nchosen = true");
        assert_eq!((b.character.as_deref(), b.chosen()), (Some("wire"), true));
        let c = up("character = \"merlin\"");
        assert_eq!((c.character.as_deref(), c.chosen), (Some("merlin"), None));
    }

    pub(crate) fn tempdir() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "bentwired-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
