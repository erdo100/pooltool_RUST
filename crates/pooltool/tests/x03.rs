//! Work package X03: documentation checks (no source file).
//!
//! `README.md` and `docs/*.md` must stay true. The tests below read the Markdown files and
//! check what can be checked without a window or Python:
//!
//! * every relative link resolves to a file or directory;
//! * every path the docs name (in backticks and at the start of a command in a fenced code
//!   block) exists, so "every command in the docs runs" at least as far as its script exists;
//! * the quick-start example of `docs/architecture.md` and `docs/building.md` compiles and runs
//!   (it is repeated here as `quickstart_example_runs`);
//! * `docs/oracle.md` lists exactly the generator names of `oracle/gen_all.py`;
//! * `docs/settings.md` names every carom style and cloth of `pooltool::config` with the
//!   spelling that `general.yaml` uses, and the defaults of the settings it states;
//! * `docs/parity-status.md` names the test file of every package of the core.
//!
//! * no prework marker (the word `PREWORK` and an opening parenthesis) is left in the
//!   documentation or in the Rust sources of the workspace;
//! * the options of `run-pooltool` in `docs/building.md` are those of its `main.rs`;
//! * `docs/parity-status.md` names the test file of every package of the GUI.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pooltool::config::{Cloth, GraphicsConfig, SystemConfig, TableStyle};
use pooltool::evolution::event_based::simulate::SimulateOptions;
use pooltool::testkit::isolate_config;
use pooltool::{System, simulate};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn read(rel: &str) -> String {
    let path = repo().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// `README.md` and every `docs/*.md`, as (repo-relative path, text).
fn doc_files() -> Vec<(String, String)> {
    let mut files = vec![("README.md".to_string(), read("README.md"))];
    let mut names: Vec<String> = std::fs::read_dir(repo().join("docs"))
        .expect("docs/ exists")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".md"))
        .collect();
    names.sort();
    for name in names {
        let rel = format!("docs/{name}");
        let text = read(&rel);
        files.push((rel, text));
    }
    files
}

/// Directories and files that exist only after a local setup or build (git-ignored).
const LOCAL_ONLY: &[&str] = &[
    "oracle/.venv",
    "oracle/.home",
    "oracle/.upstream",
    "oracle/out",
    "target",
    "dist",
];

fn is_local_only(rel: &str) -> bool {
    let rel = rel.trim_end_matches('/');
    LOCAL_ONLY
        .iter()
        .any(|p| rel == *p || rel.starts_with(&format!("{p}/")))
}

/// Link targets of `[text](target)`, outside fenced code blocks.
fn links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let mut rest = line;
        while let Some(i) = rest.find("](") {
            let after = &rest[i + 2..];
            if let Some(j) = after.find(')') {
                out.push(after[..j].to_string());
                rest = &after[j + 1..];
            } else {
                break;
            }
        }
    }
    out
}

