//! What the inspector is asked, from its store: an object's history (`why`), an action's path
//! through the engine (`trace`), what a module owns and who uses it (`owns`), the world's graph at
//! any line of the log, and the code map. Each as data (for the page) and as text (for agents).

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::db::Result;

fn sql<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|e| e.to_string())
}

/// Every row of `query` (with `args`) as a JSON object of its columns.
fn rows(conn: &Connection, query: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<Value>> {
    let mut stmt = sql(conn.prepare(query))?;
    let names: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
    let mapped = sql(stmt.query_map(args, |r| {
        let mut o = serde_json::Map::new();
        for (i, n) in names.iter().enumerate() {
            let v = match r.get_ref(i)? {
                rusqlite::types::ValueRef::Null => Value::Null,
                rusqlite::types::ValueRef::Integer(x) => json!(x),
                rusqlite::types::ValueRef::Real(x) => json!(x),
                rusqlite::types::ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
                rusqlite::types::ValueRef::Blob(_) => Value::Null,
            };
            o.insert(n.clone(), v);
        }
        Ok(Value::Object(o))
    }))?;
    mapped.collect::<rusqlite::Result<Vec<_>>>().map_err(|e| e.to_string())
}

/// An object's original (what it was cut from) and the line that made it so, if any.
fn original(conn: &Connection, id: i64) -> Result<Option<(i64, Option<i64>)>> {
    let node = format!("element:{id}");
    let found = rows(conn, "SELECT to_node, seq FROM graph_changes WHERE op = '+' AND kind = 'derived_from' AND from_node = ?1 ORDER BY seq LIMIT 1", &[&node])?;
    let found = match found.first() {
        Some(r) => Some((r["to_node"].as_str().unwrap_or_default().to_string(), r["seq"].as_i64())),
        None => rows(conn, "SELECT to_node FROM relations WHERE kind = 'derived_from' AND from_node = ?1 LIMIT 1", &[&node])?.first().map(|r| (r["to_node"].as_str().unwrap_or_default().to_string(), None)),
    };
    Ok(found.and_then(|(to, seq)| to.strip_prefix("element:").and_then(|i| i.parse().ok()).map(|i| (i, seq))))
}

/// An object's history: it and its originals (oldest first, each up to the line it was cut at),
/// what happened to each, and the relations each line added or took away about them.
pub fn why(conn: &Connection, id: i64) -> Result<Value> {
    let object = rows(conn, "SELECT * FROM objects WHERE id = ?1", &[&id])?.into_iter().next().ok_or(format!("no object #{id} in the save or the log"))?;
    // Its line of descent: (object, the last line of its own that is its descendant's).
    let mut lineage = vec![(id, i64::MAX)];
    let mut at = id;
    while let Some((up, seq)) = original(conn, at)? {
        if lineage.iter().any(|(o, _)| *o == up) {
            break;
        }
        lineage.push((up, seq.unwrap_or(i64::MAX)));
        at = up;
    }
    lineage.reverse();
    let mut steps = Vec::new();
    for &(o, until) in &lineage {
        for e in rows(conn, "SELECT e.object, e.seq, e.what, e.detail, a.name AS action, a.said FROM events e LEFT JOIN actions a ON a.seq = e.seq WHERE e.object = ?1 AND e.seq <= ?2 ORDER BY e.n", &[&o, &until])? {
            steps.push(e);
        }
        let node = format!("element:{o}");
        for c in rows(conn, "SELECT rowid AS n, seq, op, kind, from_node, to_node, data FROM graph_changes WHERE (from_node = ?1 OR to_node = ?1) AND seq <= ?2 ORDER BY rowid", &[&node, &until])? {
            // A relation between a piece and its original is told once.
            if !steps.iter().any(|s| s.get("change").is_some_and(|x| x["n"] == c["n"])) {
                steps.push(json!({ "object": o, "seq": c["seq"], "change": c }));
            }
        }
    }
    // In the order of the log: an object's events before the relations its line changed.
    steps.sort_by_key(|s| (s["seq"].as_i64().unwrap_or_default(), s.get("change").is_some() as i64));
    let node = format!("element:{id}");
    let now = rows(conn, "SELECT kind, from_node, to_node, data FROM relations WHERE role = 'end' AND (from_node = ?1 OR to_node = ?1)", &[&node])?;
    Ok(json!({ "object": object, "lineage": lineage.iter().map(|(o, _)| *o).collect::<Vec<_>>(), "steps": steps, "now": now, "built_as": built_as(conn, id)? }))
}

/// The steps of the latest save's projects that an object is, put down by them or found standing.
fn built_as(conn: &Connection, id: i64) -> Result<Vec<String>> {
    let records = rows(conn, "SELECT record FROM projects WHERE role = (SELECT role FROM saves ORDER BY role = 'end' DESC LIMIT 1) ORDER BY id", &[])?;
    let mut out = Vec::new();
    for r in &records {
        let p: Value = serde_json::from_str(r["record"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
        let done = p["completed"].as_array().into_iter().flatten();
        for (step, _) in p["plan"]["steps"].as_array().into_iter().flatten().zip(done).filter(|(_, c)| c.as_i64() == Some(id)) {
            out.push(format!("step {} of project #{}", step["name"].as_str().unwrap_or("?"), p["plan"]["id"]));
        }
    }
    Ok(out)
}

/// A node as the text says it: `#3`, `the terrain`, `@local`, `edit 1`.
use crate::history::node_words as named;

fn change_text(c: &Value) -> String {
    let s = |k: &str| c[k].as_str().unwrap_or_default().to_string();
    let data = if s("data").is_empty() { String::new() } else { format!(" ({})", s("data")) };
    format!("{}{} {} {}{data}", s("op"), s("kind"), named(&s("from_node")), named(&s("to_node")))
}

pub fn why_text(v: &Value) -> String {
    let o = &v["object"];
    let id = o["id"].as_i64().unwrap_or_default();
    let mut out = format!(
        "#{id} {} — {}\n",
        o["module"].as_str().unwrap_or("?"),
        if o["alive"].as_i64() == Some(1) {
            let mut bits = vec!["in the world".to_string()];
            if let Some(form) = o["form"].as_i64() {
                bits.push(format!("form {form}"));
                bits.push(match (o["next_wake"].as_str(), o["refusal"].as_str()) {
                    (Some(t), _) => format!("next wake at tick {t}"),
                    (None, Some("Failed")) => "stopped until the owner retries".into(),
                    (None, Some(_)) => "stopped".into(),
                    (None, None) => "asleep".into(),
                });
                if let Some(reason) = o["refusal"].as_str() {
                    bits.push(format!("last refusal {reason}"));
                }
                if let Some(wet) = o["immersed"].as_i64() {
                    bits.push(format!("last reading {}", if wet == 1 { "wet" } else { "dry" }));
                    if let Some(tick) = o["check_at"].as_str() {
                        bits.push(format!("water check due at tick {tick}"));
                    }
                }
                if let (Some(stock), Some(last)) = (o["stock"].as_str(), o["last_commit"].as_str()) {
                    bits.push(format!("balance {stock} at tick {last}"));
                }
            }
            if o["promoted"].as_i64() == Some(1) {
                bits.push("promoted".into());
            }
            for (k, w) in [("clips", "cut plane"), ("own_edits", "edit of its own")] {
                if let Some(n) = o[k].as_i64().filter(|&n| n > 0) {
                    bits.push(format!("{n} {w}{}", if n == 1 { "" } else { "s" }));
                }
            }
            bits.join(", ")
        } else {
            "no longer in the world".to_string()
        }
    );
    let lineage: Vec<String> = v["lineage"].as_array().into_iter().flatten().map(|x| format!("#{x}")).collect();
    if lineage.len() > 1 {
        out += &format!("descended from: {}\n", lineage.join(" → "));
    }
    let built: Vec<&str> = v["built_as"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !built.is_empty() {
        out += &format!("it is {}\n", built.join(", "));
    }
    for s in v["steps"].as_array().into_iter().flatten() {
        let seq = s["seq"].as_i64().unwrap_or_default();
        if let Some(c) = s.get("change") {
            out += &format!("  log {seq:>4}            {}\n", change_text(c));
        } else {
            let detail = s["detail"].as_str().unwrap_or_default();
            out += &format!(
                "  log {seq:>4}  {:<9} #{} {}{}\n",
                s["action"].as_str().unwrap_or("?"),
                s["object"],
                s["what"].as_str().unwrap_or_default(),
                if detail.is_empty() { String::new() } else { format!(": {detail}") }
            );
        }
    }
    let now: Vec<String> = v["now"].as_array().into_iter().flatten().map(|r| change_text(&json!({ "op": "", "kind": r["kind"], "from_node": r["from_node"], "to_node": r["to_node"], "data": r["data"] }))).collect();
    if !now.is_empty() {
        out += &format!("now: {}\n", now.join("; "));
    }
    out
}

/// Where the code opens a span of this name.
fn sites(conn: &Connection, name: &str) -> Result<Vec<String>> {
    Ok(rows(conn, "SELECT file, line FROM span_sites WHERE name = ?1 ORDER BY file, line", &[&name])?.iter().map(|r| format!("{}:{}", r["file"].as_str().unwrap_or_default(), r["line"])).collect())
}

/// One action's path: its line of the log, the spans it passed through in order (inside its
/// `apply`), what followed it until the next action (by name: how many, how long), and what it
/// changed.
pub fn action_path(conn: &Connection, seq: i64) -> Result<Value> {
    let line = rows(conn, "SELECT * FROM actions WHERE seq = ?1", &[&seq])?.into_iter().next().ok_or(format!("no line {seq} in the log"))?;
    let mut site_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut stages = Vec::new();
    for mut s in rows(conn, "SELECT id, name, dur, depth, args, parent FROM spans WHERE seq = ?1 AND following = 0 ORDER BY id", &[&seq])? {
        let name = s["name"].as_str().unwrap_or_default().to_string();
        if !site_of.contains_key(&name) {
            site_of.insert(name.clone(), sites(conn, &name)?);
        }
        s["sites"] = json!(site_of[&name]);
        stages.push(s);
    }
    let base = stages.first().and_then(|s| s["depth"].as_i64()).unwrap_or_default();
    for s in &mut stages {
        s["depth"] = json!(s["depth"].as_i64().unwrap_or_default() - base);
    }
    let mut following = Vec::new();
    for mut f in rows(conn, "SELECT name, COUNT(*) AS count, SUM(dur) AS dur, MIN(depth) AS depth, MIN(id) AS first FROM spans WHERE seq = ?1 AND following = 1 GROUP BY name ORDER BY first", &[&seq])? {
        let name = f["name"].as_str().unwrap_or_default().to_string();
        f["sites"] = json!(sites(conn, &name)?);
        following.push(f);
    }
    let changes = rows(conn, "SELECT op, kind, from_node, to_node, data FROM graph_changes WHERE seq = ?1 ORDER BY rowid", &[&seq])?;
    let events = rows(conn, "SELECT object, what, detail FROM events WHERE seq = ?1 ORDER BY n", &[&seq])?;
    Ok(json!({ "line": line, "stages": stages, "following": following, "changes": changes, "events": events }))
}

fn ms(us: &Value) -> String {
    format!("{:.2} ms", us.as_f64().unwrap_or_default() / 1000.0)
}

pub fn action_path_text(v: &Value) -> String {
    let l = &v["line"];
    let mut out = format!(
        "log {} {} by @{} ({:.2} m tall) — {}{}; revision {} → {}\n",
        l["seq"],
        l["name"].as_str().unwrap_or("?"),
        l["player"].as_str().unwrap_or("?"),
        l["size"].as_f64().unwrap_or_default(),
        l["outcome"].as_str().unwrap_or("?"),
        l["said"].as_str().filter(|s| !s.is_empty()).map(|s| format!(": \"{s}\"")).unwrap_or_default(),
        l["rev_before"],
        l["rev_after"],
    );
    let stages = v["stages"].as_array().cloned().unwrap_or_default();
    if stages.is_empty() {
        out += "  (no trace of it: load one with --trace)\n";
    }
    let by_id: BTreeMap<i64, &Value> = stages.iter().filter_map(|s| s["id"].as_i64().map(|i| (i, s))).collect();
    let mut children: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    let mut roots = Vec::new();
    for s in &stages {
        let id = s["id"].as_i64().unwrap_or_default();
        match s["parent"].as_i64().filter(|p| by_id.contains_key(p)) {
            Some(p) => children.entry(p).or_default().push(id),
            None => roots.push(id),
        }
    }
    render(&mut out, &runs(&roots, &by_id), &by_id, &children, 1);
    let following = v["following"].as_array().cloned().unwrap_or_default();
    if !following.is_empty() {
        out += "  then, until the next action:\n";
        for f in following {
            let at = f["sites"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" · ")).unwrap_or_default();
            out += &format!("    {} ×{}  {}  {at}\n", f["name"].as_str().unwrap_or("?"), f["count"], ms(&f["dur"]));
        }
    }
    for e in v["events"].as_array().into_iter().flatten() {
        let d = e["detail"].as_str().unwrap_or_default();
        out += &format!("  #{} {}{}\n", e["object"], e["what"].as_str().unwrap_or_default(), if d.is_empty() { String::new() } else { format!(": {d}") });
    }
    for c in v["changes"].as_array().into_iter().flatten() {
        out += &format!("  {}\n", change_text(c));
    }
    out
}

/// Spans one after another under one parent, those of one name side by side told as one.
fn runs(ids: &[i64], by_id: &BTreeMap<i64, &Value>) -> Vec<Vec<i64>> {
    let mut out: Vec<Vec<i64>> = Vec::new();
    for &id in ids {
        match out.last_mut() {
            Some(run) if by_id[&run[0]]["name"] == by_id[&id]["name"] => run.push(id),
            _ => out.push(vec![id]),
        }
    }
    out
}

/// Each run a line (its name, how many, how long, where it is opened), then what it holds: a
/// span's own in order; a run's, all its spans' together, by name.
fn render(out: &mut String, groups: &[Vec<i64>], by_id: &BTreeMap<i64, &Value>, children: &BTreeMap<i64, Vec<i64>>, depth: usize) {
    for group in groups {
        let first = by_id[&group[0]];
        let total: f64 = group.iter().map(|i| by_id[i]["dur"].as_f64().unwrap_or_default()).sum();
        let count = if group.len() > 1 { format!(" ×{}", group.len()) } else { String::new() };
        let args = if group.len() == 1 { first["args"].as_str().filter(|a| *a != "{}").map(|a| format!(" {a}")).unwrap_or_default() } else { String::new() };
        let at = first["sites"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" · ")).unwrap_or_default();
        *out += &format!("{:indent$}{}{count}{args}  {}  {at}\n", "", first["name"].as_str().unwrap_or("?"), ms(&json!(total)), indent = 2 * depth);
        let held: Vec<i64> = group.iter().flat_map(|i| children.get(i).cloned().unwrap_or_default()).collect();
        let next = if group.len() == 1 {
            runs(&held, by_id)
        } else {
            let mut by_name: Vec<(String, Vec<i64>)> = Vec::new();
            for id in held {
                let name = by_id[&id]["name"].as_str().unwrap_or_default().to_string();
                match by_name.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, v)) => v.push(id),
                    None => by_name.push((name, vec![id])),
                }
            }
            by_name.into_iter().map(|(_, v)| v).collect()
        };
        render(out, &next, by_id, children, depth + 1);
    }
}

