//! Tests of work package C13: config and settings (`config/{mod, paths}`).
//!
//! * `fixtures/serialization/config/`: `general_default.{yaml,json,msgpack}`,
//!   `general_modified.{yaml,json}` (bytes on write, modulo the two carom keys
//!   of deviation D1), `settings_metadata.json` (every field), `behaviour.json`
//!   (the `settings` scenarios: missing, malformed, valid file).
//! * The default file of the port is compared with the block of `port/settings.md` D.1.
//! * Upstream has no pytest file for `config` (`tests/ani/test_table_box.py`
//!   only uses `settings.graphics.table`; it belongs to the GUI packages).
//! * Unit tests for the reading rules (unknown keys ignored, missing key takes the
//!   default, missing category or wrong type is a structuring error) and for the
//!   quirks Q-O22 (cache until `write`), `write` not exception safe, the dump file.
//!
//! The behaviour that differs from Python is the lazy read: `SettingsProxy::new`
//! does nothing, the first access creates or repairs the file (D2).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use pooltool::config::paths;
use pooltool::config::{
    Cloth, DisplayType, FieldType, GameplayConfig, GraphicsConfig, SettingValue, Settings,
    SettingsCategory, SettingsProxy, SystemConfig, TableStyle, settings,
};
use pooltool::error::Error;
use pooltool::game::datatypes::GameType;
use pooltool::objects::table::collection::TableName;
use pooltool::serialize::{SerializeFormat, Structure, Value as SValue};
use pooltool::testkit::fixtures::{self, Value};
use pooltool::testkit::{self, isolate_config};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A fresh empty directory below the isolated config directory.
fn scratch(name: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = isolate_config().join("scratch").join(format!("{name}_{n}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn fixture_text(rel: &str) -> String {
    read(&fixtures::path(rel))
}

/// A file Python wrote (no carom keys) as the port writes it (with them).
fn with_carom_yaml(python_text: &str) -> String {
    let marker = "\ngameplay:";
    assert_eq!(python_text.matches(marker).count(), 1);
    python_text.replace(
        marker,
        "\n  table_style: Tournament\n  cloth: Blue\ngameplay:",
    )
}

fn without_carom_json(port_text: &str) -> String {
    let carom = ",\n    \"table_style\": \"Tournament\",\n    \"cloth\": \"Blue\"";
    assert_eq!(port_text.matches(carom).count(), 1, "{port_text}");
    port_text.replace(carom, "")
}

/// The settings of `fixtures/serialization/config/general_modified.*`.
fn modified() -> Settings {
    let mut s = Settings::default();
    s.graphics.shadows = true;
    s.graphics.fps = 60;
    s.graphics.hud = false;
    s.gameplay.game_type = GameType::SNOOKER;
    s.gameplay.table_name = TableName::SNOOKER_GENERIC;
    s.gameplay.enforce_rules = true;
    s.gameplay.three_dimensional = true;
    s.system.window_width = 1920;
    s
}

fn json_value_of(v: &SettingValue) -> Value {
    match v {
        SettingValue::Bool(b) => Value::Bool(*b),
        SettingValue::Int(i) => Value::from(*i),
        SettingValue::Float(f) => Value::from(*f),
        SettingValue::Str(s) => Value::String(s.clone()),
    }
}

// ---------------------------------------------------------------------------
// Files: bytes on write, reading
// ---------------------------------------------------------------------------

#[test]
fn default_yaml_is_python_default_plus_carom_keys() {
    let dir = scratch("default_yaml");
    let path = dir.join("general.yaml");
    Settings::default().save(&path).unwrap();
    assert_eq!(
        read(&path),
        with_carom_yaml(&fixture_text("serialization/config/general_default.yaml"))
    );
}

#[test]
fn default_yaml_is_the_block_of_settings_md_d1() {
    let md = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../port/settings.md"),
    )
    .unwrap();
    let start = md
        .find("Default `general.yaml` of the Rust port")
        .expect("D.1 default file");
    let rest = &md[start..];
    let open = rest.find("```yaml\n").unwrap() + "```yaml\n".len();
    let close = open + rest[open..].find("```").unwrap();
    let block = &rest[open..close];

    let dir = scratch("settings_md");
    let path = dir.join("general.yaml");
    Settings::default().save(&path).unwrap();
    assert_eq!(read(&path), block);
}

#[test]
fn modified_yaml_bytes() {
    let dir = scratch("modified_yaml");
    let path = dir.join("general.yaml");
    modified().save(&path).unwrap();
    assert_eq!(
        read(&path),
        with_carom_yaml(&fixture_text("serialization/config/general_modified.yaml"))
    );
}

#[test]
fn default_and_modified_json_bytes() {
    let dir = scratch("json");
    for (name, settings) in [
        ("general_default", Settings::default()),
        ("general_modified", modified()),
    ] {
        let path = dir.join(format!("{name}.json"));
        settings.save(&path).unwrap();
        assert_eq!(
            without_carom_json(&read(&path)),
            fixture_text(&format!("serialization/config/{name}.json")),
            "{name}"
        );
    }
}

#[test]
fn python_files_load_in_every_format() {
    for ext in ["yaml", "json", "msgpack"] {
        let loaded = Settings::load(fixtures::path(&format!(
            "serialization/config/general_default.{ext}"
        )))
        .unwrap_or_else(|e| panic!("{ext}: {e}"));
        assert_eq!(loaded, Settings::default(), "{ext}");
    }
    for ext in ["yaml", "json"] {
        let loaded = Settings::load(fixtures::path(&format!(
            "serialization/config/general_modified.{ext}"
        )))
        .unwrap();
        assert_eq!(loaded, modified(), "{ext}");
    }
}

#[test]
fn round_trip_in_every_format_keeps_the_carom_keys() {
    let dir = scratch("round_trip");
    let mut s = modified();
    s.graphics.table_style = TableStyle::ANTHRACITE_CURVED;
    s.graphics.cloth = Cloth::GREY;
    for ext in ["yaml", "json", "msgpack"] {
        let path = dir.join(format!("general.{ext}"));
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s, "{ext}");
    }
}

