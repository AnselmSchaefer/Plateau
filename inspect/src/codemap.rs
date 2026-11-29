//! The code map, made from the code (`inspect/gen.sh`), never written by hand: the workspace's
//! crates and which uses which (`cargo metadata`); each crate's modules, what each says it is, and
//! its types and functions with where they are (rustdoc JSON, or the sources if there is none);
//! which modules each uses (its `use` lines); the spans the engine's traces are made of and where
//! each is opened (`info_span!` in the sources); each concept of `ARCHITECTURE.md`'s glossary placed
//! on its module; and which layer (SDF or scene) a module belongs to, as `ARCHITECTURE.md` says.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// A workspace crate: its package name, the name code uses it by, and its folder (from the root).
#[derive(Clone, Debug)]
pub struct Crate {
    pub package: String,
    pub ident: String,
    pub folder: String,
    pub uses: Vec<String>,
}

/// The workspace's own crates, from `cargo metadata --format-version 1 --no-deps`.
pub fn crates_of(metadata: &Value, root: &Path) -> Vec<Crate> {
    let packages = metadata["packages"].as_array().cloned().unwrap_or_default();
    let names: BTreeSet<String> = packages.iter().filter_map(|p| p["name"].as_str().map(str::to_string)).collect();
    let mut out = Vec::new();
    for p in &packages {
        let package = p["name"].as_str().unwrap_or_default().to_string();
        let manifest = PathBuf::from(p["manifest_path"].as_str().unwrap_or_default());
        let folder = manifest.parent().and_then(|d| d.strip_prefix(root).ok()).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        // The library's name if it has one, else its first binary's: what its rustdoc is named.
        let targets = p["targets"].as_array().cloned().unwrap_or_default();
        let lib = targets.iter().find(|t| t["kind"].as_array().is_some_and(|k| k.iter().any(|k| k == "lib" || k == "cdylib" || k == "rlib")));
        let target = lib.or_else(|| targets.iter().find(|t| t["kind"].as_array().is_some_and(|k| k.iter().any(|k| k == "bin"))));
        let ident = target.and_then(|t| t["name"].as_str()).unwrap_or(&package).replace('-', "_");
        let uses = p["dependencies"]
            .as_array()
            // What it is built with, not what its tests or build script use.
            .map(|d| d.iter().filter(|d| d["kind"].is_null()).filter_map(|d| d["name"].as_str()).filter(|n| names.contains(*n)).map(str::to_string).collect())
            .unwrap_or_default();
        out.push(Crate { package, ident, folder, uses });
    }
    out.sort_by(|a, b| a.package.cmp(&b.package));
    out
}

/// The first sentence of a doc comment's text.
pub fn first_sentence(doc: &str) -> String {
    let para = doc.split("\n\n").next().unwrap_or_default();
    let joined = para.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = joined.find(". ").map_or(joined.len(), |i| i + 1);
    joined[..end].trim().to_string()
}

/// The text of a file's first comment (`//!`, `///` or `//` lines), joined.
fn first_comment(text: &str) -> String {
    let mut words = Vec::new();
    for line in text.lines() {
        let t = line.trim_start();
        match ["//!", "///", "//"].iter().find_map(|p| t.strip_prefix(p)) {
            Some(b) if b.trim().is_empty() && !words.is_empty() => break,
            Some(b) => words.push(b.trim().to_string()),
            None if words.is_empty() && t.is_empty() => continue,
            None => break,
        }
    }
    words.join(" ")
}

/// Every `.rs` file under `src`, sorted, as (module path below the crate, file).
fn source_modules(src: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![src.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path.strip_prefix(src).unwrap().with_extension("");
                let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
                let name = match parts.last().map(String::as_str) {
                    Some("mod") => parts[..parts.len() - 1].join("::"),
                    Some("lib") | Some("main") if parts.len() == 1 => String::new(),
                    _ => parts.join("::"),
                };
                out.push((name, path));
            }
        }
    }
    out.sort();
    out
}

/// The module path of `below` in `ident` (`plateau_engine`, `edit` → `plateau_engine::edit`).
fn path_in(ident: &str, below: &str) -> String {
    if below.is_empty() { ident.to_string() } else { format!("{ident}::{below}") }
}