/// The `top` longest spans named `name` (a frame's `chunks`, an action's `apply`, a `chunk`), each
/// with the log line it belongs to and where its time went: what it holds, by name, how many and how
/// long (`spans chunks`: the slowest frames' chunk work, part by part).
pub fn slowest(conn: &Connection, name: &str, top: i64) -> Result<Value> {
    let all = rows(conn, "SELECT COUNT(*) AS n, AVG(dur) AS mean, MAX(dur) AS most FROM spans WHERE name = ?1", &[&name])?.remove(0);
    let mut out = Vec::new();
    for mut s in rows(conn, "SELECT id, dur, ts, seq, following, args FROM spans WHERE name = ?1 ORDER BY dur DESC LIMIT ?2", &[&name, &top])? {
        // Everything under it, by name, in the order each first began.
        let id = s["id"].as_i64().unwrap_or_default();
        let held = rows(
            conn,
            "WITH RECURSIVE under(id) AS (SELECT id FROM spans WHERE parent = ?1 UNION ALL SELECT s.id FROM spans s JOIN under u ON s.parent = u.id)
             SELECT s.name, COUNT(*) AS count, SUM(s.dur) AS dur, MIN(s.depth) AS depth, MIN(s.id) AS first FROM spans s JOIN under u ON s.id = u.id GROUP BY s.name ORDER BY first",
            &[&id],
        )?;
        s["held"] = json!(held);
        out.push(s);
    }
    Ok(json!({ "name": name, "count": all["n"], "mean": all["mean"], "most": all["most"], "slowest": out, "sites": sites(conn, name)? }))
}

