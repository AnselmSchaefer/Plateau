//! What the action log (`plateau-log 1`) says happened to each object, in words: placed, carved,
//! cut, cut from, carried, laid down, fell, refused, undone, redone. Read from the log's lines
//! alone, in order (who holds what is followed from `Grab` to `Drop`).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::save::node_of_json;

/// One line of the log, as the inspector keeps it.
#[derive(Clone, Debug)]
pub struct Line {
    pub seq: u64,
    pub player: String,
    pub size: f64,
    pub feet: [f64; 3],
    /// The action's name (`place`, `sculpt`, `cut`, `undo`, …) and its fields (`Null` for one
    /// without, as `Undo`).
    pub name: String,
    pub fields: Value,
    /// `done`, `denied` or `unchanged`; for `done`, the summary, otherwise the reason.
    pub outcome: String,
    pub summary: Value,
    pub said: String,
    pub revision: [u64; 2],
}

/// A relation an action added (`+`) or took away (`-`).
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub seq: u64,
    pub op: char,
    pub kind: String,
    pub from: String,
    pub to: String,
    pub data: String,
}

/// Something that happened to an object.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub object: u32,
    pub seq: u64,
    pub what: String,
    pub detail: String,
}

/// A log's text read into its lines.
pub fn read_log(text: &str) -> Result<Vec<Line>, String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header: Value = serde_json::from_str(lines.next().ok_or("an empty log")?).map_err(|e| format!("line 1: {e}"))?;
    if header["log"] != "plateau-log 1" {
        return Err(format!("not a plateau-log 1: {header}"));
    }
    let mut out = Vec::new();
    for (n, text) in lines.enumerate() {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("line {}: {e}", n + 2))?;
        let (name, fields) = variant(&v["action"]);
        let (outcome, inner) = variant(&v["outcome"]);
        let said = match &inner {
            Value::String(s) => s.clone(),
            other => other["said"].as_str().unwrap_or_default().to_string(),
        };
        let feet = [0, 1, 2].map(|a| v["player"]["feet"][a].as_f64().unwrap_or_default());
        out.push(Line {
            seq: v["seq"].as_u64().unwrap_or_default(),
            player: v["player"]["id"].as_str().unwrap_or_default().to_string(),
            size: v["player"]["size"].as_f64().unwrap_or_default(),
            feet,
            name,
            fields,
            outcome,
            summary: inner,
            said,
            revision: [0, 1].map(|i| v["revision"][i].as_u64().unwrap_or_default()),
        });
    }
    Ok(out)
}

/// An enum as serde writes it (`"Undo"`, `{"Cut": {…}}`): its name in lower case, and its fields.
fn variant(v: &Value) -> (String, Value) {
    match v {
        Value::String(s) => (s.to_lowercase(), Value::Null),
        Value::Object(m) => match m.iter().next() {
            Some((k, inner)) => (k.to_lowercase(), inner.clone()),
            None => ("?".into(), Value::Null),
        },
        _ => ("?".into(), Value::Null),
    }
}

/// The relations each line's outcome added and took away.
pub fn changes(lines: &[Line]) -> Vec<Change> {
    let mut out = Vec::new();
    for l in lines {
        for (op, key) in [('+', "added"), ('-', "removed")] {
            for r in l.summary["graph"][key].as_array().cloned().unwrap_or_default() {
                out.push(Change { seq: l.seq, op, kind: r["kind"].as_str().unwrap_or_default().to_string(), from: node_of_json(&r["from"]), to: node_of_json(&r["to"]), data: data_text(&r["data"]) });
            }
        }
    }
    out
}

/// A relation's data in words: `clip 0 1 0 0.9`, `split`, `opening …`.
pub fn data_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.to_lowercase(),
        Value::Object(m) => match m.iter().next() {
            Some((k, inner)) if k == "Cut" => {
                // Numbers as the save writes them (`-0`, `1`, `0.9`), so a log's and a save's agree.
                let num = |v: &Value| v.as_f64().map(|x| format!("{x}")).unwrap_or_else(|| v.to_string());
                let n = &inner["normal"];
                format!("clip {} {} {} {}", num(&n[0]), num(&n[1]), num(&n[2]), num(&inner["offset"]))
            }
            Some((k, inner)) => format!("{} {inner}", k.to_lowercase()),
            None => String::new(),
        },
        other => other.to_string(),
    }
}

fn ids(v: &Value) -> Vec<u32> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x as u32).collect()).unwrap_or_default()
}

fn point(v: &Value) -> String {
    let p: Vec<String> = (0..3).map(|a| v[a].as_f64().map(|x| format!("{x:.2}")).unwrap_or_else(|| "?".into())).collect();
    format!("({})", p.join(", "))
}