#[test]
fn relative_links_resolve() {
    let mut bad = Vec::new();
    for (file, text) in doc_files() {
        let dir = Path::new(&file).parent().unwrap().to_path_buf();
        for link in links(&text) {
            if link.starts_with("http://")
                || link.starts_with("https://")
                || link.starts_with("mailto:")
                || link.starts_with('#')
            {
                continue;
            }
            let target = link.split('#').next().unwrap();
            let path = repo().join(&dir).join(target);
            if !path.exists() {
                bad.push(format!("{file}: {link}"));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "links that do not resolve:\n{}",
        bad.join("\n")
    );
}

/// Does a token look like a path inside the repository that we can check?
fn checkable_path(token: &str) -> Option<String> {
    const ROOTS: &[&str] = &[
        "oracle/",
        "packaging/",
        "crates/",
        "port/",
        "fixtures/",
        "assets/",
        "docs/",
        ".github/",
    ];
    let t = token
        .trim_matches(|c| matches!(c, '`' | '"' | '\'' | ',' | ';' | ':' | '.' | ')' | '('))
        .replace('\\', "/");
    let t = t.strip_prefix("./").unwrap_or(&t).to_string();
    let t = t.trim_end_matches(['.', ',']).to_string();
    if !ROOTS.iter().any(|r| t.starts_with(r)) {
        return None;
    }
    // Placeholders, globs, other names of generated or optional files.
    if t.contains(['<', '>', '*', '{', '}', '=']) || t.contains("...") || t.contains(" ") {
        return None;
    }
    if is_local_only(&t) {
        return None;
    }
    // Names of files that the text says are created by a command.
    if t.starts_with("assets/models/table/carom_") {
        return None;
    }
    Some(t)
}

#[test]
fn named_paths_exist() {
    let mut bad = BTreeSet::new();
    for (file, text) in doc_files() {
        let mut fenced = false;
        let mut comment = false;
        for line in text.lines() {
            // PREWORK notes are HTML comments: they name files that do not exist yet.
            if line.contains("<!--") {
                comment = true;
            }
            let in_comment = comment;
            if line.contains("-->") {
                comment = false;
            }
            if in_comment {
                continue;
            }
            if line.trim_start().starts_with("```") {
                fenced = !fenced;
                continue;
            }
            if fenced {
                // Commands: the words of the line, with the leading `.\` of PowerShell.
                bad.extend(missing_in(&file, line.split_whitespace()));
            } else {
                // Backticked tokens: the odd parts of the line split at backticks.
                bad.extend(missing_in(&file, line.split('`').skip(1).step_by(2)));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "paths named in the docs that do not exist:\n{}",
        bad.into_iter().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn quickstart_example_runs() {
    isolate_config();
    let mut system = System::example().expect("System.example()");
    let shot = simulate(&mut system, &SimulateOptions::default()).expect("simulate");
    assert!(shot.simulated());
    assert!(!system.simulated(), "the passed system is left unchanged");
    assert!(!shot.events.is_empty());
    // The docs show exactly these lines.
    let architecture = read("docs/architecture.md");
    let building = read("docs/building.md");
    for text in [&architecture, &building] {
        assert!(text.contains("use pooltool::evolution::event_based::simulate::SimulateOptions;"));
        assert!(text.contains("use pooltool::{System, simulate};"));
        assert!(text.contains("System::example()?"));
        assert!(text.contains("simulate(&mut system, &SimulateOptions::default())?"));
    }
}

/// The keys of `GENERATORS` in `oracle/gen_all.py`.
fn generator_keys() -> BTreeSet<String> {
    let text = read("oracle/gen_all.py");
    let start = text.find("GENERATORS = {").expect("GENERATORS");
    let body = &text[start..];
    let end = body.find("\n}").expect("end of GENERATORS");
    body[..end]
        .lines()
        .skip(1)
        .filter_map(|l| {
            let l = l.trim();
            let l = l.strip_prefix('"')?;
            let (key, _) = l.split_once('"')?;
            Some(key.to_string())
        })
        .collect()
}

#[test]
fn oracle_page_lists_the_generators() {
    let keys = generator_keys();
    assert!(keys.len() >= 30, "found {} generators", keys.len());
    let page = read("docs/oracle.md");
    // The paragraph that starts with "`--only` takes the keys".
    let start = page
        .find("`--only` takes the keys")
        .expect("generator paragraph");
    let end = page[start..].find("\n\n").map_or(page.len(), |i| start + i);
    let paragraph = page[start..end].replace("(mode traces)", "");
    let mut listed = BTreeSet::new();
    for (i, part) in paragraph.split('`').enumerate() {
        if i % 2 == 1 {
            // `inventory` is followed by an explanation; every key is one word.
            if part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                listed.insert(part.to_string());
            }
        }
    }
    listed.remove("only");
    listed.remove("GENERATORS");
    listed.remove("INVENTORY");
    let missing: Vec<_> = keys.difference(&listed).collect();
    let extra: Vec<_> = listed.difference(&keys).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "docs/oracle.md: missing {missing:?}, unknown {extra:?}"
    );
}

#[test]
fn oracle_scripts_named_exist() {
    for script in [
        "oracle/setup.ps1",
        "oracle/setup.sh",
        "oracle/run.ps1",
        "oracle/run.sh",
        "oracle/check.py",
        "oracle/gen_all.py",
        "oracle/verify_stepwise.py",
        "oracle/verify_env.py",
        "oracle/oracle_env.py",
        "oracle/fetch_upstream.py",
        "oracle/requirements.lock.txt",
        "packaging/package.ps1",
        "packaging/package.sh",
        "packaging/workspace_version.sh",
        "packaging/FIRST_START.txt",
    ] {
        assert!(repo().join(script).exists(), "{script}");
    }
}

#[test]
fn settings_page_matches_the_config_module() {
    let page = read("docs/settings.md");
    for style in TableStyle::ALL {
        assert!(page.contains(style.value()), "style {}", style.value());
    }
    for cloth in Cloth::ALL {
        assert!(page.contains(cloth.value()), "cloth {}", cloth.value());
    }
    // The defaults the page states.
    let graphics = GraphicsConfig::default();
    assert_eq!(graphics.table_style, TableStyle::TOURNAMENT);
    assert_eq!(graphics.cloth, Cloth::BLUE);
    assert!(page.contains("`max_lights` (13)"));
    assert_eq!(graphics.max_lights, 13);
    assert!(page.contains("`fps` (45)"));
    assert_eq!(graphics.fps, 45);
    assert!(page.contains("`fps_inactive` (5)"));
    assert_eq!(graphics.fps_inactive, 5);
    let system = SystemConfig::default();
    assert!(page.contains("`window_width` (1400"));
    assert_eq!(system.window_width, 1400);
    assert_eq!(system.window_height(), 875);
    assert!(page.contains("875"));
    // The directory name and the override variable.
    assert!(page.contains("pooltool_rust"));
    assert!(page.contains("POOLTOOL_RUST_CONFIG_DIR"));
    assert_eq!(pooltool::config::paths::CONFIG_DIR_NAME, "pooltool_rust");
    assert_eq!(
        pooltool::testkit::CONFIG_DIR_ENV,
        "POOLTOOL_RUST_CONFIG_DIR"
    );
    // The asset ids that the page says the models are stored under exist.
    for style in TableStyle::ALL {
        let id = style.asset_id();
        let glb = repo()
            .join("assets/models/table")
            .join(format!("carom_{id}"))
            .join(format!("carom_{id}.glb"));
        assert!(glb.exists(), "{}", glb.display());
    }
}

#[test]
fn parity_page_names_every_core_test_file() {
    let page = read("docs/parity-status.md");
    let mut missing = Vec::new();
    let tests = repo().join("crates/pooltool/tests");
    for entry in std::fs::read_dir(&tests).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        // `cNN.rs` of the core; the `oNN` and `xNN` packages are not core parity.
        let Some(stem) = name.strip_suffix(".rs") else {
            continue;
        };
        if stem.len() == 3 && stem.starts_with('c') {
            let n: u32 = stem[1..].parse().unwrap();
            // C14 to C17, C19/C20, C23 to C26 are written as ranges.
            let named = page.contains(&format!("tests/{stem}.rs"))
                || [
                    (14, 17, "tests/c14.rs"),
                    (19, 20, "tests/c19.rs"),
                    (23, 26, "tests/c23.rs"),
                ]
                .iter()
                .any(|(lo, hi, _)| n >= *lo && n <= *hi && page.contains(&format!("C{lo}")));
            if !named {
                missing.push(name);
            }
        }
    }
    assert!(
        missing.is_empty(),
        "docs/parity-status.md does not mention {missing:?}"
    );
}

#[test]
fn parity_page_names_every_gui_test_file() {
    let page = read("docs/parity-status.md");
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(repo().join("crates/pooltool_gui/tests")).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix(".rs")
            && !page.contains(&format!("tests/{stem}.rs"))
        {
            missing.push(name);
        }
    }
    assert!(
        missing.is_empty(),
        "docs/parity-status.md does not mention {missing:?}"
    );
}

/// The Rust files below `dir` (repo-relative), as (path, text).
fn rust_files(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let rel = path
                .strip_prefix(repo().join("crates"))
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, std::fs::read_to_string(&path).unwrap()));
        }
    }
}