pub fn slowest_text(v: &Value) -> String {
    let mut out = format!(
        "{}: {} spans, {} on average, {} the longest{}\n",
        v["name"].as_str().unwrap_or("?"),
        v["count"],
        ms(&v["mean"]),
        ms(&v["most"]),
        v["sites"].as_array().filter(|a| !a.is_empty()).map(|a| format!("  ({})", a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" · "))).unwrap_or_default()
    );
    for s in v["slowest"].as_array().into_iter().flatten() {
        let args = s["args"].as_str().filter(|a| *a != "{}").map(|a| format!(" {a}")).unwrap_or_default();
        let at = match (s["seq"].as_i64(), s["following"].as_i64()) {
            (Some(0), _) | (None, _) => String::new(),
            (Some(q), Some(1)) => format!(", after log line {q}"),
            (Some(q), _) => format!(", in log line {q}"),
        };
        out += &format!("  {} at {:.2} s{at}{args}\n", ms(&s["dur"]), s["ts"].as_f64().unwrap_or_default() / 1e6);
        let base = s["held"].as_array().and_then(|h| h.iter().filter_map(|x| x["depth"].as_i64()).min()).unwrap_or_default();
        for h in s["held"].as_array().into_iter().flatten() {
            let depth = (h["depth"].as_i64().unwrap_or_default() - base) as usize;
            let count = h["count"].as_i64().unwrap_or(1);
            out += &format!("    {:indent$}{}{}  {}\n", "", h["name"].as_str().unwrap_or("?"), if count > 1 { format!(" ×{count}") } else { String::new() }, ms(&h["dur"]), indent = 2 * depth);
        }
    }
    out
}

