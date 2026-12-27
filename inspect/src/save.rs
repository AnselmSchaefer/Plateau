//! A world save (`plateau-world 15`) as the inspector reads it: its area, the elements in it,
//! its edits counted, and the relations of its graph. Read from the text alone, as the engine
//! writes it (`edit::WorldSave::to_text`), so nothing of the engine is linked.

use std::collections::BTreeMap;

/// An element as a save holds it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    pub id: u32,
    pub module: String,
    pub seed: u64,
    pub pos: [f64; 3],
    pub promoted: bool,
    pub clips: usize,
    pub own_edits: usize,
    pub author: Option<String>,
}

/// A relation of the world graph: its kind, its two ends as the save names them (`3`, `terrain`,
/// `@name`, `edit:2`, `water:1`), and anything after them.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rel {
    pub kind: String,
    pub from: String,
    pub to: String,
    pub data: String,
}

/// What the inspector keeps of a save.
#[derive(Clone, Debug, Default)]
pub struct Save {
    pub version: String,
    pub area: String,
    pub seed: u64,
    pub edits: usize,
    pub elements: BTreeMap<u32, Element>,
    pub lives: BTreeMap<u32, serde_json::Value>,
    pub projects: BTreeMap<u32, serde_json::Value>,
    pub relations: Vec<Rel>,
}

/// A node as the inspector names it everywhere: `element:3`, `terrain`, `player:name`, `edit:2`,
/// `water:1`, `object:0:100` (an area's object), from a save's token.
pub fn node_of_token(token: &str) -> String {
    if token == "terrain" {
        "terrain".into()
    } else if let Some(p) = token.strip_prefix('@') {
        format!("player:{p}")
    } else if token.starts_with("edit:") || token.starts_with("water:") {
        token.into()
    } else if let Some(o) = token.strip_prefix("obj:") {
        format!("object:{o}")
    } else if let Some(c) = token.strip_prefix("char:") {
        format!("character:{c}")
    } else {
        format!("element:{token}")
    }
}

/// A node as the inspector names it, from the log's JSON (`{"Element":3}`, `"Terrain"`, …).
pub fn node_of_json(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.to_lowercase(),
        serde_json::Value::Object(m) => match m.iter().next() {
            Some((k, v)) => {
                // An area's object is `[owner, id]`: `object:0:100`, as a save's `obj:0:100`.
                let value = match v {
                    serde_json::Value::Array(a) => a.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(":"),
                    v => v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()),
                };
                format!("{}:{value}", k.to_lowercase())
            }
            None => "?".into(),
        },
        other => other.to_string(),
    }
}

impl Save {
    pub fn parse(text: &str) -> Result<Save, String> {
        let mut lines = text.lines();
        let version = lines.next().unwrap_or_default().trim().to_string();
        if version != "plateau-world 15" {
            return Err(format!("expected `plateau-world 15`, got `{version}`"));
        }
        let mut save = Save { version, ..Save::default() };
        for line in lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.first().copied() {
                Some("area") => save.area = line["area".len()..].trim().to_string(),
                Some("seed") => save.seed = words.get(1).and_then(|s| s.parse().ok()).unwrap_or_default(),
                Some("sdf") => save.edits += 1,
                Some("project") => {
                    let json = line.trim().strip_prefix("project ").ok_or("invalid project")?;
                    let record: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
                    let id = record["plan"]["id"].as_u64().and_then(|n| u32::try_from(n).ok()).ok_or("invalid project id")?;
                    if save.projects.insert(id, record).is_some() {
                        return Err("duplicate project".into());
                    }
                }
                Some("life") => {
                    let Some((id, json)) = line.trim().strip_prefix("life ").and_then(|s| s.split_once(' ')) else {
                        return Err("invalid life record".into());
                    };
                    save.lives.insert(id.parse().map_err(|_| "invalid life id")?, serde_json::from_str(json).map_err(|e| e.to_string())?);
                }
                Some("element") => {
                    let e = parse_element(&words);
                    save.elements.insert(e.id, e);
                }
                Some("el-sdf" | "el-part") => {
                    if let Some(e) = words.get(1).and_then(|s| s.parse().ok()).and_then(|id: u32| save.elements.get_mut(&id)) {
                        e.own_edits += 1;
                    }
                }
                Some("rel") if words.len() >= 4 => save.relations.push(Rel {
                    kind: words[1].to_string(),
                    from: node_of_token(words[2]),
                    to: node_of_token(words[3]),
                    data: words[4..].join(" "),
                }),
                _ => {}
            }
        }
        Ok(save)
    }
}