#[test]
fn aspect_ratio_is_not_in_the_file() {
    let v = Settings::default().unstructure(SerializeFormat::YAML);
    let system = v.get("system").unwrap().as_map().unwrap();
    assert!(!system.contains_key("aspect_ratio"));
    assert_eq!(system.len(), 6);
    // A file that sets it anyway is read and the key ignored (init=False).
    let dir = scratch("aspect");
    let path = dir.join("general.yaml");
    let text = with_carom_yaml(&fixture_text("serialization/config/general_default.yaml")).replace(
        "gl_version_minor: 2",
        "gl_version_minor: 2\n  aspect_ratio: 2.0",
    );
    std::fs::write(&path, text).unwrap();
    assert_eq!(Settings::load(&path).unwrap().system.aspect_ratio, 1.6);
}

// ---------------------------------------------------------------------------
// Reading rules (port/settings.md D.1)
// ---------------------------------------------------------------------------

fn load_text(text: &str) -> Result<Settings, Error> {
    let dir = scratch("load_text");
    let path = dir.join("general.yaml");
    std::fs::write(&path, text).unwrap();
    Settings::load(&path)
}

fn python_default_text() -> String {
    fixture_text("serialization/config/general_default.yaml")
}

#[test]
fn unknown_keys_are_ignored() {
    let text = python_default_text()
        .replace("  fps: 45\n", "  fps: 45\n  nonsense: 3\n")
        .replace("system:", "extra_category:\n  a: 1\nsystem:");
    assert_eq!(load_text(&text).unwrap(), Settings::default());
}

#[test]
fn a_missing_key_takes_its_default() {
    let text = python_default_text()
        .replace("  fps: 45\n", "")
        .replace("  window_width: 1400\n", "  window_width: 800\n")
        .replace("  game_type: Nine Ball\n", "");
    let s = load_text(&text).unwrap();
    assert_eq!(s.graphics.fps, 45);
    assert_eq!(s.system.window_width, 800);
    assert_eq!(s.gameplay.game_type, GameType::NINEBALL);
}