/// A package that has to be written before the packages it needs are merged leaves a
/// marker (the word and an opening parenthesis with the package name) where it waits.
/// None is left in the documentation or in the Rust sources. The marker is spelled in two
/// pieces here so that this file does not contain it.
#[test]
fn no_prework_markers_remain() {
    let marker = concat!("PREWORK", "(");
    let mut files = doc_files();
    rust_files(&repo().join("crates"), &mut files);
    let mut found = Vec::new();
    for (file, text) in files {
        for (i, line) in text.lines().enumerate() {
            if line.contains(marker) {
                found.push(format!("{file}:{}", i + 1));
            }
        }
    }
    assert!(found.is_empty(), "prework markers left: {found:?}");
}

/// The options `run_pooltool/src/main.rs` accepts are the ones `docs/building.md` names.
#[test]
fn gui_pages_name_the_run_pooltool_options() {
    let main = read("crates/run_pooltool/src/main.rs");
    let page = read("docs/building.md");
    assert!(page.contains("run-pooltool --help"));
    let mut options = BTreeSet::new();
    for arm in main
        .lines()
        .filter(|l| l.contains("=>") && l.contains("\"--"))
    {
        let arm = arm.split("=>").next().unwrap();
        for part in arm.split('"') {
            if part.starts_with("--") {
                options.insert(part.to_string());
            }
        }
    }
    assert_eq!(
        options,
        ["--help", "--monitor"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        "run-pooltool options changed: update docs/building.md and this test"
    );
    for option in &options {
        assert!(
            page.contains(option.as_str()),
            "docs/building.md names {option}"
        );
    }
}

/// The checkable paths among `tokens` that do not exist, as `file: path`.
fn missing_in<'a>(file: &str, tokens: impl Iterator<Item = &'a str>) -> Vec<String> {
    tokens
        .filter_map(checkable_path)
        .filter(|p| !repo().join(p).exists())
        .map(|p| format!("{file}: {p}"))
        .collect()
}