/// The module `asked` names: its path, the end of one (`edit`, `live::falls`), or its file.
fn module_named(conn: &Connection, asked: &str) -> Result<(String, Vec<String>)> {
    let tail = format!("%::{asked}");
    let found: Vec<String> = rows(conn, "SELECT path FROM modules WHERE path = ?1 OR path LIKE ?2 OR file = ?1 ORDER BY length(path), path", &[&asked, &tail])?
        .iter()
        .filter_map(|r| r["path"].as_str().map(str::to_string))
        .collect();
    let first = found.first().cloned().ok_or(format!("no module `{asked}` in the code map (plateau-inspect load --code …)"))?;
    Ok((first, found[1..].to_vec()))
}

/// What a module owns (its types and functions, the concepts placed on it, the spans it opens) and
/// who uses it (the modules whose code names it), with what it uses.
pub fn owns(conn: &Connection, asked: &str) -> Result<Value> {
    let (path, others) = module_named(conn, asked)?;
    let module = rows(conn, "SELECT * FROM modules WHERE path = ?1", &[&path])?.remove(0);
    let inside = format!("{path}::%");
    let items = rows(conn, "SELECT path, kind, line, doc FROM items WHERE module = ?1 ORDER BY line", &[&path])?;
    let submodules = rows(conn, "SELECT path, doc FROM modules WHERE path LIKE ?1 ORDER BY path", &[&inside])?;
    let concepts = rows(conn, "SELECT DISTINCT c.word, c.meaning, p.place FROM concept_places p JOIN concepts c ON c.word = p.word WHERE p.module = ?1 ORDER BY c.word", &[&path])?;
    let spans = rows(conn, "SELECT name, line FROM span_sites WHERE module = ?1 ORDER BY line", &[&path])?;
    let uses = rows(conn, "SELECT DISTINCT to_module AS path FROM module_uses WHERE from_module = ?1 ORDER BY to_module", &[&path])?;
    // Who names it, or the module above it that names stand for (`live` for `live::falls`).
    let top = path.split("::").take(2).collect::<Vec<_>>().join("::");
    let used_by = rows(conn, "SELECT DISTINCT from_module AS path FROM module_uses WHERE (to_module = ?1 OR to_module = ?2) AND from_module != ?1 AND from_module NOT LIKE ?3 ORDER BY from_module", &[&path, &top, &inside])?;
    Ok(json!({ "module": module, "also": others, "items": items, "submodules": submodules, "concepts": concepts, "spans": spans, "uses": uses, "used_by": used_by }))
}

