//! Every committed conformance fixture (`conformance/*.psd` and `conformance/*.kphoto`) is what
//! `examples/checks.rs` writes, byte for byte, and two runs of it write the same bytes: a `.kphoto`
//! names its document and its objects by ids the run counts from a fixed seed, and the PSD writer
//! keeps no clock or random value. Each run is a process of its own (this test starts itself),
//! since the ids are counted per process. The expected previews (`conformance/expected/`) are not
//! compared here; `tests/checks.rs` checks what the fixtures report.
//!
//! To write them again: `cargo run -p kition-photo-kit --example checks -- conformance`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[allow(dead_code)]
#[path = "../examples/checks.rs"]
mod checks;

/// The folder the child run writes the fixtures to (nothing without it).
const OUT: &str = "KITION_PHOTO_FIXTURES_OUT";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The child's half: writes every fixture into the folder [`OUT`] names.
#[test]
fn child_writes_the_fixtures() {
    let Some(dir) = std::env::var_os(OUT) else { return };
    for (name, bytes) in checks::fixture_files().unwrap_or_else(|error| panic!("{error}")) {
        std::fs::write(Path::new(&dir).join(name), bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
    }
}

/// The fixtures a run in a process of its own writes, by file name.
fn written_in_a_process(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::create_dir_all(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
    let exe = std::env::current_exe().unwrap_or_else(|error| panic!("{error}"));
    let status = Command::new(exe)
        .args(["--exact", "child_writes_the_fixtures", "--test-threads=1", "--quiet"])
        .env(checks::SEED_VARIABLE, checks::SEED)
        .env(OUT, dir)
        .status()
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(status.success(), "the run that writes the fixtures failed: {status}");
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display())) {
        let path = entry.unwrap_or_else(|error| panic!("{error}")).path();
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_owned();
        out.insert(name, std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display())));
    }
    out
}

#[test]
fn every_committed_fixture_is_what_the_generator_writes() {
    let dir = std::env::temp_dir().join(format!("kition-photo-fixtures-{}", std::process::id()));
    let first = written_in_a_process(&dir.join("first"));
    let second = written_in_a_process(&dir.join("second"));
    assert!(first.keys().any(|name| name.ends_with(".kphoto")) && first.keys().any(|name| name.ends_with(".psd")), "{:?}", first.keys());
    assert_eq!(first.keys().collect::<Vec<_>>(), second.keys().collect::<Vec<_>>());
    let unstable: Vec<&String> = first.iter().filter(|(name, bytes)| second.get(*name) != Some(*bytes)).map(|(name, _)| name).collect();
    assert!(unstable.is_empty(), "two runs of the generator wrote different bytes for {unstable:?}");

    // Every fixture the generator writes is committed as it writes it, and every committed
    // fixture is one it writes.
    let folder = repo().join("conformance");
    let mut committed = Vec::new();
    for entry in std::fs::read_dir(&folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display())) {
        let path = entry.unwrap_or_else(|error| panic!("{error}")).path();
        if path.extension().is_some_and(|ext| ext == "psd" || ext == "kphoto") {
            committed.push(path.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_owned());
        }
    }
    committed.sort();
    assert_eq!(committed, first.keys().cloned().collect::<Vec<_>>(), "the committed fixtures are the ones the generator writes");
    let stale: Vec<&String> =
        first.iter().filter(|(name, bytes)| std::fs::read(folder.join(name)).ok().as_ref() != Some(*bytes)).map(|(name, _)| name).collect();
    assert!(
        stale.is_empty(),
        "{stale:?} are not what the generator writes (its output is in {}): `cargo run -p kition-photo-kit --example checks -- conformance` writes them again",
        dir.join("first").display()
    );
    std::fs::remove_dir_all(&dir).ok();
}
