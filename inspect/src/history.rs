//! What the action log (`plateau-log 2`) says happened to each object, in words: placed, carved,
//! cut, cut from, carried, laid down, fell, refused, undone, redone, rode, left behind. Read from
//! the log's lines alone, in order (who holds what is followed from `Grab` to `Drop`; who rides
//! what, from the moves of `Move` and `Steer`: `rides`).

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

impl Line {
    /// What it did: for a step of a project, its own operation (`resolve_steps`).
    pub fn operation(&self) -> (&str, &Value) {
        if self.name == "buildstep" {
            let native = &self.fields["action"];
            if let Some(place) = native.get("Place") {
                return ("place", place);
            }
            if let Some(sculpt) = native.get("Sculpt") {
                return ("sculpt", sculpt);
            }
        }
        (&self.name, &self.fields)
    }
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

/// A ride (`WORLD_PLAN.md`, phase P): something carried on a mover over consecutive moves, told
/// as one history: who or what rode, on what, over which lines, how far, from where to where, and
/// how it ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Ride {
    pub rider: String,
    pub on: String,
    pub from_seq: u64,
    pub to_seq: u64,
    pub metres: f64,
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub ended: String,
}

/// A node in words: `#3`, `the terrain`, `@local`, `the area's object 100`.
pub fn node_words(node: &str) -> String {
    if node == "terrain" {
        "the terrain".into()
    } else if let Some(i) = node.strip_prefix("element:") {
        format!("#{i}")
    } else if let Some(p) = node.strip_prefix("player:") {
        format!("@{p}")
    } else if let Some(o) = node.strip_prefix("object:") {
        match o.split_once(':') {
            Some(("0", id)) => format!("the area's object {id}"),
            Some((owner, id)) => format!("area {owner}'s object {id}"),
            None => node.to_string(),
        }
    } else {
        node.replace(':', " ")
    }
}

fn xyz(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|a| v[a].as_f64().unwrap_or_default())
}

/// The rides the log's moves tell: each rider carried by one mover over consecutive moves of it.
pub fn rides(lines: &[Line]) -> Vec<Ride> {
    let mut out: Vec<Ride> = Vec::new();
    // Rides under way, by (rider, mover): their index in `out`.
    let mut open: BTreeMap<(String, String), usize> = BTreeMap::new();
    for l in lines.iter().filter(|l| l.outcome == "done") {
        for m in l.summary["moved"].as_array().into_iter().flatten() {
            let on = node_of_json(&m["what"]);
            let (from, to) = (xyz(&m["from"]), xyz(&m["to"]));
            let step = ((to[0] - from[0]).powi(2) + (to[1] - from[1]).powi(2) + (to[2] - from[2]).powi(2)).sqrt();
            let carried: Vec<String> = m["carried"].as_array().into_iter().flatten().map(node_of_json).collect();
            let left: Vec<String> = m["left"].as_array().into_iter().flatten().map(node_of_json).collect();
            let met = m.get("met").map(node_of_json);
            // A ride of this mover whose rider did not go with it this time is over.
            let ending: Vec<(String, String)> = open.keys().filter(|(r, o)| *o == on && !carried.contains(r)).cloned().collect();
            for key in ending {
                let i = open.remove(&key).unwrap();
                out[i].ended = if left.contains(&key.0) { format!("left behind at line {} where it was stopped", l.seq) } else { "stepped off".into() };
            }
            for rider in carried {
                let i = *open.entry((rider.clone(), on.clone())).or_insert_with(|| {
                    out.push(Ride { rider: rider.clone(), on: on.clone(), from_seq: l.seq, to_seq: l.seq, metres: 0.0, start: from, end: from, ended: "still aboard".into() });
                    out.len() - 1
                });
                let r = &mut out[i];
                r.to_seq = l.seq;
                r.metres += step;
                r.end = to;
                r.ended = match &met {
                    Some(m) => format!("still aboard; {} stopped where it met {}", node_words(&on), node_words(m)),
                    None => "still aboard".into(),
                };
            }
        }
    }
    out
}

/// A ride in words: `@local stood on the area's object 100 (lines 3 to 420), carried 10.34 m from
/// (33.20, -0.31, 41.60) to (36.47, -0.32, 31.79); still aboard; …`.
pub fn ride_text(r: &Ride) -> String {
    let p = |v: [f64; 3]| format!("({:.2}, {:.2}, {:.2})", v[0], v[1], v[2]);
    let how = if r.rider.starts_with("player:") { "stood on" } else { "rested on" };
    format!(
        "{} {how} {} (lines {} to {}), carried {:.2} m from {} to {}; {}",
        node_words(&r.rider),
        node_words(&r.on),
        r.from_seq,
        r.to_seq,
        r.metres,
        p(r.start),
        p(r.end),
        r.ended
    )
}