/// A size in words: `a tiny (1.7 cm)`, `a person (1.70 m)`, `a giant (17 m)`.
fn who(size: f64) -> String {
    if size < 0.1 {
        format!("a tiny ({:.1} cm)", size * 100.0)
    } else if size < 5.0 {
        format!("a person ({size:.2} m)")
    } else {
        format!("a giant ({size:.0} m)")
    }
}

/// An edit in words: `carve sphere r 0.02 at (38.00, 0.30, 50.00)`.
fn edit_text(e: &Value) -> String {
    let op = e["op"].as_str().unwrap_or("?").to_lowercase();
    let (shape, dims) = variant(&e["shape"]);
    let size = dims.as_object().map(|m| m.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(" ")).unwrap_or_default();
    format!("{op} {shape} {size} at {}", point(&e["center"]))
}

/// What happened to each object, line by line.
pub fn events(lines: &[Line]) -> Vec<Event> {
    let mut out = Vec::new();
    let mut held: BTreeMap<String, u32> = BTreeMap::new();
    let mut push = |object: u32, seq: u64, what: &str, detail: String| out.push(Event { object, seq, what: what.into(), detail });
    for l in lines {
        let s = &l.summary;
        let done = l.outcome == "done";
        let f = &l.fields;
        let target = f["id"].as_u64().map(|x| x as u32);
        if !done {
            let aimed = target.or_else(|| f["target"]["Element"].as_u64().map(|x| x as u32)).or_else(|| (l.name == "drop").then(|| held.get(&l.player).copied()).flatten());
            if let Some(id) = aimed {
                push(id, l.seq, &format!("{} refused", l.name), l.said.clone());
            }
            continue;
        }
        let added = ids(&s["added"]);
        let removed = ids(&s["removed"]);
        let promoted = ids(&s["promoted"]);
        let fell = ids(&s["fell"]);
        match l.name.as_str() {
            "place" => {
                for &id in &added {
                    push(id, l.seq, "placed", format!("{} at {} by {}", f["module"].as_str().unwrap_or("?"), point(&f["pos"]), who(l.size)));
                }
            }
            "sculpt" => {
                let by = format!("{} by {} with {}", edit_text(&f["edit"]), who(f["edit"]["stamp_size"].as_f64().unwrap_or(l.size)), f["tool"].as_str().unwrap_or("?").to_lowercase());
                match f["target"]["Element"].as_u64() {
                    Some(id) => {
                        let what = if f["edit"]["op"] == "Add" { "built onto" } else { "carved" };
                        let promoted_too = if promoted.contains(&(id as u32)) { "; made an exact SDF to be carved (promoted)" } else { "" };
                        push(id as u32, l.seq, what, format!("{by}{promoted_too}"));
                    }
                    None => {
                        for &id in &promoted {
                            push(id, l.seq, "carved", format!("by a carve of the terrain beside it: {by}; promoted"));
                        }
                    }
                }
            }
            "cut" => {
                if let Some(id) = target {
                    let pieces: Vec<String> = added.iter().map(|a| format!("#{a}")).collect();
                    push(id, l.seq, "cut", format!("into {} with {} at {}", pieces.join(" and "), f["tool"].as_str().unwrap_or("?").to_lowercase(), point(&f["hit"])));
                    for &a in &added {
                        push(a, l.seq, "cut from", format!("#{id}"));
                    }
                }
            }
            "grab" => {
                if let Some(id) = target {
                    held.insert(l.player.clone(), id);
                    push(id, l.seq, "carried", format!("by {}", who(l.size)));
                }
            }
            "drop" => {
                if let Some(id) = held.remove(&l.player) {
                    push(id, l.seq, "laid down", format!("at {}", point(&f["pos"])));
                }
            }
            "return" => {
                if let Some(id) = held.remove(&l.player) {
                    push(id, l.seq, "put back", String::new());
                }
            }
            "undo" | "redo" => {
                let mut touched: Vec<u32> = added.iter().chain(&removed).chain(&promoted).copied().collect();
                for key in ["added", "removed"] {
                    for r in s["graph"][key].as_array().cloned().unwrap_or_default() {
                        for end in ["from", "to"] {
                            if let Some(id) = r[end]["Element"].as_u64() {
                                touched.push(id as u32);
                            }
                        }
                    }
                }
                touched.sort_unstable();
                touched.dedup();
                for id in touched {
                    push(id, l.seq, if l.name == "undo" { "undone" } else { "redone" }, l.said.clone());
                }
            }
            other => {
                if let Some(id) = target {
                    push(id, l.seq, other, l.said.clone());
                }
            }
        }
        if l.name != "cut" {
            for &id in &removed {
                push(id, l.seq, "removed", l.said.clone());
            }
        }
        for &id in &fell {
            push(id, l.seq, "fell", String::new());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = r#"{"log":"plateau-log 1"}
{"seq":1,"player":{"id":"local","feet":[35.0,0.0,50.0],"size":1.7,"yaw":0.0},"action":{"Place":{"module":"elements/modules/tree.wasm","pos":[38.0,0.0,50.0],"yaw":0.0,"rot":null,"scale":1.0,"fitted":false}},"outcome":{"Done":{"edits":0,"elements":1,"added":[1],"said":"placed Oak Tree (1.00x)"}},"revision":[1,1]}
{"seq":2,"player":{"id":"local","feet":[35.0,0.0,50.0],"size":1.7,"yaw":0.0},"action":{"Sculpt":{"edit":{"op":"Carve","shape":{"Sphere":{"radius":0.02}},"center":[38.0,0.3,50.0],"blend":0.007,"material":null,"stamp_size":0.017,"tool":"All"},"hit":[38.0,0.3,50.0],"tool":"Saw","target":{"Element":1}}},"outcome":{"Done":{"edits":0,"elements":1,"promoted":[1],"said":"Oak Tree sculpted"}},"revision":[1,2]}
{"seq":3,"player":{"id":"local","feet":[35.0,0.0,50.0],"size":1.7,"yaw":0.0},"action":{"Cut":{"id":1,"hit":[38.0,0.9,50.0],"dir":[1.0,0.0,0.0],"tool":"Shovel","material":"Wood"}},"outcome":{"Denied":"Shovel cannot cut wood"},"revision":[2,2]}
{"seq":4,"player":{"id":"local","feet":[35.0,0.0,50.0],"size":1.7,"yaw":0.0},"action":{"Cut":{"id":1,"hit":[38.0,0.9,50.0],"dir":[1.0,0.0,0.0],"tool":"Saw","material":"Wood"}},"outcome":{"Done":{"edits":0,"elements":2,"added":[2,3],"removed":[1],"fell":[3],"graph":{"added":[{"kind":"derived_from","from":{"Element":3},"to":{"Element":1},"data":{"Cut":{"normal":[0.0,1.0,0.0],"offset":0.9}}},{"kind":"rests_on","from":{"Element":3},"to":"Terrain"}]},"said":"chopped"}},"revision":[2,7]}
{"seq":5,"player":{"id":"local","feet":[35.0,0.0,50.0],"size":1.7,"yaw":0.0},"action":{"Grab":{"id":3}},"outcome":{"Done":{"edits":0,"elements":2,"said":"carrying"}},"revision":[8,9]}
{"seq":6,"player":{"id":"local","feet":[35.0,0.0,50.0],"size":1.7,"yaw":0.0},"action":{"Drop":{"pos":[29.8,1.4,43.5],"rot":[0.7,0.0,0.0,0.7]}},"outcome":{"Done":{"edits":0,"elements":2,"fell":[3],"said":"placed down"}},"revision":[9,12]}
{"seq":7,"player":{"id":"local","feet":[35.0,0.0,50.0],"size":1.7,"yaw":0.0},"action":"Undo","outcome":{"Done":{"edits":0,"elements":2,"graph":{"added":[{"kind":"rests_on","from":{"Element":3},"to":{"Element":2}}]},"said":"undo move"}},"revision":[13,15]}
"#;

    #[test]
    fn a_log_says_what_happened_to_each_object() {
        let lines = read_log(LOG).unwrap();
        assert_eq!(lines.len(), 7);
        assert_eq!((lines[6].name.as_str(), lines[2].outcome.as_str(), lines[2].said.as_str()), ("undo", "denied", "Shovel cannot cut wood"));
        let of = |id: u32| events(&lines).into_iter().filter(|e| e.object == id).map(|e| (e.seq, e.what)).collect::<Vec<_>>();
        let s = |v: &[(u64, &str)]| v.iter().map(|&(n, w)| (n, w.to_string())).collect::<Vec<_>>();
        assert_eq!(of(1), s(&[(1, "placed"), (2, "carved"), (3, "cut refused"), (4, "cut")]));
        assert_eq!(of(3), s(&[(4, "cut from"), (4, "fell"), (5, "carried"), (6, "laid down"), (6, "fell"), (7, "undone")]));
        let c = changes(&lines);
        assert_eq!(c[0], Change { seq: 4, op: '+', kind: "derived_from".into(), from: "element:3".into(), to: "element:1".into(), data: "clip 0 1 0 0.9".into() });
        assert_eq!((c[1].to.as_str(), c[2].seq, c[2].to.as_str()), ("terrain", 7, "element:2"));
    }
}