/// Which top modules `text` (of the module `me` in `krate`) uses: of its own crate (`crate::x`,
/// `super::x`, a sibling named by its path, `use crate::{a, b}`), and of the other crates (`ident::x`).
fn uses_of(text: &str, krate: &Crate, own: &BTreeSet<String>, me: &str, crates: &[Crate]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let code: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
    let word = |s: &str| s.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect::<String>();
    let ident_char = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let own_use = |m: String, found: &mut BTreeSet<String>| {
        if own.contains(&m) && m != me {
            found.insert(path_in(&krate.ident, &m));
        }
    };
    for (i, _) in code.match_indices("crate::") {
        if code[..i].chars().last().is_some_and(ident_char) {
            continue;
        }
        let rest = &code[i + 7..];
        if let Some(list) = rest.strip_prefix('{') {
            for item in list[..list.find('}').unwrap_or(0)].split(',') {
                own_use(word(item.trim()), &mut found);
            }
        } else {
            own_use(word(rest), &mut found);
        }
    }
    for m in own {
        if m == me || m.is_empty() {
            continue;
        }
        let pat = format!("{m}::");
        if code.match_indices(&pat).any(|(i, _)| !code[..i].chars().last().is_some_and(|c| ident_char(c) || c == ':')) {
            found.insert(path_in(&krate.ident, m));
        }
    }
    for other in crates.iter().filter(|c| c.ident != krate.ident) {
        for (i, _) in code.match_indices(&format!("{}::", other.ident)) {
            if code[..i].chars().last().is_some_and(ident_char) {
                continue;
            }
            let rest = &code[i + other.ident.len() + 2..];
            let names: Vec<String> = match rest.strip_prefix('{') {
                Some(list) => list[..list.find('}').unwrap_or(0)].split(',').map(|s| word(s.trim())).collect(),
                None => vec![word(rest)],
            };
            for m in names {
                // A module (lower case); an item at the crate's root counts as the crate itself.
                let m = if m.chars().next().is_some_and(|c| c.is_ascii_lowercase()) { path_in(&other.ident, &m) } else { other.ident.clone() };
                found.insert(m);
            }
        }
    }
    found
}

/// A module of the map.
#[derive(Clone, Debug, Default)]
struct Module {
    path: String,
    krate: String,
    file: String,
    doc: String,
    uses: BTreeSet<String>,
    layers: BTreeSet<String>,
}

/// An item of the map: a type, trait, function, constant or macro, with where it is.
#[derive(Clone, Debug)]
struct Item {
    path: String,
    module: String,
    kind: String,
    file: String,
    line: u64,
    doc: String,
}

/// The modules and items of a crate from its rustdoc JSON (made with private items): the module
/// tree from its root, and the items each module holds directly.
fn from_rustdoc(doc: &Value, krate: &Crate, modules: &mut BTreeMap<String, Module>, items: &mut Vec<Item>) {
    let index = &doc["index"];
    let get = |id: &Value| -> Option<&Value> {
        let key = match id {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            _ => return None,
        };
        index.get(key)
    };
    let mut stack: Vec<(Value, String)> = vec![(doc["root"].clone(), krate.ident.clone())];
    while let Some((id, path)) = stack.pop() {
        let Some(m) = get(&id) else { continue };
        let entry = modules.entry(path.clone()).or_insert_with(|| Module { path: path.clone(), krate: krate.package.clone(), ..Module::default() });
        entry.file = m["span"]["filename"].as_str().unwrap_or_default().to_string();
        entry.doc = first_sentence(m["docs"].as_str().unwrap_or_default());
        for child in m["inner"]["module"]["items"].as_array().cloned().unwrap_or_default() {
            let Some(c) = get(&child) else { continue };
            if c["crate_id"].as_u64() != Some(0) {
                continue;
            }
            let Some(name) = c["name"].as_str() else { continue };
            let Some(kind) = c["inner"].as_object().and_then(|o| o.keys().next()).cloned() else { continue };
            match kind.as_str() {
                "module" => stack.push((child.clone(), format!("{path}::{name}"))),
                "struct" | "enum" | "trait" | "type_alias" | "function" | "constant" | "static" | "macro" | "union" => items.push(Item {
                    path: format!("{path}::{name}"),
                    module: path.clone(),
                    kind,
                    file: c["span"]["filename"].as_str().unwrap_or_default().to_string(),
                    line: c["span"]["begin"][0].as_u64().unwrap_or_default(),
                    doc: first_sentence(c["docs"].as_str().unwrap_or_default()),
                }),
                _ => {}
            }
        }
    }
}