#[test]
fn a_missing_category_is_a_structuring_error() {
    for cat in ["graphics", "gameplay", "system"] {
        let mut s = Settings::default().unstructure(SerializeFormat::YAML);
        if let SValue::Map(m) = &mut s {
            m.shift_remove(cat);
        }
        let err = Settings::structure(&s, SerializeFormat::YAML).unwrap_err();
        assert!(matches!(err, Error::Structure(_)), "{cat}: {err:?}");
        assert!(err.message().contains(cat), "{cat}: {}", err.message());
    }
    let err = load_text("graphics:\n  fps: 45\n").unwrap_err();
    assert!(matches!(err, Error::Structure(_)));
}

#[test]
fn a_wrong_type_or_unknown_enum_value_is_a_structuring_error() {
    for (from, to) in [
        ("  fps: 45\n", "  fps: not-a-number\n"),
        ("  game_type: Nine Ball\n", "  game_type: Bowling\n"),
        (
            "  table_name: 7 Ft Showood\n",
            "  table_name: 9 Ft Nothing\n",
        ),
        ("  window_width: 1400\n", "  window_width: wide\n"),
    ] {
        let err = load_text(&python_default_text().replace(from, to)).unwrap_err();
        assert!(matches!(err, Error::Structure(_)), "{to}: {err:?}");
    }
    let err =
        load_text(&with_carom_yaml(&python_default_text()).replace("Blue", "Pink")).unwrap_err();
    assert!(matches!(err, Error::Structure(_)));
}

#[test]
fn bool_fields_are_called_not_checked() {
    // cattrs structures `bool` with `bool(v)`: the string "false" is True, 0 is False.
    let text = python_default_text()
        .replace("  room: true\n", "  room: 0\n")
        .replace("  debug: false\n", "  debug: 'false'\n");
    let s = load_text(&text).unwrap();
    assert!(!s.graphics.room);
    assert!(s.graphics.debug);
}

// ---------------------------------------------------------------------------
// behaviour.json: SettingsProxy on prepared files
// ---------------------------------------------------------------------------

#[test]
fn settings_proxy_scenarios_of_behaviour_json() {
    let behaviour = fixtures::load_json("serialization/config/behaviour.json");
    let scenarios = behaviour["settings"].as_array().unwrap();
    assert_eq!(scenarios.len(), 3);
    for sc in scenarios {
        let name = sc["scenario"].as_str().unwrap();
        let dir = scratch(&format!("proxy_{name}"));
        let path = dir.join("general.yaml");
        let file_after = sc["file_after"].as_str().unwrap();
        let dump_expected = sc["dump_file"].as_str();
        match name {
            "missing" => {}
            "malformed" => std::fs::write(&path, dump_expected.unwrap()).unwrap(),
            "valid_modified" => std::fs::write(&path, file_after).unwrap(),
            other => panic!("unknown scenario {other}"),
        }

        let proxy = SettingsProxy::new(&path);
        // Nothing happens before the first access (D2).
        assert_eq!(path.exists(), name != "missing");
        let graphics = proxy.graphics().unwrap();
        let gameplay = proxy.gameplay().unwrap();
        assert_eq!(graphics.fps, sc["fps"].as_i64().unwrap(), "{name}");
        assert_eq!(
            gameplay.game_type.value(),
            sc["game_type"].as_str().unwrap(),
            "{name}"
        );

        // The file afterwards: Python's, with the carom keys where the port writes the file.
        let expected = if name == "valid_modified" {
            file_after.to_string() // reading does not rewrite a valid file
        } else {
            with_carom_yaml(file_after)
        };
        assert_eq!(read(&path), expected, "{name}");

        let dump = dir.join(".general.yaml");
        match dump_expected {
            Some(text) => assert_eq!(read(&dump), text, "{name}"),
            None => assert!(!dump.exists(), "{name}"),
        }
    }
}

#[test]
fn a_second_malformed_file_replaces_the_dump() {
    let dir = scratch("dump_replaced");
    let path = dir.join("general.yaml");
    std::fs::write(&path, "graphics: 1\n").unwrap();
    SettingsProxy::new(&path).get().unwrap();
    assert_eq!(read(&dir.join(".general.yaml")), "graphics: 1\n");
    std::fs::write(&path, "gameplay: 2\n").unwrap();
    SettingsProxy::new(&path).get().unwrap();
    assert_eq!(read(&dir.join(".general.yaml")), "gameplay: 2\n");
    assert_eq!(Settings::load(&path).unwrap(), Settings::default());
}

