//! Writes the carom table models.
//!
//! Usage: `build-carom-tables [--out <models dir>] [--only <style id>]...`
//!
//! The default output directory is `assets/models` (run it from the workspace root). For each
//! style it writes `table/carom_<id>/carom_<id>.glb` below it.

use std::path::PathBuf;
use std::process::ExitCode;

use carom_tables::style::styles;
use carom_tables::textures::Sources;
use carom_tables::{generate_glb, model_relative_path};

fn main() -> ExitCode {
    let mut out = PathBuf::from("assets/models");
    let mut only: Vec<String> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => match args.next() {
                Some(dir) => out = PathBuf::from(dir),
                None => return usage("--out needs a directory"),
            },
            "--only" => match args.next() {
                Some(id) => only.push(id),
                None => return usage("--only needs a style id"),
            },
            "-h" | "--help" => return usage(""),
            other => return usage(&format!("unknown argument {other}")),
        }
    }
    let all = styles();
    for id in &only {
        if !all.iter().any(|s| s.id == id) {
            return usage(&format!("unknown style {id}"));
        }
    }
    let sources = Sources::load();
    for style in all {
        if !only.is_empty() && !only.iter().any(|id| id == style.id) {
            continue;
        }
        let build = carom_tables::build_style(&style);
        let bytes = generate_glb(&style, &sources);
        let path = out.join(model_relative_path(&style));
        if let Some(dir) = path.parent()
            && let Err(error) = std::fs::create_dir_all(dir)
        {
            eprintln!("cannot create {}: {error}", dir.display());
            return ExitCode::FAILURE;
        }
        if let Err(error) = std::fs::write(&path, &bytes) {
            eprintln!("cannot write {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
        println!(
            "{}: {} bytes ({:.2} MB), {} triangles, outer frame {:.1} x {:.1} cm",
            path.display(),
            bytes.len(),
            bytes.len() as f64 / 1e6,
            build.mesh.num_triangles(),
            build.outer.1.x - build.outer.0.x,
            build.outer.1.y - build.outer.0.y,
        );
    }
    ExitCode::SUCCESS
}

fn usage(message: &str) -> ExitCode {
    if !message.is_empty() {
        eprintln!("{message}");
    }
    eprintln!("usage: build-carom-tables [--out <models dir>] [--only <style id>]...");
    if message.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