/// A log's text read into its lines.
pub fn read_log(text: &str) -> Result<Vec<Line>, String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header: Value = serde_json::from_str(lines.next().ok_or("an empty log")?).map_err(|e| format!("line 1: {e}"))?;
    if header["log"] != "plateau-log 2" {
        return Err(format!("not a plateau-log 2: {header}"));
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

/// Gives each step that was built (`BuildStep`) the operation its project had for it, as
/// `fields["action"]`: the log names the step, and what it is stands whole in the line that began or
/// last changed the project, or in the save the log began with (`plans`, by the project's id). A
/// step that was found done, made by hand, did nothing itself. An undone change of a plan is not
/// followed: its line says that something was undone, not what.
pub fn resolve_steps(lines: &mut [Line], mut plans: BTreeMap<u64, Value>) {
    for l in lines.iter_mut().filter(|l| l.outcome == "done") {
        match l.name.as_str() {
            "startproject" | "reviseproject" => {
                if let Some(id) = l.fields["plan"]["id"].as_u64() {
                    plans.insert(id, l.fields["plan"].clone());
                }
            }
            "buildstep" if l.fields["found"] != true => {
                let plan = l.fields["project"].as_u64().and_then(|id| plans.get(&id));
                let step = plan.and_then(|p| p["steps"].as_array()?.iter().find(|s| s["name"] == l.fields["step"]));
                let action = step.and_then(|s| s["work"].as_object()?.values().next()?.get("action").cloned());
                if let Some(action) = action {
                    l.fields["action"] = action;
                }
            }
            _ => {}
        }
    }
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

/// A relation's data in words, matching `Relation::to_record` (`clip …`, `opening …`, `seat …`,
/// `control …`, `values …`, `split`, or empty).
pub fn data_text(v: &Value) -> String {
    let num = |v: &Value| v.as_f64().map(|x| format!("{x}")).unwrap_or_else(|| v.to_string());
    match v {
        Value::Null => String::new(),
        Value::String(s) if s == "None" => String::new(),
        Value::String(s) => s.to_lowercase(),
        Value::Object(m) => match m.iter().next() {
            Some((k, inner)) if k == "Cut" => {
                // Numbers as the save writes them (`-0`, `1`, `0.9`), so a log's and a save's agree.
                let n = &inner["normal"];
                format!("clip {} {} {} {}", num(&n[0]), num(&n[1]), num(&n[2]), num(&inner["offset"]))
            }
            Some((k, inner)) if k == "Opening" => {
                let t = &inner["target"];
                let n = &inner["normal"];
                format!("opening {} {} {} normal {} {} {} size {}", num(&t[0]), num(&t[1]), num(&t[2]), num(&n[0]), num(&n[1]), num(&n[2]), num(&inner["size"]))
            }
            Some((k, inner)) if k == "Seat" => format!("seat {inner}"),
            Some((k, inner)) if k == "Control" => format!("control {inner}"),
            Some((k, inner)) if k == "Declared" => {
                let mut parts = Vec::new();
                let n = inner["n"].as_u64().unwrap_or(0) as usize;
                if n > 0
                    && let Some(vals) = inner["values"].as_array()
                {
                    parts.push("values".to_string());
                    for x in vals.iter().take(n) {
                        parts.push(num(x));
                    }
                }
                for key in ["from_at", "to_at"] {
                    if let Some(arr) = inner[key].as_array()
                        && arr.len() == 3
                    {
                        parts.push(key.to_string());
                        for x in arr {
                            parts.push(num(x));
                        }
                    }
                }
                parts.join(" ")
            }
            Some((k, inner)) => format!("{} {inner}", k.to_lowercase()),
            None => String::new(),
        },
        other => other.to_string(),
    }
}

pub fn ids(v: &Value) -> Vec<u32> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x as u32).collect()).unwrap_or_default()
}

fn point(v: &Value) -> String {
    let p: Vec<String> = (0..3).map(|a| v[a].as_f64().map(|x| format!("{x:.2}")).unwrap_or_else(|| "?".into())).collect();
    format!("({})", p.join(", "))
}