#[test]
fn a_python_file_without_carom_keys_is_read_and_rewritten_with_them() {
    let dir = scratch("python_file");
    let path = dir.join("general.yaml");
    std::fs::write(&path, python_default_text()).unwrap();
    let proxy = SettingsProxy::new(&path);
    assert_eq!(proxy.get().unwrap(), Settings::default());
    assert_eq!(read(&path), python_default_text());
    proxy.write(|s| s.graphics.fps = 30).unwrap();
    let text = read(&path);
    assert!(text.contains("  table_style: Tournament\n  cloth: Blue\n"));
    assert!(text.contains("  fps: 30\n"));
}

// ---------------------------------------------------------------------------
// SettingsProxy: cache and write (Q-O22)
// ---------------------------------------------------------------------------

#[test]
fn q_o22_proxy_does_not_see_edits_of_other_processes_until_its_own_write() {
    let dir = scratch("cache");
    let path = dir.join("general.yaml");
    let proxy = SettingsProxy::new(&path);
    assert_eq!(proxy.graphics().unwrap().fps, 45);

    // Another process changes the file; the cache wins.
    let mut other = Settings::default();
    other.graphics.fps = 99;
    other.save(&path).unwrap();
    assert_eq!(proxy.graphics().unwrap().fps, 45);

    // Our own write reads the file (so it sees 99), changes one field, and
    // invalidates the cache.
    proxy.write(|s| s.graphics.hud = false).unwrap();
    let g = proxy.graphics().unwrap();
    assert_eq!(g.fps, 99);
    assert!(!g.hud);
}

#[test]
fn write_saves_the_whole_file_and_returns_the_closure_value() {
    let dir = scratch("write");
    let path = dir.join("general.yaml");
    let proxy = SettingsProxy::new(&path);
    let old = proxy
        .write(|s| {
            let old = s.gameplay.game_type;
            s.gameplay.game_type = GameType::EIGHTBALL;
            old
        })
        .unwrap();
    assert_eq!(old, GameType::NINEBALL);
    assert_eq!(proxy.gameplay().unwrap().game_type, GameType::EIGHTBALL);
    assert_eq!(
        Settings::load(&path).unwrap().gameplay.game_type,
        GameType::EIGHTBALL
    );
}

#[test]
fn q_o22_write_is_not_exception_safe_and_try_write_skips_the_save_on_error() {
    let dir = scratch("exception");
    let path = dir.join("general.yaml");
    let proxy = SettingsProxy::new(&path);
    proxy.get().unwrap();

    let err = proxy
        .try_write(|s| {
            s.graphics.fps = 1;
            Err::<(), _>(Error::Value("boom".into()))
        })
        .unwrap_err();
    assert_eq!(err.python_name(), "ValueError");
    assert_eq!(Settings::load(&path).unwrap().graphics.fps, 45);
    assert_eq!(proxy.graphics().unwrap().fps, 45);

    // A panic in the body also saves nothing and leaves the cache alone.
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = proxy.write(|s| {
            s.graphics.fps = 2;
            panic!("body failed");
        });
    }));
    assert!(caught.is_err());
    assert_eq!(Settings::load(&path).unwrap().graphics.fps, 45);
    assert_eq!(proxy.graphics().unwrap().fps, 45);
}

#[test]
fn proxy_accessors_follow_the_categories() {
    let dir = scratch("accessors");
    let proxy = SettingsProxy::new(dir.join("general.yaml"));
    assert_eq!(proxy.graphics().unwrap(), GraphicsConfig::default());
    assert_eq!(proxy.gameplay().unwrap(), GameplayConfig::default());
    assert_eq!(proxy.system().unwrap(), SystemConfig::default());
    assert_eq!(Settings::_attrs(), ["graphics", "gameplay", "system"]);
}

// ---------------------------------------------------------------------------
// Global settings and paths
// ---------------------------------------------------------------------------