/// The glossary's rows (`## Words`: word, meaning, where) and the two layers' bullets.
fn glossary(architecture: &str) -> Vec<(String, String, Vec<String>)> {
    let mut out = Vec::new();
    let mut in_words = false;
    for line in architecture.lines() {
        if line.starts_with("## ") {
            in_words = line.trim() == "## Words";
            continue;
        }
        if !in_words || !line.starts_with('|') || line.starts_with("|---") {
            continue;
        }
        let cells: Vec<&str> = line.trim().trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() < 3 || cells[0] == "Word" {
            continue;
        }
        out.push((cells[0].to_string(), cells[1].to_string(), backticked(cells[2])));
    }
    out
}

/// What is between backticks in `text`.
fn backticked(text: &str) -> Vec<String> {
    text.split('`').skip(1).step_by(2).map(str::to_string).collect()
}

/// The text of the bullet of `## Two layers of geometry` that begins with `- **{name}**`.
fn layer_bullet(architecture: &str, name: &str) -> String {
    let mut out = String::new();
    let mut in_it = false;
    for line in architecture.lines() {
        if line.starts_with("- ") || line.starts_with("## ") {
            in_it = line.starts_with(&format!("- **{name}**"));
        }
        if in_it {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Where a glossary entry's place (`engine::chunk`, `compose::PlacedElement`, `Region::sample`,
/// `plateau_sdk::strata`) is: its module and, if it names one, its item.
fn place_of(place: &str, crates: &[Crate], modules: &BTreeMap<String, Module>, items: &[Item]) -> Option<(String, Option<String>)> {
    let segs: Vec<&str> = place.split("::").map(str::trim).filter(|s| !s.is_empty()).collect();
    if segs.is_empty() || segs.iter().any(|s| !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
        return None;
    }
    // A folder's name or a crate's (`engine`, `sdk`, `plateau_sdk`) in front stands for its crate.
    let lead = crates.iter().find(|c| c.ident == segs[0] || c.folder == segs[0] || c.package == segs[0]);
    let candidates: Vec<(String, &[&str])> = match lead {
        Some(c) => vec![(c.ident.clone(), &segs[1..])],
        None => crates.iter().map(|c| (c.ident.clone(), &segs[..])).collect(),
    };
    let mut best: Option<(usize, String, Option<String>)> = None;
    for (ident, rest) in candidates {
        // The longest run of segments that is a module; the next, if any, an item in it.
        let mut module = ident.clone();
        let mut taken = 0;
        for s in rest {
            let next = format!("{module}::{s}");
            if modules.contains_key(&next) {
                module = next;
                taken += 1;
            } else {
                break;
            }
        }
        let item = rest.get(taken).map(|s| format!("{module}::{s}")).filter(|p| items.iter().any(|i| &i.path == p));
        if (taken > 0 || item.is_some() || (lead.is_some() && rest.is_empty())) && best.as_ref().is_none_or(|b| taken > b.0) {
            best = Some((taken, module, item));
        }
    }
    if let Some((_, module, item)) = best {
        return Some((module, item));
    }
    // A type named alone (`World::host_at`, `Region::sample`): where an item of that name is,
    // the engine's first.
    let named: Vec<&Item> = items.iter().filter(|i| i.path.rsplit("::").next() == Some(segs[0])).collect();
    let pick = named.iter().find(|i| i.path.starts_with("plateau_engine::")).or(named.first())?;
    Some((pick.module.clone(), Some(pick.path.clone())))
}

/// Every `info_span!("name"` in the crates' sources: the span's name, its module, file and line.
fn spans_in(root: &Path, crates: &[Crate], file_module: &BTreeMap<String, String>) -> Vec<Value> {
    let mut out = Vec::new();
    for c in crates {
        for (_, file) in source_modules(&root.join(&c.folder).join("src")) {
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            let rel = file.strip_prefix(root).unwrap_or(&file).to_string_lossy().into_owned();
            for (n, line) in text.lines().enumerate() {
                for (i, _) in line.match_indices("info_span!(\"") {
                    let rest = &line[i + 12..];
                    let name: String = rest.chars().take_while(|&c| c != '"').collect();
                    out.push(json!({ "name": name, "module": file_module.get(&rel).cloned().unwrap_or_default(), "file": rel, "line": n + 1 }));
                }
            }
        }
    }
    out
}

/// The code map, as JSON: from `cargo metadata` (`metadata`), each crate's rustdoc JSON
/// (`rustdoc`, by the name code uses it by; a crate with none is read from its sources), the
/// sources under `root`, and `ARCHITECTURE.md`'s text.
pub fn make(metadata: &Value, rustdoc: &BTreeMap<String, Value>, root: &Path, architecture: &str) -> Value {
    let crates = crates_of(metadata, root);
    let mut modules: BTreeMap<String, Module> = BTreeMap::new();
    let mut items: Vec<Item> = Vec::new();
    for c in &crates {
        let src = root.join(&c.folder).join("src");
        let files = source_modules(&src);
        if let Some(doc) = rustdoc.get(&c.ident) {
            from_rustdoc(doc, c, &mut modules, &mut items);
        }
        // Every file is a module, whether rustdoc saw it or not (a binary's, a test helper's).
        let own: BTreeSet<String> = files.iter().map(|(m, _)| m.split("::").next().unwrap_or_default().to_string()).collect();
        for (below, file) in &files {
            let path = path_in(&c.ident, below);
            let text = std::fs::read_to_string(file).unwrap_or_default();
            let rel = file.strip_prefix(root).unwrap_or(file).to_string_lossy().into_owned();
            let m = modules.entry(path.clone()).or_insert_with(|| Module { path: path.clone(), krate: c.package.clone(), ..Module::default() });
            if m.file.is_empty() {
                m.file = rel;
            }
            if m.doc.is_empty() {
                m.doc = first_sentence(&first_comment(&text));
            }
            let top = below.split("::").next().unwrap_or_default();
            m.uses.extend(uses_of(&text, c, &own, top, &crates));
            m.uses.remove(&path);
        }
    }
    items.sort_by(|a, b| a.path.cmp(&b.path));
    items.dedup_by(|a, b| a.path == b.path);

    // The layers, as `ARCHITECTURE.md` places modules in them.
    for (layer, bullet) in [("sdf", "The SDF layer"), ("scene", "The scene layer")] {
        for place in backticked(&layer_bullet(architecture, bullet)) {
            if let Some((module, _)) = place_of(&place, &crates, &modules, &items)
                && module.contains("::")
                && let Some(m) = modules.get_mut(&module)
            {
                m.layers.insert(layer.into());
            }
        }
    }

    let concepts: Vec<Value> = glossary(architecture)
        .into_iter()
        .map(|(word, meaning, places)| {
            let places: Vec<Value> = places
                .iter()
                .map(|p| match place_of(p, &crates, &modules, &items) {
                    Some((module, item)) => json!({ "text": p, "module": module, "item": item }),
                    None => json!({ "text": p, "module": null, "item": null }),
                })
                .collect();
            json!({ "word": word, "meaning": meaning, "places": places })
        })
        .collect();

    let file_module: BTreeMap<String, String> = modules.values().filter(|m| !m.file.is_empty()).map(|m| (m.file.clone(), m.path.clone())).collect();
    let spans = spans_in(root, &crates, &file_module);
    json!({
        "made_by": "inspect/gen.sh",
        "crates": crates.iter().map(|c| json!({
            "name": c.package, "ident": c.ident, "folder": c.folder, "uses": c.uses,
            "doc": modules.get(&c.ident).map(|m| m.doc.clone()).unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "modules": modules.values().map(|m| json!({
            "path": m.path, "crate": m.krate, "file": m.file, "doc": m.doc,
            // What is named of another crate and is not one of its modules is of its root.
            "uses": m.uses.iter().filter_map(|u| if modules.contains_key(u) { Some(u.clone()) } else { u.split("::").next().filter(|c| modules.contains_key(*c) && *c != m.path).map(str::to_string) }).collect::<BTreeSet<_>>(),
            "layers": m.layers,
        })).collect::<Vec<_>>(),
        "items": items.iter().map(|i| json!({ "path": i.path, "module": i.module, "kind": i.kind, "file": i.file, "line": i.line, "doc": i.doc })).collect::<Vec<_>>(),
        "concepts": concepts,
        "spans": spans,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glossary_row_gives_its_word_meaning_and_places() {
        let text = "## Words\n\n| Word | Meaning | Where |\n|---|---|---|\n| Chunk | A cube of surface | `engine::chunk`, `rings` |\n\n## Next\n| x | y | `z` |\n";
        assert_eq!(glossary(text), vec![("Chunk".to_string(), "A cube of surface".to_string(), vec!["engine::chunk".to_string(), "rings".to_string()])]);
    }

    #[test]
    fn places_are_found_by_module_by_item_and_by_a_type_alone() {
        let crates = vec![
            Crate { package: "core-eng".into(), ident: "core_eng".into(), folder: "engine".into(), uses: vec![] },
            Crate { package: "core-sdk".into(), ident: "core_sdk".into(), folder: "sdk".into(), uses: vec![] },
        ];
        let mut modules = BTreeMap::new();
        for p in ["core_eng", "core_eng::chunk", "core_eng::compose", "core_eng::live", "core_sdk"] {
            modules.insert(p.to_string(), Module { path: p.into(), ..Module::default() });
        }
        let item = |path: &str, module: &str| Item { path: path.into(), module: module.into(), kind: "struct".into(), file: String::new(), line: 0, doc: String::new() };
        let items = vec![item("core_eng::compose::PlacedElement", "core_eng::compose"), item("core_eng::live::World", "core_eng::live"), item("core_sdk::strata", "core_sdk")];
        let at = |p: &str| place_of(p, &crates, &modules, &items);
        assert_eq!(at("engine::chunk"), Some(("core_eng::chunk".into(), None)));
        assert_eq!(at("chunk"), Some(("core_eng::chunk".into(), None)));
        assert_eq!(at("compose::PlacedElement"), Some(("core_eng::compose".into(), Some("core_eng::compose::PlacedElement".into()))));
        assert_eq!(at("World::host_at"), Some(("core_eng::live".into(), Some("core_eng::live::World".into()))));
        assert_eq!(at("core_sdk::strata"), Some(("core_sdk".into(), Some("core_sdk::strata".into()))));
        assert_eq!(at("sdk"), Some(("core_sdk".into(), None)));
        assert_eq!(at("sdk/wit/region.wit"), None);
    }

    #[test]
    fn uses_are_found_in_own_and_other_crates() {
        let engine = Crate { package: "core-eng".into(), ident: "core_eng".into(), folder: "engine".into(), uses: vec![] };
        let play = Crate { package: "core-play".into(), ident: "core_play".into(), folder: "play".into(), uses: vec![] };
        let own: BTreeSet<String> = ["carry", "place", ""].iter().map(|s| s.to_string()).collect();
        let text = "//! doc\nuse crate::place::Ghost;\nuse core_eng::{edit::Edit, live::World};\nfn f() { carry::go(); core_eng::hash(&[]); }\n";
        let found = uses_of(text, &play, &own, "", &[engine, play.clone()]);
        // `core_eng::hash` is a function: `make` keeps it as the engine's root, knowing its modules.
        let want: BTreeSet<String> = ["core_play::place", "core_play::carry", "core_eng::edit", "core_eng::live", "core_eng::hash"].iter().map(|s| s.to_string()).collect();
        assert_eq!(found, want);
    }
}
