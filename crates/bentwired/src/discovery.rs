//! Character discovery: search roots, packs and the cheap check (B-CHAR-1, A-PACK-1).
//! Display names and startup selection are the core's (B-CHAR-3, B-CHAR-4).

use bentwire_character::addon::{self, Kind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Cheap-check results by entry path, valid while the manifest file (`character.toml` or
/// the `.bwc`) keeps its modification time and size. Rescans on use (B-CHAR-1) read only
/// what changed.
pub type Cache = HashMap<PathBuf, (Option<SystemTime>, u64, Option<Entry>)>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub path: PathBuf,
    pub info: Vec<Info>,
    /// `source.format`, for the display label (A-LABEL-1).
    pub format: Option<String>,
    /// `character.display`, default the canvas (B-GAL-1).
    pub display: (u32, u32),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Info {
    pub lang: String,
    pub name: String,
    pub description: String,
    /// ExtraData (B-GAL-1).
    pub extra: String,
}

#[derive(Deserialize)]
struct CheapManifest {
    format: i64,
    family: String,
    #[serde(default)]
    character: CheapCharacter,
    /// `[source]` is free form (character-format); only a string `format` is used.
    #[serde(default)]
    source: toml::Table,
    #[serde(default)]
    office97: CheapOffice97,
}

#[derive(Deserialize, Default)]
struct CheapOffice97 {
    /// String group 40 (greeting lines) is the intro text of an Office 97 actor (B-GAL-1).
    #[serde(default)]
    strings: CheapStrings,
}

#[derive(Deserialize, Default)]
struct CheapStrings {
    #[serde(default, rename = "40")]
    greetings: Vec<String>,
}

#[derive(Deserialize, Default)]
struct CheapCharacter {
    #[serde(default)]
    info: Vec<Info>,
    canvas: Option<(u32, u32)>,
    display: Option<(u32, u32)>,
}

/// Search roots in order (A-PACK-1): `--characters`, config `character_paths`, the enabled
/// character and balloon-theme add-ons (B-ADDON-4), `$XDG_DATA_HOME/bentwire`, each
/// `$XDG_DATA_DIRS` entry plus `/bentwire`.
pub fn roots(cli: &[PathBuf], config_paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut r: Vec<PathBuf> = cli.iter().chain(config_paths).cloned().collect();
    r.extend(
        crate::addons::enabled(&crate::config::addons_dir(), &crate::config::addons_file())
            .into_iter()
            .filter(|(_, a)| a.kind != Kind::Bridge)
            .map(|(dir, _)| dir),
    );
    r.push(crate::config::data_home().join("bentwire"));
    r.extend(
        crate::config::data_dirs()
            .into_iter()
            .map(|d| d.join("bentwire")),
    );
    r
}

/// All characters under the roots, sorted by id; the first entry of an id wins.
#[cfg(test)]
pub fn discover(roots: &[PathBuf]) -> Vec<Entry> {
    discover_cached(roots, &mut Cache::new())
}

/// All characters under the roots, sorted by id; the first entry of an id wins. `cache`
/// is kept between scans; entries no longer found are dropped from it.
pub fn discover_cached(roots: &[PathBuf], cache: &mut Cache) -> Vec<Entry> {
    let mut next = Cache::new();
    let mut found: BTreeMap<String, Entry> = BTreeMap::new();
    for root in roots {
        for e in scan_root(root, cache, &mut next) {
            found.entry(e.id.clone()).or_insert(e);
        }
    }
    *cache = next;
    found.into_values().collect()
}

fn scan_root(root: &Path, old: &Cache, new: &mut Cache) -> Vec<Entry> {
    if root.join("character.toml").is_file() {
        return check_cached(root, old, new).into_iter().collect();
    }
    if is_pack(root) {
        return scan_dir(root, false, old, new);
    }
    let chars = root.join("characters");
    if chars.is_dir() {
        return scan_dir(&chars, true, old, new);
    }
    if root.file_name().is_some_and(|n| n == "characters") && root.is_dir() {
        return scan_dir(root, true, old, new);
    }
    Vec::new()
}

/// A pack folder, or an add-on folder, which is read like one (B-ADDON-4).
fn is_pack(dir: &Path) -> bool {
    dir.join("pack.toml").is_file() || dir.join(addon::MANIFEST).is_file()
}

fn sorted_children(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(rd) => rd.filter_map(|e| e.ok().map(|e| e.path())).collect(),
        Err(_) => Vec::new(),
    };
    v.sort();
    v
}

/// `allow_packs`: a `characters/` dir may hold packs; a pack's children may not.
fn scan_dir(dir: &Path, allow_packs: bool, old: &Cache, new: &mut Cache) -> Vec<Entry> {
    let mut out = Vec::new();
    for p in sorted_children(dir) {
        let is_bwc = p.extension().is_some_and(|e| e == "bwc") && p.is_file();
        if p.is_dir() && p.join("character.toml").is_file() || is_bwc {
            out.extend(check_cached(&p, old, new));
        } else if allow_packs && p.is_dir() && p.join("pack.toml").is_file() {
            out.extend(scan_dir(&p, false, old, new));
        }
    }
    out
}

fn check_cached(path: &Path, old: &Cache, new: &mut Cache) -> Option<Entry> {
    let file = if path.is_dir() {
        path.join("character.toml")
    } else {
        path.to_path_buf()
    };
    let key = std::fs::metadata(&file).map_or((None, 0), |m| (m.modified().ok(), m.len()));
    let e = match old.get(path).or_else(|| new.get(path)) {
        Some((t, n, e)) if key.0.is_some() && (*t, *n) == key => e.clone(),
        _ => check(path),
    };
    new.insert(path.to_path_buf(), (key.0, key.1, e.clone()));
    e
}

/// The cache file layout: the daemon build (another build may check differently) and the
/// entries.
#[derive(Serialize, Deserialize)]
struct CacheFile {
    version: String,
    entries: Vec<(PathBuf, Option<SystemTime>, u64, Option<Entry>)>,
}

/// The daemon build: its version and the modification time and size of its executable, so
/// a rebuild with the same version (a `-git` package, a development build) checks again.
fn build_id() -> String {
    let exe = std::env::current_exe().and_then(std::fs::metadata);
    let exe = exe.map_or((None, 0), |m| (m.modified().ok(), m.len()));
    format!("{} {:?}", env!("CARGO_PKG_VERSION"), exe)
}

/// B-CHAR-1: the cache kept in `file` by an earlier daemon; empty when it is missing,
/// unreadable or from another build.
pub fn load_cache(file: &Path) -> Cache {
    let Ok(bytes) = std::fs::read(file) else {
        return Cache::new();
    };
    match serde_json::from_slice::<CacheFile>(&bytes) {
        Ok(c) if c.version == build_id() => c
            .entries
            .into_iter()
            .map(|(p, t, n, e)| (p, (t, n, e)))
            .collect(),
        Ok(_) => Cache::new(),
        Err(e) => {
            log::debug!("discovery cache {}: {e}", file.display());
            Cache::new()
        }
    }
}

/// Write `cache` to `file` (temp file, then rename); failures are only logged. Entries JSON
/// cannot hold (a path that is not UTF-8, a time before 1970) are left out and read again
/// at the next start.
pub fn save_cache(file: &Path, cache: &Cache) {
    let c = CacheFile {
        version: build_id(),
        entries: cache
            .iter()
            .filter(|(p, (t, ..))| {
                p.to_str().is_some() && t.is_none_or(|t| t >= SystemTime::UNIX_EPOCH)
            })
            .map(|(p, (t, n, e))| (p.clone(), *t, *n, e.clone()))
            .collect(),
    };
    let tmp = file.with_extension(format!("tmp{}", std::process::id()));
    let res = (|| {
        std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
        std::fs::write(&tmp, serde_json::to_vec(&c)?)?;
        std::fs::rename(&tmp, file)
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        log::warn!("discovery cache {}: {e}", file.display());
    }
}

/// A-THEME-1: the first `balloon-themes/<id>/theme.toml` of a pack under the roots,
/// visited in the same order as characters.
pub fn find_theme(roots: &[PathBuf]) -> Option<PathBuf> {
    let theme_in = |pack: &Path| {
        sorted_children(&pack.join("balloon-themes"))
            .into_iter()
            .find(|d| d.join("theme.toml").is_file())
    };
    for root in roots {
        if is_pack(root) {
            if let Some(t) = theme_in(root) {
                return Some(t);
            }
            continue;
        }
        let chars = if root.file_name().is_some_and(|n| n == "characters") {
            root.clone()
        } else {
            root.join("characters")
        };
        for p in sorted_children(&chars) {
            if p.join("pack.toml").is_file()
                && let Some(t) = theme_in(&p)
            {
                return Some(t);
            }
        }
    }
    None
}

fn entry_id(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name.strip_suffix(".bwc")
        .unwrap_or(&name)
        .to_ascii_lowercase()
}

/// A-CHAR-4: no real manifest comes near this (the largest has 150 KB); TOML parsing
/// takes about 20 times the text.
const MAX_MANIFEST: u64 = 4 << 20;

pub fn read_manifest_text(path: &Path) -> Result<String, String> {
    // The loader's package reading (A-CHAR-4): regular files only, a bounded `.bwc` read by
    // its own ZIP reader (no ZIP64, at most 65535 entries).
    use bentwire_character::Package;
    let pkg = Package::open(path).map_err(|e| e.to_string())?;
    let size = match &pkg {
        Package::Folder(d) => std::fs::metadata(d.join("character.toml")).map_or(0, |m| m.len()),
        Package::Zip(z) => z.entry("character.toml").map_or(0, |e| e.size as u64),
    };
    if size > MAX_MANIFEST {
        return Err(format!("character.toml larger than {MAX_MANIFEST} bytes"));
    }
    let b = pkg.read("character.toml").map_err(|e| e.to_string())?;
    String::from_utf8(b).map_err(|_| "character.toml is not UTF-8".into())
}

/// The cheap check: the manifest parses, `format = 1`, `family` is known.
fn check(path: &Path) -> Option<Entry> {
    let res = read_manifest_text(path).and_then(|t| {
        let m: CheapManifest = toml::from_str(&t).map_err(|e| e.to_string())?;
        if m.format != 1 {
            return Err(format!("unsupported format {}", m.format));
        }
        if m.family != "agent" && m.family != "office97" {
            return Err(format!("unknown family {:?}", m.family));
        }
        let format = m
            .source
            .get("format")
            .and_then(|f| f.as_str())
            .map(String::from);
        let mut c = m.character;
        let display = c.display.or(c.canvas).unwrap_or((0, 0));
        let greetings = m.office97.strings.greetings;
        if !greetings.is_empty() {
            for i in c.info.iter_mut().filter(|i| i.extra.is_empty()) {
                i.extra = greetings.join("~~");
            }
        }
        Ok((c.info, format, display))
    });
    match res {
        Ok((info, format, display)) => Some(Entry {
            id: entry_id(path),
            path: path.to_path_buf(),
            info,
            format,
            display,
        }),
        Err(e) => {
            log::warn!("skipping character {}: {e}", path.display());
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::tempdir;

    fn write_char(dir: &Path, name: &str, family: &str) {
        let d = dir.join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("character.toml"),
            format!(
                "format = 1\nfamily = \"{family}\"\n[character]\ncanvas = [8, 8]\n\
                 [[character.info]]\nlang = \"en\"\nname = \"N-{name}\"\n"
            ),
        )
        .unwrap();
    }

    /// A-CHAR-4: the cheap check reads at most MAX_MANIFEST bytes of a manifest, packed
    /// or not.
    #[test]
    fn a_char_4_manifest_read_is_bounded() {
        let d = tempdir();
        let big = format!("format = 1\n#{}\n", " ".repeat(MAX_MANIFEST as usize));
        let z = bentwire_character::zip::write(&[("character.toml", big.as_bytes(), true)]);
        std::fs::write(d.join("big.bwc"), z.unwrap()).unwrap();
        assert!(std::fs::metadata(d.join("big.bwc")).unwrap().len() < 1 << 20);
        assert!(read_manifest_text(&d.join("big.bwc")).is_err());
        std::fs::create_dir_all(d.join("big")).unwrap();
        std::fs::write(d.join("big/character.toml"), &big).unwrap();
        assert!(read_manifest_text(&d.join("big")).is_err());
        write_char(&d, "small", "agent");
        assert!(read_manifest_text(&d.join("small")).is_ok());
        // A FIFO is not waited on.
        std::fs::create_dir_all(d.join("fifo")).unwrap();
        let st = std::process::Command::new("mkfifo")
            .arg(d.join("fifo/character.toml"))
            .status()
            .unwrap();
        assert!(st.success());
        assert!(read_manifest_text(&d.join("fifo")).is_err());
    }

    #[test]
    fn b_char_1_a_pack_1_discovery() {
        let r1 = tempdir();
        let chars = r1.join("characters");
        write_char(&chars, "Zed", "agent");
        write_char(&chars, "bad", "klingon");
        let pack = chars.join("mypack");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(pack.join("pack.toml"), "name = \"p\"\nlicence = \"CC0\"\n").unwrap();
        write_char(&pack, "alpha", "office97");
        // A nested pack in a pack is not visited.
        let nested = pack.join("inner");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("pack.toml"), "name = \"x\"").unwrap();
        write_char(&nested, "hidden", "agent");
        // Second root: a single pack folder that repeats "alpha".
        let r2 = tempdir();
        std::fs::write(r2.join("pack.toml"), "name = \"q\"").unwrap();
        write_char(&r2, "ALPHA", "agent");
        write_char(&r2, "beta", "agent");
        // Third root: a single character folder.
        let r3 = tempdir().join("gamma");
        write_char(r3.parent().unwrap(), "gamma", "agent");

        let e = discover(&[r1.clone(), r2.clone(), r3.clone()]);
        let ids: Vec<&str> = e.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["alpha", "beta", "gamma", "zed"]);
        // B-CHAR-1 on use: a cached rescan gives the same result and sees changes.
        let mut cache = Cache::new();
        let roots = [r1.clone(), r2.clone(), r3.clone()];
        assert_eq!(discover_cached(&roots, &mut cache), e);
        assert_eq!(discover_cached(&roots, &mut cache), e);
        write_char(&chars, "new", "agent");
        std::fs::write(
            pack.join("alpha/character.toml"),
            "format = 1\nfamily = \"agent\"\n[[character.info]]\nlang = \"en\"\nname = \"Changed\"\n",
        )
        .unwrap();
        let e2 = discover_cached(&roots, &mut cache);
        let ids2: Vec<&str> = e2.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids2, ["alpha", "beta", "gamma", "new", "zed"]);
        assert_eq!(e2[0].info[0].name, "Changed");
        std::fs::remove_dir_all(chars.join("new")).unwrap();
        assert_eq!(discover_cached(&roots, &mut cache).len(), 4);
        assert_eq!(e[0].path, pack.join("alpha"));
        assert_eq!(e[3].info[0].name, "N-Zed");
        // A-THEME-1: a theme in the first root's pack.
        assert_eq!(find_theme(&[r1.clone(), r2.clone()]), None);
        let t = pack.join("balloon-themes/office");
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("theme.toml"), "").unwrap();
        assert_eq!(find_theme(&[r2.clone(), r1.clone()]), Some(t));
    }

    /// B-ADDON-4: an enabled add-on folder is a root read like a pack (or is a character
    /// itself); bridges and disabled add-ons are not roots.
    #[test]
    fn b_addon_4_addon_folders_are_pack_roots() {
        let dir = tempdir();
        let put = |name: &str, kind: &str| {
            let d = dir.join(name);
            std::fs::create_dir_all(&d).unwrap();
            let cmd = if kind == "bridge" {
                "command = [\"x\"]"
            } else {
                ""
            };
            std::fs::write(
                d.join("addon.toml"),
                format!("name = \"{name}\"\nkind = \"{kind}\"\nversion = \"1\"\n{cmd}"),
            )
            .unwrap();
            d
        };
        let many = put("many", "character");
        write_char(&many, "one", "agent");
        write_char(&many, "two", "agent");
        put("single", "character");
        write_char(&dir, "single", "agent");
        let theme = put("theme", "balloon-theme");
        std::fs::create_dir_all(theme.join("balloon-themes/t")).unwrap();
        std::fs::write(theme.join("balloon-themes/t/theme.toml"), "").unwrap();
        put("off", "character");
        write_char(&dir.join("off"), "hidden", "agent");
        put("br", "bridge");
        let list = dir.join("addons.toml");
        let names = ["many", "single", "theme", "br", "missing"].map(String::from);
        bentwire_character::addon::write_enabled(&list, &names).unwrap();
        let en = crate::addons::enabled(&dir, &list);
        let en: Vec<&str> = en.iter().map(|(_, a)| a.name.as_str()).collect();
        assert_eq!(en, ["br", "many", "single", "theme"]);
        let roots: Vec<PathBuf> = crate::addons::enabled(&dir, &list)
            .into_iter()
            .filter(|(_, a)| a.kind != Kind::Bridge)
            .map(|(d, _)| d)
            .collect();
        let ids: Vec<String> = discover(&roots).into_iter().map(|e| e.id).collect();
        assert_eq!(ids, ["one", "single", "two"]);
        assert_eq!(find_theme(&roots), Some(theme.join("balloon-themes/t")));
    }

    /// B-CHAR-1: the cache survives a daemon restart in its file; an entry whose manifest
    /// keeps its modification time and size is not read again, a changed one is.
    #[test]
    fn b_char_1_cache_file() {
        let root = tempdir();
        let chars = root.join("characters");
        write_char(&chars, "one", "agent");
        write_char(&chars, "two", "agent");
        let file = tempdir().join("sub/discovery.json");
        assert!(load_cache(&file).is_empty());
        let mut cache = Cache::new();
        let e = discover_cached(std::slice::from_ref(&root), &mut cache);
        save_cache(&file, &cache);
        let mut loaded = load_cache(&file);
        assert_eq!(loaded, cache);
        // Same size and modification time, other content: the cached entry is used.
        let m = chars.join("one/character.toml");
        let t = std::fs::metadata(&m).unwrap().modified().unwrap();
        let text = std::fs::read_to_string(&m)
            .unwrap()
            .replace("N-one", "X-one");
        std::fs::write(&m, text).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&m)
            .unwrap()
            .set_modified(t)
            .unwrap();
        assert_eq!(discover_cached(std::slice::from_ref(&root), &mut loaded), e);
        // Another modification time: read again.
        let later = t + std::time::Duration::from_secs(2);
        std::fs::File::options()
            .write(true)
            .open(&m)
            .unwrap()
            .set_modified(later)
            .unwrap();
        let e2 = discover_cached(std::slice::from_ref(&root), &mut loaded);
        assert_eq!(e2[0].info[0].name, "X-one");
        // Another version or a damaged file: an empty cache.
        let other = std::fs::read_to_string(&file).unwrap().replacen(
            &format!(
                "\"version\":{}",
                serde_json::to_string(&build_id()).unwrap()
            ),
            "\"version\":\"0.0.0\"",
            1,
        );
        assert!(other.contains("0.0.0"));
        std::fs::write(&file, other).unwrap();
        assert!(load_cache(&file).is_empty());
        std::fs::write(&file, "{").unwrap();
        assert!(load_cache(&file).is_empty());
    }

    /// B-GAL-1: ExtraData from `extra`, and for Office 97 actors from string group 40.
    #[test]
    fn b_gal_1_extra_data() {
        let root = tempdir();
        let r = root.join("characters");
        let write = |name: &str, body: &str| {
            std::fs::create_dir_all(r.join(name)).unwrap();
            std::fs::write(
                r.join(name).join("character.toml"),
                format!("format = 1\n{body}"),
            )
            .unwrap();
        };
        write(
            "acs",
            "family = \"agent\"\n[[character.info]]\nlang = \"en\"\nname = \"A\"\n\
             extra = \"Hi.~~Ho.^^R.\"\n[[character.info]]\nlang = \"de\"\nname = \"A\"\n",
        );
        write(
            "act",
            "family = \"office97\"\n[[character.info]]\nlang = \"en\"\nname = \"B\"\n\
             [office97.strings]\n8 = [\"Desc\"]\n40 = [\"One.\", \"Two.\"]\n",
        );
        let e = discover(std::slice::from_ref(&root));
        assert_eq!(e[0].info[0].extra, "Hi.~~Ho.^^R.");
        assert_eq!(e[0].info[1].extra, "");
        assert_eq!(e[1].info[0].extra, "One.~~Two.");
    }
}
