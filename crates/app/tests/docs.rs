//! The documentation for developers and agents, kept true and short: the code map is made from
//! the code, the paths the documents name exist, and `AGENTS.md`, which every agent reads, has
//! a limit.

use std::fs;
use std::path::{Path, PathBuf};

const MAP: &str = "docs/MAP.md";
/// Set it to write the map instead of checking it.
const UPDATE: &str = "UPDATE_MAP";
/// The longest description in the map: one line that can be taken in at a glance.
const MAX_DESCRIPTION: usize = 120;
const MAX_AGENTS_LINES: usize = 100;

/// The documents whose paths are checked. The user guide isn't among them: it names files of
/// made-up projects.
const DOCUMENTS: &[&str] = &[
    "AGENTS.md",
    "CONTRIBUTING.md",
    "docs/ARCHITECTURE.md",
    MAP,
    "video/video_generation.md",
];
/// The folders a path from the repository's root starts with.
const ROOTS: &[&str] = &[
    ".github/",
    "crates/",
    "docs/",
    "packaging/",
    "script/",
    "vendor/",
    "video/",
];
/// Made by a build, so not in a fresh checkout.
const BUILT: &[&str] = &["docs/_build"];

#[test]
fn the_map_matches_the_code() {
    let mut problems = Vec::new();
    let map = map(&mut problems);
    assert!(problems.is_empty(), "\n{}\n", problems.join("\n"));
    if std::env::var_os(UPDATE).is_some() {
        fs::write(root().join(MAP), map).expect("write the map");
        return;
    }
    let saved = fs::read_to_string(root().join(MAP)).unwrap_or_default();
    assert!(
        saved.replace("\r\n", "\n") == map,
        "{MAP} is out of date (it is made from the code, not written). Update it with:\n\n    \
         {UPDATE}=1 cargo test -p pistachio --test docs\n"
    );
}

#[test]
fn documents_name_files_that_exist() {
    let mut problems = Vec::new();
    for document in DOCUMENTS {
        let text = fs::read_to_string(root().join(document)).expect(document);
        for (index, line) in text.lines().enumerate() {
            for problem in wrong_paths(line, Path::new(document)) {
                problems.push(format!("{document}:{}: {problem}", index + 1));
            }
        }
    }
    assert!(problems.is_empty(), "\n{}\n", problems.join("\n"));
}

#[test]
fn agents_md_stays_short() {
    let text = fs::read_to_string(root().join("AGENTS.md")).expect("AGENTS.md");
    let lines = text.lines().count();
    assert!(
        lines <= MAX_AGENTS_LINES,
        "AGENTS.md has {lines} lines, {MAX_AGENTS_LINES} at most: every agent reads all of it, \
         every time. Shorten or remove something that matters less, or say it where it is needed."
    );
}

#[test]
fn wrong_paths_are_found() {
    let wrong = |line| wrong_paths(line, Path::new("docs/ARCHITECTURE.md")).len();
    for fine in [
        "see `crates/app/src/main.rs`, `crates/app/src/main.rs:12` and `docs/`",
        "a module is `<name>/mod.rs`, its tests in `tests.rs`",
        "run `script/release.sh <version> --docs-review <file>`",
        "open `docs/_build/html/index.html`",
        "[the map](MAP.md#crates), [pi](https://pi.dev), [above](#layout)",
    ] {
        assert_eq!(wrong(fine), 0, "{fine}");
    }
    for stale in [
        "see `crates/app/src/gone.rs`",
        "script/gone.sh <folder>",
        "see `app/src/main.rs`",
        "[gone](GONE.md)",
    ] {
        assert_eq!(wrong(stale), 1, "{stale}");
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The map as the code has it now: a line for each crate and each folder of the app crate.
fn map(problems: &mut Vec<String>) -> String {
    let mut map = format!(
        "# Code map\n\n\
         Made from the code; don't edit it. Change the `description` in a crate's `Cargo.toml`, \
         or the first\nparagraph of a folder's `mod.rs`, and run \
         `{UPDATE}=1 cargo test -p pistachio --test docs`.\n\n## Crates (`crates/`)\n\n"
    );
    for (name, folder) in folders(&root().join("crates")) {
        let manifest = fs::read_to_string(folder.join("Cargo.toml")).unwrap_or_default();
        let description = manifest
            .lines()
            .find_map(|line| line.strip_prefix("description = \"")?.strip_suffix('"'))
            .unwrap_or_default();
        let place = format!("the description in crates/{name}/Cargo.toml");
        map.push_str(&entry(&name, description, &place, problems));
    }
    map.push_str("\n## The app (`crates/app/src/`)\n\n");
    for (name, folder) in folders(&root().join("crates/app/src")) {
        let module = fs::read_to_string(folder.join("mod.rs")).unwrap_or_default();
        let first: Vec<&str> = module
            .lines()
            .map_while(|line| line.strip_prefix("//! "))
            .collect();
        let place = format!("the first paragraph of crates/app/src/{name}/mod.rs");
        map.push_str(&entry(&name, &first.join(" "), &place, problems));
    }
    map
}

/// One line of the map. A missing or long description is a problem.
fn entry(name: &str, description: &str, place: &str, problems: &mut Vec<String>) -> String {
    let length = description.chars().count();
    if length == 0 {
        problems.push(format!(
            "{place} is missing: say in one line what it is for"
        ));
    } else if length > MAX_DESCRIPTION {
        problems.push(format!(
            "{place} has {length} characters, {MAX_DESCRIPTION} at most: say what it is for in \
             one line, and the rest below it"
        ));
    }
    format!("- `{name}/`: {}\n", description.trim_end_matches('.'))
}

/// The folders in `parent`, by name.
fn folders(parent: &Path) -> Vec<(String, PathBuf)> {
    let mut folders: Vec<_> = fs::read_dir(parent)
        .expect("a folder")
        .map(|entry| entry.expect("its entry").path())
        .filter(|path| path.is_dir())
        .map(|path| {
            let name = path.file_name().expect("a name").to_string_lossy();
            (name.into_owned(), path.clone())
        })
        .filter(|(name, _)| !name.starts_with('.'))
        .collect();
    folders.sort();
    folders
}

/// What is wrong with the paths in a line of `document`: those from the repository's root and
/// the links must exist, and a source file is named from the root, so that it can be checked.
fn wrong_paths(line: &str, document: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let is_path = |c: char| c.is_alphanumeric() || "/._-<>*…{}~$".contains(c);
    for word in line.split(|c| !is_path(c)) {
        let path = word.trim_end_matches(['.', '…']);
        // Patterns and placeholders name no one file.
        if path.contains(['<', '>', '*', '…', '{', '$', '~']) {
            continue;
        }
        if ROOTS.iter().any(|root| path.starts_with(root)) {
            if !BUILT.iter().any(|built| path.starts_with(built)) && !root().join(path).exists() {
                problems.push(format!("{path} doesn't exist"));
            }
        } else if path.contains('/')
            && Path::new(path)
                .extension()
                .is_some_and(|extension| extension == "rs")
        {
            problems.push(format!("write {path} from the root (crates/…)"));
        }
    }
    let folder = root().join(document.parent().unwrap_or(Path::new("")));
    for rest in line.split("](").skip(1) {
        let link = rest.split([')', '#', ' ']).next().unwrap_or_default();
        // Links from the root are found above.
        let seen = ROOTS.iter().any(|root| link.starts_with(root));
        if !link.is_empty() && !link.contains("://") && !seen && !folder.join(link).exists() {
            problems.push(format!("the link to {link} leads nowhere"));
        }
    }
    problems
}