pub fn owns_text(v: &Value) -> String {
    let m = &v["module"];
    let s = |x: &Value| x.as_str().unwrap_or_default().to_string();
    let layers = s(&m["layers"]);
    let mut out = format!("{} ({}{}) — {}\n", s(&m["path"]), s(&m["file"]), if layers.is_empty() { String::new() } else { format!("; the {} layer", layers.replace(',', " and ")) }, s(&m["doc"]));
    let list = |out: &mut String, title: &str, items: &Value, f: &dyn Fn(&Value) -> String| {
        let items = items.as_array().cloned().unwrap_or_default();
        if !items.is_empty() {
            *out += &format!("{title}:\n");
            for i in items {
                *out += &format!("  {}\n", f(&i));
            }
        }
    };
    list(&mut out, "concepts placed on it", &v["concepts"], &|c| format!("{} — {}", s(&c["word"]), s(&c["meaning"])));
    list(&mut out, "it owns", &v["items"], &|i| {
        let doc = s(&i["doc"]);
        format!("{} {} (line {}){}", s(&i["kind"]), s(&i["path"]).rsplit("::").next().unwrap_or_default(), i["line"], if doc.is_empty() { String::new() } else { format!(": {doc}") })
    });
    list(&mut out, "modules in it", &v["submodules"], &|i| format!("{} — {}", s(&i["path"]), s(&i["doc"])));
    list(&mut out, "spans it opens", &v["spans"], &|i| format!("{} (line {})", s(&i["name"]), i["line"]));
    list(&mut out, "it uses", &v["uses"], &|i| s(&i["path"]));
    list(&mut out, "used by", &v["used_by"], &|i| s(&i["path"]));
    let also: Vec<String> = v["also"].as_array().into_iter().flatten().map(s).collect();
    if !also.is_empty() {
        out += &format!("(also named so: {})\n", also.join(", "));
    }
    out
}

