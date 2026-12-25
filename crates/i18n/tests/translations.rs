//! Every text of the interface goes through `tr!`, and every language has all of them.
//!
//! The sources of every crate are read as Rust, so code for other systems (`cfg`) is covered too.

#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use i18n::Language;
use proc_macro2::{TokenStream, TokenTree};
use syn::visit::{self, Visit};

/// Calls that put their text on screen as it is.
const SHOWN: &[&str] = &[
    "about",
    "accessibility_label",
    "aria_label",
    "child",
    "description",
    "label",
    "ok_text",
    "placeholder",
    "title",
    "tooltip",
];

/// Names, which are the same in every language.
const NAMES: &[&str] = &[
    "API",
    "GB",
    "Google Drive",
    "ID",
    "OK",
    "Pistachio",
    "SSH",
    "Sculta",
    "SearXNG",
    "mcp.json",
    "pi",
];

/// Parts of the app that no one uses it with: the demo player and the benchmark.
const NOT_CHECKED: &[&str] = &["app/src/demo/", "app/src/window/scripted.rs"];

#[derive(Default)]
struct Texts {
    file: String,
    /// The texts of `tr!` and `mark!`, and where each is.
    keys: BTreeMap<String, String>,
    /// Texts shown without them.
    plain: Vec<String>,
}

impl Texts {
    /// The texts of `tr!` and `mark!` in the arguments of other macros.
    fn in_tokens(&mut self, tokens: TokenStream) {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        for (ix, token) in tokens.iter().enumerate() {
            let TokenTree::Group(group) = token else {
                continue;
            };
            let named = |name: &str| {
                ix > 1 && tokens[ix - 1].to_string() == "!" && tokens[ix - 2].to_string() == *name
            };
            if named("tr") || named("mark") {
                self.key(group.stream());
            } else {
                self.in_tokens(group.stream());
            }
        }
    }

    fn key(&mut self, tokens: TokenStream) {
        let mut tokens = tokens.into_iter().peekable();
        if let Some(TokenTree::Literal(text)) = tokens.next()
            && let Ok(text) = syn::parse_str::<syn::LitStr>(&text.to_string())
        {
            let mut key = text.value();
            if tokens.next_if(|next| next.to_string() == "in").is_some()
                && let Some(context) = tokens.next()
            {
                let context: syn::LitStr = syn::parse_str(&context.to_string()).unwrap();
                key = format!("{key}|{}", context.value());
            }
            self.keys.entry(key).or_insert_with(|| self.file.clone());
        }
        // Its values can have texts of their own.
        self.in_tokens(tokens.collect());
    }

    fn shown(&mut self, call: &str, argument: &syn::Expr) {
        let text = match argument {
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(text),
                ..
            }) => text.value(),
            syn::Expr::Macro(call) if call.mac.path.is_ident("format") => {
                match call.mac.tokens.clone().into_iter().next() {
                    Some(TokenTree::Literal(text)) => text.to_string(),
                    _ => return,
                }
            }
            _ => return,
        };
        if has_words(&text) && !text.contains("/skill:") && !NAMES.contains(&text.as_str()) {
            self.plain.push(format!("{}: .{call}({text:?})", self.file));
        }
    }
}

/// Whether `text` has a word next to its values.
fn has_words(text: &str) -> bool {
    let mut inside = 0;
    let rest: String = text
        .chars()
        .filter(|c| {
            match c {
                '{' => inside += 1,
                '}' => inside -= 1,
                _ => {}
            }
            inside == 0
        })
        .collect();
    let units = ["KB", "MB", "GB", "Pistachio", "macOS", "s"];
    rest.split(|c: char| !c.is_alphabetic())
        .any(|word| word.chars().count() > 1 && !units.contains(&word))
}

fn for_tests(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|attribute| match &attribute.meta {
        syn::Meta::Path(path) => path.segments.last().is_some_and(|s| s.ident == "test"),
        syn::Meta::List(list) => {
            list.path.segments.last().is_some_and(|s| s.ident == "test")
                || list.path.is_ident("cfg") && list.tokens.to_string().contains("test")
        }
        syn::Meta::NameValue(_) => false,
    })
}

