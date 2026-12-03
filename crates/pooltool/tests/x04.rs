//! Tests of work package X04 (CI extension): the fixture-sync check that the `fixtures` job of
//! `.github/workflows/ci.yml` runs on every push.
//!
//! `fixtures/README.md` pins the oracle (pooltool commit, versions) and `fixtures/INVENTORY.md`
//! lists every generated file with its size in bytes (the checksum the repository keeps; it is
//! written together with the data by `oracle/gen_inventory.py`). These tests fail when `fixtures/`
//! drifted from them: a file was edited by hand, a file is missing, or the pin in `meta.json` and the
//! README disagree. They need no Python and no network.
//!
//! The GUI headless guard is the last test.

use std::fs;
use std::path::{Path, PathBuf};

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn read(rel: &str) -> String {
    let p = fixtures_dir().join(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

/// One file row of INVENTORY.md: path relative to `fixtures/`, and the size as recorded.
struct Row {
    path: String,
    /// Exact bytes (two-column tables) or the rounded size text of the wide tables ("33.3 kB").
    size: Size,
}

#[derive(Debug)]
enum Size {
    Bytes(u64),
    Rounded(f64, f64), // value, unit in bytes
}

fn parse_rounded(s: &str) -> Option<Size> {
    let (num, unit) = s.split_once(' ')?;
    let unit = match unit {
        "B" => 1.0,
        "kB" => 1e3,
        "MB" => 1e6,
        _ => return None,
    };
    Some(Size::Rounded(num.parse().ok()?, unit))
}

/// Every file row of the INVENTORY tables. The tables of `unit/` list the file name relative to
/// the directory of the heading and a rounded size; all others the full path and the exact bytes.
fn inventory_rows() -> Vec<Row> {
    let mut rows = Vec::new();
    let mut dir = String::new();
    for line in read("INVENTORY.md").lines() {
        if let Some(h) = line.strip_prefix("## ") {
            dir = h.trim().trim_matches('`').to_string();
            continue;
        }
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        if cells.len() < 4 || !cells[1].starts_with('`') || !cells[1].ends_with('`') {
            continue;
        }
        if dir == "Size by directory" {
            continue;
        }
        let name = cells[1].trim_matches('`');
        let last = cells[cells.len() - 2];
        if cells.len() == 4 {
            if let Ok(n) = last.parse::<u64>() {
                rows.push(Row {
                    path: name.to_string(),
                    size: Size::Bytes(n),
                });
            }
        } else if let Some(size) = parse_rounded(last) {
            rows.push(Row {
                path: format!("{dir}/{name}"),
                size,
            });
        }
    }
    rows
}

#[test]
fn inventory_lists_files() {
    let rows = inventory_rows();
    assert!(
        rows.len() > 600,
        "INVENTORY.md parsed to only {} file rows; the table format changed?",
        rows.len()
    );
    let mut paths: Vec<&str> = rows.iter().map(|r| r.path.as_str()).collect();
    paths.sort_unstable();
    let n = paths.len();
    paths.dedup();
    assert_eq!(n, paths.len(), "INVENTORY.md lists a file twice");
}

#[test]
fn every_inventory_file_exists_with_its_recorded_size() {
    let mut bad = Vec::new();
    for Row { path: rel, size } in inventory_rows() {
        let p = fixtures_dir().join(&rel);
        let Ok(m) = fs::metadata(&p) else {
            bad.push(format!("{rel}: missing"));
            continue;
        };
        let ok = match size {
            Size::Bytes(n) => m.len() == n,
            // Rounded to one decimal of the unit: the file must lie within half a step.
            Size::Rounded(v, unit) => (m.len() as f64 - v * unit).abs() <= 0.051 * unit.max(10.0),
        };
        if !ok {
            bad.push(format!(
                "{rel}: {} bytes on disk, INVENTORY says {size:?}",
                m.len()
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "fixtures/ is out of sync with INVENTORY.md ({} files; line endings or a hand edit?):\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn oracle_generated_json_has_lf_line_endings() {
    // The oracle converts every json/yaml file to LF (fixtures/README.md, "Line endings"), and
    // .gitattributes keeps it so on checkout. A CR means the checkout rewrote the files.
    let mut bad = Vec::new();
    for Row { path: rel, .. } in inventory_rows() {
        if rel.starts_with("upstream_tests/") || !rel.ends_with(".json") {
            continue;
        }
        let bytes = fs::read(fixtures_dir().join(&rel)).unwrap();
        if bytes.contains(&b'\r') {
            bad.push(rel);
        }
    }
    assert!(bad.is_empty(), "CR found in: {bad:?}");
}

/// The value of `"key":"..."` in a flat JSON text (enough for `meta.json`'s environment block).
fn json_string(text: &str, key: &str) -> String {
    let pat = format!("\"{key}\":\"");
    let start = text
        .find(&pat)
        .unwrap_or_else(|| panic!("key {key} not in meta.json"))
        + pat.len();
    let end = text[start..].find('"').unwrap() + start;
    text[start..end].to_string()
}

#[test]
fn meta_json_matches_the_pin_in_the_readme() {
    let meta = read("meta.json");
    let readme = read("README.md");
    let commit = json_string(&meta, "pooltool_commit");
    let version = json_string(&meta, "pooltool_version");
    assert_eq!(
        commit.len(),
        40,
        "pooltool_commit in meta.json is not a full sha"
    );
    assert!(
        readme.contains(&commit),
        "README.md does not name the commit {commit} that meta.json records"
    );
    assert!(
        readme.contains(&format!("| pooltool | {version} at upstream commit")),
        "README.md does not name pooltool {version}"
    );
    for key in ["python", "numpy", "numba", "scipy"] {
        let v = json_string(&meta, key);
        assert!(
            readme.contains(&v),
            "README.md does not mention {key} {v} of meta.json"
        );
    }
}

#[test]
fn the_pin_in_the_readme_is_the_contract_pin() {
    // CONTRACT.md and CLAUDE.md name the same upstream commit; one pin, three places.
    let meta = read("meta.json");
    let commit = json_string(&meta, "pooltool_commit");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let contract = fs::read_to_string(root.join("CONTRACT.md")).unwrap();
    assert!(
        contract.contains(&commit[..8]),
        "CONTRACT.md does not name the pinned commit {}",
        &commit[..8]
    );
}

#[test]
fn ci_workflow_has_the_core_and_fixture_jobs() {
    // The workflow cannot be run here; this keeps its structure from rotting unnoticed.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ci = fs::read_to_string(root.join(".github/workflows/ci.yml")).unwrap();
    for needle in [
        "windows-latest",
        "ubuntu-latest",
        "macos-latest",
        "cargo test -p pooltool --test x04",
        "Swatinem/rust-cache",
    ] {
        assert!(ci.contains(needle), "ci.yml lacks `{needle}`");
    }
}

// ---- The GUI headless tests (G16 is merged) --------------------------------------------------

/// The headless tests of the GUI (`crates/pooltool_gui/tests/*.rs`, `crates/run_pooltool`) are
/// plain `#[test]`s that need no window and no GPU, so the `test` job of ci.yml runs them with
/// `cargo test --workspace` on all three OS (CONTRACT.md 10.2: no GPU tests in CI). This keeps that
/// true: ci.yml runs the whole workspace, never with `--ignored`/`--include-ignored`, and every
/// test the GUI crates leave out of the run is one that says why (the on-screen ones).
#[test]
fn gui_headless_tests_run_in_ci_without_gpu() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ci = fs::read_to_string(root.join(".github/workflows/ci.yml")).unwrap();
    assert!(
        ci.contains("cargo test --workspace"),
        "ci.yml must run the whole workspace"
    );
    for bad in ["--ignored", "--include-ignored", "xvfb"] {
        assert!(
            !ci.contains(bad),
            "ci.yml uses `{bad}`: GPU/on-screen tests do not run in CI"
        );
    }
    for dir in ["crates/pooltool_gui/tests", "crates/run_pooltool/tests"] {
        let Ok(entries) = fs::read_dir(root.join(dir)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let text = fs::read_to_string(&path).unwrap();
            for (n, line) in text.lines().enumerate() {
                let l = line.trim();
                if l.starts_with("#[ignore") {
                    assert!(
                        l.contains("= \""),
                        "{}:{}: `#[ignore]` without a reason",
                        path.display(),
                        n + 1
                    );
                }
            }
        }
    }
}