/// The world's graph after line `seq` of the log: the end save's relations with what later lines
/// did undone (or, with no end save, the start's with what the lines up to it did).
pub fn graph_at(conn: &Connection, seq: i64) -> Result<Value> {
    type Rel = (String, String, String, String);
    let key = |r: &Value| -> Rel { ["kind", "from_node", "to_node", "data"].map(|k| r[k].as_str().unwrap_or_default().to_string()).into() };
    let has_end = !rows(conn, "SELECT 1 FROM saves WHERE role = 'end'", &[])?.is_empty();
    let mut set: BTreeSet<Rel> = BTreeSet::new();
    if has_end {
        set.extend(rows(conn, "SELECT kind, from_node, to_node, data FROM relations WHERE role = 'end'", &[])?.iter().map(key));
        for c in rows(conn, "SELECT op, kind, from_node, to_node, data FROM graph_changes WHERE seq > ?1 ORDER BY rowid DESC", &[&seq])? {
            if c["op"] == "+" { set.remove(&key(&c)) } else { set.insert(key(&c)) };
        }
    } else {
        set.extend(rows(conn, "SELECT kind, from_node, to_node, data FROM relations WHERE role = 'start'", &[])?.iter().map(key));
        for c in rows(conn, "SELECT op, kind, from_node, to_node, data FROM graph_changes WHERE seq <= ?1 ORDER BY rowid", &[&seq])? {
            if c["op"] == "+" { set.insert(key(&c)) } else { set.remove(&key(&c)) };
        }
    }
    let mut nodes: BTreeMap<String, Value> = BTreeMap::new();
    for (_, from, to, _) in &set {
        for n in [from, to] {
            nodes.entry(n.clone()).or_insert_with(|| json!({ "id": n, "label": named(n), "kind": n.split(':').next().unwrap_or(n) }));
        }
    }
    // What the log made by this line and no relation names yet (a tree just placed, with no owner).
    for o in rows(conn, "SELECT DISTINCT object FROM events WHERE seq <= ?1", &[&seq])? {
        let n = format!("element:{}", o["object"]);
        let gone = rows(conn, "SELECT 1 FROM events WHERE object = ?1 AND seq <= ?2 AND (what = 'cut' OR what = 'removed')", &[&o["object"].as_i64(), &seq])?;
        if gone.is_empty() {
            nodes.entry(n.clone()).or_insert_with(|| json!({ "id": n, "label": named(&n), "kind": "element" }));
        }
    }
    let edges: Vec<Value> = set.iter().map(|(k, f, t, d)| json!({ "kind": k, "from": f, "to": t, "data": d })).collect();
    Ok(json!({ "seq": seq, "nodes": nodes.into_values().collect::<Vec<_>>(), "edges": edges }))
}