/// `element <id> <module> seed <s> pos <x> <y> <z> … [promoted <n>] [clip <a> <b> <c> <d>]… [author <a>]`
fn parse_element(words: &[&str]) -> Element {
    let mut e = Element { id: words.get(1).and_then(|s| s.parse().ok()).unwrap_or_default(), module: words.get(2).unwrap_or(&"").to_string(), ..Element::default() };
    let mut i = 3;
    while i < words.len() {
        match words[i] {
            "seed" => {
                e.seed = words.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or_default();
                i += 2;
            }
            "pos" => {
                for a in 0..3 {
                    e.pos[a] = words.get(i + 1 + a).and_then(|s| s.parse().ok()).unwrap_or_default();
                }
                i += 4;
            }
            "promoted" => {
                e.promoted = true;
                i += 2;
            }
            "clip" => {
                e.clips += 1;
                i += 5;
            }
            "clip-at" => {
                e.clips += 1;
                i += 6;
            }
            "author" => {
                e.author = words.get(i + 1).map(|s| s.to_string());
                i += 2;
            }
            _ => i += 1,
        }
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_is_read_for_its_elements_and_relations() {
        let text = "plateau-world 15\narea The walled garden\nseed 7\nsdf add sphere 42 -0.4 50 1.2 blend 0.3 mat soil size 1.7\n\
            element 3 elements/modules/tree.wasm seed 218 pos 29.7 -0.1 43.3 yaw 0 scale 1 size 1.7 after 0 promoted 2 clip 0 1 0 0.9 author local\n\
            el-sdf 3 carve sphere 0 0.3 0 0.02 blend 0.007 mat none size 0.017 tool saw\n\
            el-part 3 1 carve sphere 0 0.3 0 0.02 blend 0 mat none size 0.017 tool saw\n\
            rel derived_from 3 1 clip 0 1 0 0.9\nrel owned_by 3 @local\nrel carved_into edit:1 terrain\n";
        let save = Save::parse(text).unwrap();
        assert_eq!((save.area.as_str(), save.seed, save.edits), ("The walled garden", 7, 1));
        let e = &save.elements[&3];
        assert!(e.promoted && e.clips == 1 && e.own_edits == 2 && e.author.as_deref() == Some("local"));
        assert_eq!(save.relations[0], Rel { kind: "derived_from".into(), from: "element:3".into(), to: "element:1".into(), data: "clip 0 1 0 0.9".into() });
        assert_eq!((save.relations[1].to.as_str(), save.relations[2].from.as_str()), ("player:local", "edit:1"));
    }

    #[test]
    fn nodes_are_named_alike_from_a_save_and_from_a_log() {
        for (token, json) in [("3", r#"{"Element":3}"#), ("terrain", r#""Terrain""#), ("@local", r#"{"Player":"local"}"#), ("edit:2", r#"{"Edit":2}"#), ("water:1", r#"{"Water":1}"#), ("obj:0:100", r#"{"Object":[0,100]}"#)] {
            assert_eq!(node_of_token(token), node_of_json(&serde_json::from_str(json).unwrap()));
        }
    }

    #[test]
    fn parse_element_advances_past_author_matching_keyword() {
        // An author named "clip" must not be misinterpreted as a clip plane record.
        let text = "plateau-world 15\narea Test\nseed 1\nelement 4 elements/modules/tree.wasm seed 9 pos 1 2 3 yaw 0 scale 1 size 1.7 after 0 author clip\n";
        let save = Save::parse(text).unwrap();
        let e = &save.elements[&4];
        assert_eq!(e.author.as_deref(), Some("clip"));
        assert_eq!(e.clips, 0);
    }
}