#[test]
fn paths_live_in_the_isolated_directory_and_are_created_lazily() {
    let dir = isolate_config();
    assert_eq!(
        std::env::var_os(testkit::CONFIG_DIR_ENV).map(PathBuf::from),
        Some(dir.clone())
    );
    assert_eq!(paths::config_dir_path(), dir);
    assert_eq!(paths::config_dir(), dir);
    assert!(dir.is_dir());
    let physics = paths::physics_dir();
    assert_eq!(physics, dir.join("physics"));
    assert!(physics.is_dir());
    assert_eq!(paths::general_config(), dir.join("general.yaml"));
}

#[test]
fn default_directory_is_pooltool_rust_never_pooltool() {
    // Without the override: <home>/.config/pooltool_rust. Checked on the pure function of
    // names, without touching the environment of other tests.
    assert_eq!(paths::CONFIG_DIR_NAME, "pooltool_rust");
    let expected = paths::home().join(".config").join("pooltool_rust");
    assert!(!expected.ends_with("pooltool"));
    assert!(expected.starts_with(paths::home()));
}

#[test]
fn global_settings_create_general_yaml_in_the_isolated_directory() {
    let dir = isolate_config();
    let s = settings();
    assert_eq!(s.path, dir.join("general.yaml"));
    assert_eq!(s.graphics().unwrap().fps, 45);
    assert!(dir.join("general.yaml").exists());
    assert!(std::ptr::eq(s, settings()));
}

// ---------------------------------------------------------------------------
// Fields: settings_metadata.json, menus
// ---------------------------------------------------------------------------

macro_rules! check_section {
    ($fixture:expr, $section:expr, $T:ident, $extra:expr) => {{
        let rows = $fixture["sections"][$section].as_array().unwrap();
        let fields = $T::fields();
        assert_eq!(fields.len(), rows.len() + $extra, "{}", $section);
        for (row, f) in rows.iter().zip(fields) {
            let name = row["name"].as_str().unwrap();
            assert_eq!(f.name, name);
            assert_eq!(
                f.field_type.python_name(),
                row["type"].as_str().unwrap(),
                "{name}"
            );
            assert_eq!(f.init, row["init"].as_bool().unwrap(), "{name}");
            assert_eq!(json_value_of(&(f.default)()), row["default"], "{name}");
            match (&f.metadata, &row["metadata"]) {
                (None, Value::Null) => {}
                (Some(m), md) => {
                    assert_eq!(
                        m.display_name,
                        md["display_name"].as_str().unwrap(),
                        "{name}"
                    );
                    assert_eq!(m.description, md["description"].as_str().unwrap(), "{name}");
                    assert_eq!(
                        m.category.value(),
                        md["category"].as_str().unwrap(),
                        "{name}"
                    );
                    assert_eq!(
                        m.display_type.value(),
                        md["display_type"].as_str().unwrap(),
                        "{name}"
                    );
                }
                (None, md) => panic!("{name}: fixture has metadata {md}"),
            }
        }
        &fields[rows.len()..]
    }};
}

#[test]
fn every_field_matches_settings_metadata_json() {
    let fixture = fixtures::load_json("serialization/config/settings_metadata.json");
    assert_eq!(
        fixture["window_height_formula"].as_str().unwrap(),
        "int(window_width / aspect_ratio)"
    );
    // The port has exactly two more graphics fields (D1), at the end.
    let extra = check_section!(fixture, "graphics", GraphicsConfig, 2);
    assert_eq!(
        extra.iter().map(|f| f.name).collect::<Vec<_>>(),
        ["table_style", "cloth"]
    );
    assert!(check_section!(fixture, "gameplay", GameplayConfig, 0).is_empty());
    assert!(check_section!(fixture, "system", SystemConfig, 0).is_empty());
}