impl<'ast> Visit<'ast> for Texts {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !for_tests(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !for_tests(&item.attrs) {
            visit::visit_item_fn(self, item);
        }
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let name = call.method.to_string();
        if SHOWN.contains(&name.as_str())
            && let Some(argument) = call.args.first()
        {
            self.shown(&name, argument);
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, call: &'ast syn::Macro) {
        let is = |name: &str| call.path.segments.last().is_some_and(|s| s.ident == name);
        if is("tr") || is("mark") {
            self.key(call.tokens.clone());
        } else {
            self.in_tokens(call.tokens.clone());
        }
    }
}

fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

/// The texts of every crate but this one.
fn texts() -> Texts {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for entry in fs::read_dir(crates).unwrap() {
        let folder = entry.unwrap().path();
        let own = folder
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("i18n"));
        if !own && folder.join("src").is_dir() {
            sources(&folder.join("src"), &mut files);
        }
    }
    files.sort();
    let mut texts = Texts::default();
    for path in files {
        let file = path.strip_prefix(crates).unwrap().to_string_lossy();
        let file = file.replace('\\', "/");
        let name = file.rsplit('/').next().unwrap_or_default();
        if name.ends_with("tests.rs")
            || name == "testing.rs"
            || file.contains("/tests/")
            || NOT_CHECKED.iter().any(|part| file.starts_with(part))
        {
            continue;
        }
        texts.file.clone_from(&file);
        let source = fs::read_to_string(&path).unwrap();
        texts.visit_file(&syn::parse_file(&source).unwrap());
    }
    texts
}

fn translations(language: Language) -> BTreeMap<String, String> {
    serde_json::from_str(language.source().unwrap()).unwrap()
}

fn others() -> impl Iterator<Item = Language> {
    Language::ALL
        .into_iter()
        .filter(|language| *language != Language::English)
}

#[test]
fn every_text_goes_through_tr() {
    let plain = texts().plain;
    assert!(
        plain.is_empty(),
        "these are shown in English in every language: write them with `tr!` (or, for a name, add \
         it to NAMES):\n{}",
        plain.join("\n")
    );
}

#[test]
fn every_language_has_every_text() {
    let keys = texts().keys;
    let mut problems = Vec::new();
    for language in others() {
        let file = format!("locales/{}.json", language.id());
        let translations = translations(language);
        for (key, source) in &keys {
            if !translations.contains_key(key) {
                problems.push(format!("{file} lacks {key:?} ({source})"));
            }
        }
        for key in translations.keys().filter(|key| !keys.contains_key(*key)) {
            problems.push(format!("{file} has {key:?}, which the code no longer has"));
        }
    }
    let count = problems.len();
    problems.truncate(60);
    assert!(
        count == 0,
        "{count} differences between the code and the translations:\n{}",
        problems.join("\n")
    );
}

#[test]
fn translations_keep_the_values_and_the_spaces_at_the_ends() {
    let mut problems = Vec::new();
    for language in others() {
        for (key, text) in translations(language) {
            let names = |text: &str| i18n::values(text).into_iter().collect::<BTreeSet<_>>();
            let ends = |text: &str| (text.starts_with(' '), text.ends_with(' '));
            // Languages without spaces between sentences leave them out.
            let spaced = !matches!(language, Language::Japanese | Language::Chinese);
            if names(&key) != names(&text)
                || text.trim().is_empty()
                || spaced && ends(&key) != ends(&text)
            {
                problems.push(format!("{}: {key:?} is {text:?}", language.id()));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A text runs in the direction of its first letter, so an Arabic one that starts with a name or
/// a value starts with a right-to-left mark. (A part that follows another text needs none.)
#[test]
fn arabic_texts_run_from_the_right() {
    const MARK: char = '\u{200f}';
    let arabic = |c: char| ('\u{600}'..='\u{6ff}').contains(&c);
    let wrong: Vec<String> = translations(Language::Arabic)
        .into_values()
        .filter(|text| text.contains(arabic) && !text.starts_with([MARK, ' ']))
        .filter(|text| {
            let first = text.replace("{{", "").replace("}}", "");
            !first
                .chars()
                .find(|c| *c == '{' || c.is_alphabetic())
                .is_some_and(arabic)
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "start these with U+200F:\n{}",
        wrong.join("\n")
    );
}
