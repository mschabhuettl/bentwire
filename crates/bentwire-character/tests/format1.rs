//! Format 1 freeze: the frozen packages in `tests/format1/` (one per family, every manifest
//! key of character-format 4) load without warnings or validation errors, and their canonical
//! dump and traces (character-format 11) equal the golden `tests/format1/<family>.json`.
//! The packages are never regenerated; a loader change that reads them differently fails here.
//! A deliberate change to the interpretation of format 1: bless with `BENTWIRE_BLESS=1 cargo
//! test -p bentwire-character --test format1`, review the diff, and note it in the CHANGELOG.

use bentwire_character::Character;
use bentwire_character::dump::{Dumper, all_traces, diff};
use serde_json::{Value, json};
use std::path::PathBuf;

fn check(family: &str) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/format1");
    let c = Character::load(dir.join(family)).unwrap_or_else(|e| panic!("{family}: {e}"));
    assert!(c.warnings.is_empty(), "{family}: {:?}", c.warnings);
    let errs = bentwire_character::validate::validate(&c.manifest);
    assert!(errs.is_empty(), "{family}: {errs:?}");
    let d = Dumper::new(&c);
    let got = json!({ "dump": d.dump(), "traces": all_traces(&d) });
    let golden = dir.join(format!("{family}.json"));
    if std::env::var_os("BENTWIRE_BLESS").is_some_and(|v| v == "1") {
        std::fs::write(&golden, serde_json::to_string_pretty(&got).unwrap() + "\n").unwrap();
    }
    let want: Value = serde_json::from_str(
        &std::fs::read_to_string(&golden)
            .unwrap_or_else(|e| panic!("{}: {e} (bless with BENTWIRE_BLESS=1)", golden.display())),
    )
    .unwrap();
    if let Some(d) = diff(&want, &got, family) {
        panic!(
            "format 1 is read differently than {}: {d}",
            golden.display()
        );
    }
}

#[test]
fn format1_agent_package_reads_as_frozen() {
    check("agent");
}

#[test]
fn format1_office97_package_reads_as_frozen() {
    check("office97");
}