/// The code map: crates and which uses which, modules (with their layers), which module uses
/// which, and the concepts with where each lives.
pub fn architecture(conn: &Connection) -> Result<Value> {
    let concepts = rows(conn, "SELECT word, meaning FROM concepts ORDER BY rowid", &[])?
        .into_iter()
        .map(|mut c| {
            let word = c["word"].as_str().unwrap_or_default().to_string();
            c["places"] = json!(rows(conn, "SELECT place, module, item FROM concept_places WHERE word = ?1", &[&word]).unwrap_or_default());
            c
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "crates": rows(conn, "SELECT * FROM crates ORDER BY name", &[])?,
        "crate_uses": rows(conn, "SELECT * FROM crate_uses", &[])?,
        "modules": rows(conn, "SELECT path, crate, file, doc, layers FROM modules ORDER BY path", &[])?,
        "module_uses": rows(conn, "SELECT * FROM module_uses", &[])?,
        "concepts": concepts,
    }))
}

/// The log's lines and the objects, for choosing among.
pub fn index(conn: &Connection) -> Result<Value> {
    Ok(json!({
        "actions": rows(conn, "SELECT seq, player, name, outcome, said FROM actions ORDER BY seq", &[])?,
        "objects": rows(conn, "SELECT id, module, alive FROM objects ORDER BY id", &[])?,
        "saves": rows(conn, "SELECT * FROM saves", &[])?,
        "meta": rows(conn, "SELECT * FROM meta", &[])?,
    }))
}

/// Only report a saved snapshot. Log lines alone cannot establish
/// whether a later undo or an incomplete session changed the bill.
pub fn project(conn: &Connection, id: u32) -> Result<Value> {
    let query = "SELECT record FROM projects WHERE id = ?1 AND role = (SELECT role FROM saves ORDER BY role = 'end' DESC LIMIT 1)";
    let record = rows(conn, query, &[&id])?.pop().ok_or(format!("no project #{id} in the latest save"))?;
    serde_json::from_str(record["record"].as_str().ok_or("invalid project")?).map_err(|e| e.to_string())
}

pub fn project_text(p: &Value) -> String {
    let plan = &p["plan"];
    let steps = plan["steps"].as_array().map_or(&[][..], Vec::as_slice);
    let done = p["completed"].as_array().map_or(&[][..], Vec::as_slice);
    let name = |i: usize| steps[i]["name"].as_str().unwrap_or("?");
    let mut text = format!("Project #{} by {} · {}/{} steps complete", plan["id"], p["owner"].as_str().unwrap_or("?"), done.len(), steps.len());
    if done.len() < steps.len() {
        text.push_str(&format!(", next step {}", name(done.len())));
    }
    let mut spent = [0u64; 3];
    let mut held = [0u64; 3];
    for (i, step) in steps.iter().enumerate() {
        if let Some(id) = done.get(i).and_then(Value::as_u64) {
            text.push_str(&format!("\n{} is component #{id}", name(i)));
        }
        if p["mode"] == "World" && (i < done.len() || step["delegated"] == true) {
            let total = if i < done.len() { &mut spent } else { &mut held };
            for (sum, key) in total.iter_mut().zip(["ticks", "timber", "stone"]) {
                *sum = sum.saturating_add(step["cost"][key].as_u64().unwrap_or(0));
            }
        }
    }
    text.push_str(&format!("\n{} ticks, {} timber and {} stone spent\n{} ticks, {} timber and {} stone reserved", spent[0], spent[1], spent[2], held[0], held[1], held[2]));
    text
}
