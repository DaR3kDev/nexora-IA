//! Keeps the areas in order: each one uses only those before it, so the logic can be
//! understood, tested and changed without the window. AGENTS.md explains the layers.

use std::fs;
use std::path::{Path, PathBuf};

/// From the base to the window.
const LAYERS: [&str; 6] = ["infra", "system", "ai", "video", "social", "app"];
/// Of the window: the logic below `app` gives data and does not draw or tell anything.
const WINDOW: [&str; 6] = ["Ui", "Bindings", "Action", "AppState", "Toast", "Place"];

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files(&path));
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
    found
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
}

/// The code without comments, so that they can name anything.
fn code(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap();
    let lines = text.lines().filter(|l| !l.trim_start().starts_with("//"));
    lines.collect::<Vec<_>>().join("\n")
}

/// The areas named in `crate::area` or `crate::{area, …}`.
fn used(code: &str) -> Vec<&str> {
    let mut areas = Vec::new();
    for after in code.split("crate::").skip(1) {
        let names = match after.strip_prefix('{') {
            Some(group) => group.split(';').next().unwrap_or_default(),
            None => words(after).next().unwrap_or_default(),
        };
        areas.extend(words(names).filter(|w| LAYERS.contains(w)));
    }
    areas
}

#[test]
fn each_area_uses_only_the_ones_below() {
    let mut wrong = Vec::new();
    for (level, area) in LAYERS.iter().enumerate() {
        for file in files(&root().join("src").join(area)) {
            for other in used(&code(&file)) {
                if LAYERS.iter().position(|l| *l == other) > Some(level) {
                    wrong.push(format!("{} usa {other}", file.display()));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn only_app_knows_the_window() {
    let mut wrong = Vec::new();
    for area in LAYERS.iter().filter(|a| **a != "app") {
        for file in files(&root().join("src").join(area)) {
            let code = code(&file);
            for after in code.split("nexora_ui::").skip(1) {
                let names = match after.strip_prefix('{') {
                    Some(group) => group.split('}').next().unwrap_or_default(),
                    None => words(after).next().unwrap_or_default(),
                };
                for name in words(names).filter(|w| WINDOW.contains(w)) {
                    wrong.push(format!("{} usa {name}", file.display()));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn code_lives_in_its_area() {
    for (dir, allowed) in [
        ("src", &["main.rs"][..]),
        ("ui/src", &["lib.rs", "state.rs"]),
    ] {
        for entry in fs::read_dir(root().join(dir)).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(
                entry.path().is_dir() || allowed.contains(&name.as_str()),
                "{dir}/{name} debe ir en la carpeta de su área"
            );
        }
    }
}

/// Every page of the window has its logic in a module with the same name.
#[test]
fn every_page_has_its_logic() {
    let pages = root().join("src/app/pages");
    for entry in fs::read_dir(root().join("ui/src/pages")).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".rs") && name != "mod.rs" {
            assert!(pages.join(&name).is_file(), "falta src/app/pages/{name}");
        }
    }
}