/// A size in words: `a tiny (1.7 cm)`, `a person (1.70 m)`.
fn who(size: f64) -> String {
    if size < 0.1 {
        format!("a tiny ({:.1} cm)", size * 100.0)
    } else {
        format!("a person ({size:.2} m)")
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
        let (operation, f) = l.operation();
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
        match operation {
            "reactivate" => {
                if let Some(id) = target {
                    push(id, l.seq, "retry queued", l.said.clone());
                }
            }
            "place" => {
                for &id in &added {
                    let project = match (l.fields["project"].as_u64(), l.fields["step"].as_str()) {
                        (Some(p), Some(step)) => format!(" for project #{p}, step {step}"),
                        _ => String::new(),
                    };
                    push(id, l.seq, "placed", format!("{} at {} by {}{project}", f["module"].as_str().unwrap_or("?"), point(&f["pos"]), who(l.size)));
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
    // Each element's rides, as one event at the line its ride ended.
    for r in rides(lines) {
        if let Some(id) = r.rider.strip_prefix("element:").and_then(|i| i.parse().ok()) {
            out.push(Event { object: id, seq: r.to_seq, what: "rode".into(), detail: ride_text(&r) });
        }
    }
    out.sort_by_key(|e| e.seq);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = r#"{"log":"plateau-log 2"}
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

    const RIDE: &str = r#"{"log":"plateau-log 2"}
{"seq":1,"player":{"id":"local","feet":[33.5,-0.2,41.8],"size":1.7,"yaw":0.0},"action":{"Move":{"moves":[]}},"outcome":{"Done":{"edits":0,"elements":1,"moved":[{"what":{"Object":[0,100]},"from":[33.2,-0.3,41.6],"to":[33.2,-0.3,40.6],"carried":[{"Element":4},{"Player":"local"}]}]}},"revision":[1,1]}
{"seq":2,"player":{"id":"local","feet":[33.5,-0.2,40.8],"size":1.7,"yaw":0.0},"action":{"Move":{"moves":[]}},"outcome":{"Done":{"edits":0,"elements":1,"moved":[{"what":{"Object":[0,100]},"from":[33.2,-0.3,40.6],"to":[33.2,-0.3,39.6],"met":"Terrain","carried":[{"Player":"local"}],"left":[{"Element":4}]}]}},"revision":[1,1]}
"#;

    #[test]
    fn a_ride_is_told_as_one_history() {
        let lines = read_log(RIDE).unwrap();
        let rides = rides(&lines);
        assert_eq!(rides.len(), 2);
        let person = rides.iter().find(|r| r.rider == "player:local").unwrap();
        assert_eq!((person.on.as_str(), person.from_seq, person.to_seq, person.metres), ("object:0:100", 1, 2, 2.0));
        assert_eq!(
            ride_text(person),
            "@local stood on the area's object 100 (lines 1 to 2), carried 2.00 m from (33.20, -0.30, 41.60) to (33.20, -0.30, 39.60); still aboard; the area's object 100 stopped where it met the terrain"
        );
        let log = rides.iter().find(|r| r.rider == "element:4").unwrap();
        assert_eq!((log.metres, log.ended.as_str()), (1.0, "left behind at line 2 where it was stopped"));
        let told: Vec<_> = events(&lines).into_iter().filter(|e| e.object == 4).map(|e| e.what).collect();
        assert_eq!(told, ["rode"]);
    }

    /// The ride kept in the engine's corpus (`engine/tests/moves.rs`): the person stood on the
    /// pond's raft across the pond, and it stopped at the rock's shelf.
    #[test]
    fn the_kept_ride_on_the_raft_is_told() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/corpus/raft-ride.jsonl");
        let lines = read_log(&std::fs::read_to_string(path).unwrap()).unwrap();
        let rides = rides(&lines);
        assert_eq!(rides.len(), 1, "{rides:?}");
        let text = ride_text(&rides[0]);
        assert!(text.starts_with("@local stood on the area's object 100"), "{text}");
        assert!(rides[0].metres > 10.0 && rides[0].metres < 11.5, "{text}");
        assert!(text.ends_with("still aboard; the area's object 100 stopped where it met the terrain"), "{text}");
    }

    #[test]
    fn data_text_matches_save_format_for_all_relation_variants() {
        assert_eq!(data_text(&serde_json::json!("None")), "");
        assert_eq!(data_text(&serde_json::json!("Split")), "split");
        assert_eq!(data_text(&serde_json::json!({"Cut": {"normal": [0, 1, 0], "offset": 0.9}})), "clip 0 1 0 0.9");
        assert_eq!(
            data_text(&serde_json::json!({"Opening": {"target": [1, 2, 3], "normal": [0, 0, 1], "size": 1.7}})),
            "opening 1 2 3 normal 0 0 1 size 1.7"
        );
        assert_eq!(data_text(&serde_json::json!({"Seat": 2})), "seat 2");
        assert_eq!(data_text(&serde_json::json!({"Control": 1})), "control 1");
        assert_eq!(
            data_text(&serde_json::json!({"Declared": {"values": [3.5, 1.0, 0.0, 0.0], "n": 2, "from_at": [1, 2, 3], "to_at": [4, 5, 6]}})),
            "values 3.5 1 from_at 1 2 3 to_at 4 5 6"
        );
    }
}