#[test]
fn carom_fields_are_dropdowns_with_their_options() {
    let g = GraphicsConfig::fields();
    let style = &g[12];
    let cloth = &g[13];
    let (sm, cm) = (style.metadata.unwrap(), cloth.metadata.unwrap());
    assert_eq!(sm.display_name, "Carom Table");
    assert_eq!(
        sm.description,
        "Style of the carom table used for three-cushion and sum to three."
    );
    assert_eq!(cm.display_name, "Carom Cloth");
    assert_eq!(cm.description, "Cloth color of the carom table.");
    for m in [sm, cm] {
        assert_eq!(m.display_type, DisplayType::DROPDOWN);
        assert_eq!(m.category, SettingsCategory::GRAPHICS);
    }
    assert_eq!(
        (style.options)(),
        [
            "Tournament",
            "Black ash, fluted legs",
            "Anthracite curved apron",
            "Black frame, V legs"
        ]
    );
    assert_eq!((cloth.options)(), ["Blue", "Green", "Grey"]);
    assert_eq!(
        TableStyle::ALL
            .iter()
            .map(|s| s.asset_id())
            .collect::<Vec<_>>(),
        [
            "tournament",
            "black_ash_fluted",
            "anthracite_curved",
            "black_frame_v_legs"
        ]
    );
    assert_eq!(
        Cloth::ALL.iter().map(|c| c.id()).collect::<Vec<_>>(),
        ["blue", "green", "grey"]
    );
}

#[test]
fn menu_elements_of_gui_md_1_6() {
    // Graphics menu: every non-NONE field in declaration order (gui.md 1.6), then
    // the two carom dropdowns of D1.
    let shown: Vec<&str> = GraphicsConfig::fields()
        .iter()
        .filter(|f| f.metadata.unwrap().display_type != DisplayType::NONE)
        .map(|f| f.metadata.unwrap().display_name)
        .collect();
    assert_eq!(
        shown,
        [
            "Room",
            "Floor",
            "Table",
            "Environment Shadows",
            "Advanced Shader",
            "Lighting",
            "Physically-Based Rendering",
            "Debug Visualizations",
            "Frame Rate",
            "HUD Elements",
            "Carom Table",
            "Carom Cloth"
        ]
    );
    // Game setup menu: four elements, `cue_collision` hidden.
    let shown: Vec<&str> = GameplayConfig::fields()
        .iter()
        .filter(|f| f.metadata.unwrap().display_type != DisplayType::NONE)
        .map(|f| f.metadata.unwrap().display_name)
        .collect();
    assert_eq!(shown, ["Game Type", "Table", "Enforce Rules", "3D Physics"]);
    // Dropdown options are the enum values in enum order.
    let game_type = &GameplayConfig::fields()[0];
    assert_eq!(
        (game_type.options)(),
        [
            "Eight Ball",
            "Nine Ball",
            "Three Cushion",
            "Snooker",
            "Sum to Three"
        ]
    );
    let table_name = &GameplayConfig::fields()[1];
    assert_eq!(
        (table_name.options)(),
        TableName::ALL.iter().map(|t| t.value()).collect::<Vec<_>>()
    );
}

#[test]
fn field_getters_and_setters_work_for_every_field() {
    fn exercise<T: Default + 'static>(fields: &'static [pooltool::config::FieldMeta<T>]) {
        let mut cfg = T::default();
        for f in fields {
            assert_eq!((f.get)(&cfg), (f.default)(), "{}", f.name);
            let other = match f.field_type {
                FieldType::Bool => match (f.default)() {
                    SettingValue::Bool(b) => SettingValue::Bool(!b),
                    _ => unreachable!(),
                },
                FieldType::Int => SettingValue::Int(7),
                FieldType::Float => SettingValue::Float(2.5),
                FieldType::Enum(_) => SettingValue::Str((f.options)().last().unwrap().to_string()),
            };
            (f.set)(&mut cfg, other.clone()).unwrap();
            assert_eq!((f.get)(&cfg), other, "{}", f.name);
            // Wrong type and unknown enum value are errors, and leave the field alone.
            let wrong = match f.field_type {
                FieldType::Bool | FieldType::Int | FieldType::Float => {
                    SettingValue::Str("x".into())
                }
                FieldType::Enum(_) => SettingValue::Bool(true),
            };
            assert!((f.set)(&mut cfg, wrong).is_err(), "{}", f.name);
            if matches!(f.field_type, FieldType::Enum(_)) {
                assert!((f.set)(&mut cfg, SettingValue::Str("nope".into())).is_err());
            }
            assert_eq!((f.get)(&cfg), other, "{}", f.name);
        }
    }
    exercise(GraphicsConfig::fields());
    exercise(GameplayConfig::fields());
    exercise(SystemConfig::fields());
}

#[test]
fn fields_cover_every_struct_field_exactly_once() {
    // A setter for each field changes the struct, so the table cannot silently
    // miss one: compare the whole struct against a hand-built one.
    let mut g = GraphicsConfig::default();
    for f in GraphicsConfig::fields() {
        let v = match (f.get)(&g) {
            SettingValue::Bool(b) => SettingValue::Bool(!b),
            SettingValue::Int(i) => SettingValue::Int(i + 1),
            SettingValue::Str(_) => SettingValue::Str((f.options)()[1].to_string()),
            other => other,
        };
        (f.set)(&mut g, v).unwrap();
    }
    assert_eq!(
        g,
        GraphicsConfig {
            room: false,
            floor: false,
            table: false,
            shadows: true,
            shader: false,
            lights: false,
            max_lights: 14,
            physical_based_rendering: true,
            debug: true,
            fps: 46,
            fps_inactive: 6,
            hud: false,
            table_style: TableStyle::BLACK_ASH_FLUTED,
            cloth: Cloth::GREEN,
        }
    );
}

// ---------------------------------------------------------------------------
// SystemConfig
// ---------------------------------------------------------------------------

#[test]
fn window_height_truncates() {
    let mut s = SystemConfig::default();
    assert_eq!(s.window_height(), 875); // 1400 / 1.6 = 875.0
    s.window_width = 1000;
    assert_eq!(s.window_height(), 625);
    s.window_width = 1001;
    assert_eq!(s.window_height(), 625); // 625.625 -> 625
    s.window_width = 1919;
    assert_eq!(s.window_height(), 1199); // 1199.375 -> 1199
}

#[test]
fn apply_settings_lines_of_panda_prc() {
    let mut s = SystemConfig::default();
    assert_eq!(
        s.apply_settings(),
        [
            "show-frame-rate-meter #t",
            "win-size 1400 875",
            "fullscreen #f",
            "sync-video #f",
            "gl-check-errors #f",
            "gl-version 3 2",
        ]
    );
    s.show_frame_rate = false;
    s.sync_video = true;
    s.gl_check_errors = true;
    s.window_width = 1920;
    s.gl_version_major = 4;
    s.gl_version_minor = 1;
    let settings = Settings {
        system: s,
        ..Settings::default()
    };
    assert_eq!(
        settings.apply_panda_settings(),
        [
            "show-frame-rate-meter #f",
            "win-size 1920 1200",
            "fullscreen #f",
            "sync-video #t",
            "gl-check-errors #t",
            "gl-version 4 1",
        ]
    );
}

#[test]
fn defaults_are_the_documented_ones() {
    let g = GraphicsConfig::default();
    assert_eq!((g.fps, g.fps_inactive, g.max_lights), (45, 5, 13));
    assert_eq!(g.table_style, TableStyle::TOURNAMENT);
    assert_eq!(g.cloth, Cloth::BLUE);
    let p = GameplayConfig::default();
    assert_eq!(p.game_type, GameType::NINEBALL);
    assert_eq!(p.table_name, TableName::SEVEN_FOOT_SHOWOOD);
    assert!(p.cue_collision && !p.enforce_rules && !p.three_dimensional);
    assert_eq!(SystemConfig::default().aspect_ratio, 1.6);
}

#[test]
fn enum_values_and_categories() {
    assert_eq!(
        SettingsCategory::ALL
            .iter()
            .map(|c| c.value())
            .collect::<Vec<_>>(),
        ["graphics", "gameplay", "system"]
    );
    assert_eq!(
        DisplayType::ALL
            .iter()
            .map(|c| c.value())
            .collect::<Vec<_>>(),
        ["none", "checkbox", "dropdown", "integer", "float", "string"]
    );
    assert_eq!(
        TableStyle::from_value("Tournament").unwrap(),
        TableStyle::TOURNAMENT
    );
    assert!(TableStyle::from_value("tournament").is_err());
}
