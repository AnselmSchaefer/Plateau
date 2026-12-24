//! The inspector's store: one SQLite file (`plateau-inspect load`) holding a code map and one
//! world's session (the saves it began and ended with, its action log, its trace), so views and the
//! command line ask the same tables. Made again from its inputs at every load.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};
use serde_json::Value;

use crate::{history, save, trace};

pub type Result<T> = std::result::Result<T, String>;

const SCHEMA: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE crates (name TEXT PRIMARY KEY, ident TEXT, folder TEXT, doc TEXT);
CREATE TABLE crate_uses (from_crate TEXT, to_crate TEXT);
CREATE TABLE modules (path TEXT PRIMARY KEY, crate TEXT, file TEXT, doc TEXT, layers TEXT);
CREATE TABLE module_uses (from_module TEXT, to_module TEXT);
CREATE TABLE items (path TEXT PRIMARY KEY, module TEXT, kind TEXT, file TEXT, line INTEGER, doc TEXT);
CREATE TABLE concepts (word TEXT PRIMARY KEY, meaning TEXT);
CREATE TABLE concept_places (word TEXT, place TEXT, module TEXT, item TEXT);
CREATE TABLE span_sites (name TEXT, module TEXT, file TEXT, line INTEGER);
CREATE TABLE saves (role TEXT PRIMARY KEY, path TEXT, version TEXT, area TEXT, seed INTEGER, edits INTEGER, elements INTEGER);
CREATE TABLE projects (role TEXT, id INTEGER, record TEXT, PRIMARY KEY (role, id));
CREATE TABLE objects (id INTEGER PRIMARY KEY, module TEXT, seed INTEGER, alive INTEGER, x REAL, y REAL, z REAL, promoted INTEGER, clips INTEGER, own_edits INTEGER, author TEXT, form INTEGER, next_wake TEXT, refusal TEXT, stock TEXT, last_commit TEXT, immersed INTEGER, check_at TEXT);
CREATE TABLE relations (role TEXT, kind TEXT, from_node TEXT, to_node TEXT, data TEXT);
CREATE TABLE actions (seq INTEGER PRIMARY KEY, player TEXT, size REAL, x REAL, y REAL, z REAL, name TEXT, fields TEXT, outcome TEXT, summary TEXT, said TEXT, rev_before INTEGER, rev_after INTEGER);
CREATE TABLE graph_changes (seq INTEGER, op TEXT, kind TEXT, from_node TEXT, to_node TEXT, data TEXT);
CREATE TABLE events (n INTEGER PRIMARY KEY, object INTEGER, seq INTEGER, what TEXT, detail TEXT);
CREATE TABLE rides (n INTEGER PRIMARY KEY, rider TEXT, on_node TEXT, from_seq INTEGER, to_seq INTEGER, metres REAL, ended TEXT, text TEXT);
CREATE TABLE spans (id INTEGER PRIMARY KEY, name TEXT, ts REAL, dur REAL, tid INTEGER, args TEXT, parent INTEGER, depth INTEGER, seq INTEGER, following INTEGER);
CREATE INDEX spans_seq ON spans (seq);
CREATE INDEX events_object ON events (object);
CREATE INDEX changes_seq ON graph_changes (seq);
";

/// What to load: a code map (`gen.sh`'s `codemap.json`), the saves a session began and ended with,
/// its action log and its trace. Any may be left out.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    pub code: Option<PathBuf>,
    pub start: Option<PathBuf>,
    pub end: Option<PathBuf>,
    pub log: Option<PathBuf>,
    pub trace: Option<PathBuf>,
}

impl Inputs {
    /// A folder's: `start.plateau`, `end.plateau`, `session.jsonl`, `trace.json`, those there are.
    pub fn of_folder(dir: &Path) -> Inputs {
        let have = |name: &str| Some(dir.join(name)).filter(|p| p.exists());
        Inputs { code: None, start: have("start.plateau"), end: have("end.plateau"), log: have("session.jsonl"), trace: have("trace.json") }
    }
}

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn sql<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|e| e.to_string())
}

pub fn open(db: &Path) -> Result<Connection> {
    if !db.exists() {
        return Err(format!("{}: nothing loaded yet (plateau-inspect load)", db.display()));
    }
    sql(Connection::open(db))
}

/// Makes `db` again from `inputs`; what it holds, in words.
pub fn load(db: &Path, inputs: &Inputs) -> Result<String> {
    if let Some(parent) = db.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let _ = std::fs::remove_file(db);
    let mut conn = sql(Connection::open(db))?;
    sql(conn.execute_batch(SCHEMA))?;
    let tx = sql(conn.transaction())?;
    let mut said = Vec::new();
    if let Some(path) = &inputs.code {
        let map: Value = serde_json::from_str(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
        said.push(load_code(&tx, &map)?);
        sql(tx.execute("INSERT INTO meta VALUES ('code', ?1)", params![path.display().to_string()]))?;
    }
    let has_end = inputs.end.is_some();
    let mut plans = std::collections::BTreeMap::new();
    for (role, path) in [("start", &inputs.start), ("end", &inputs.end)] {
        if let Some(path) = path {
            let s = save::Save::parse(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
            sql(tx.execute("INSERT INTO saves VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![role, path.display().to_string(), s.version, s.area, s.seed as i64, s.edits as i64, s.elements.len() as i64]))?;
            for (id, project) in &s.projects {
                if role == "start" {
                    plans.insert(u64::from(*id), project["plan"].clone());
                }
                sql(tx.execute("INSERT INTO projects VALUES (?1, ?2, ?3)", params![role, id, project.to_string()]))?;
            }
            for r in &s.relations {
                sql(tx.execute("INSERT INTO relations VALUES (?1, ?2, ?3, ?4, ?5)", params![role, r.kind, r.from, r.to, r.data]))?;
            }
            let alive = (!has_end || role == "end") as i64;
            for e in s.elements.values() {
                let life = s.lives.get(&e.id);
                let form = life.and_then(|r| r["value"]["form"].as_i64());
                let wake = life.and_then(|r| r["value"]["wake_at"].as_u64()).map(|tick| tick.to_string());
                let stock = life.and_then(|r| r["value"]["stock"].as_u64()).map(|n| n.to_string());
                let last = life.and_then(|r| r["value"]["last"].as_u64()).map(|tick| tick.to_string());
                let immersed = life.and_then(|r| r["immersion"]["wet"].as_bool());
                let check = life.and_then(|r| r["immersion"]["check_at"].as_u64()).map(|tick| tick.to_string());
                let refusal = life.and_then(|r| r["refusal"].as_str());
                sql(tx.execute(
                    "INSERT INTO objects VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18) ON CONFLICT(id) DO UPDATE SET alive = excluded.alive, x = excluded.x, y = excluded.y, z = excluded.z, promoted = excluded.promoted, clips = excluded.clips, own_edits = excluded.own_edits, form = excluded.form, next_wake = excluded.next_wake, refusal = excluded.refusal, stock = excluded.stock, last_commit = excluded.last_commit, immersed = excluded.immersed, check_at = excluded.check_at",
                    params![e.id, e.module, e.seed as i64, alive, e.pos[0], e.pos[1], e.pos[2], e.promoted as i64, e.clips as i64, e.own_edits as i64, e.author, form, wake, refusal, stock, last, immersed, check],
                ))?;
            }
            said.push(format!("the {role} save ({}: {} elements, {} edits, {} relations)", s.area, s.elements.len(), s.edits, s.relations.len()));
        }
    }
    if let Some(path) = &inputs.log {
        let mut lines = history::read_log(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
        history::resolve_steps(&mut lines, plans);
        for l in &lines {
            sql(tx.execute(
                "INSERT INTO actions VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![l.seq as i64, l.player, l.size, l.feet[0], l.feet[1], l.feet[2], l.name, l.fields.to_string(), l.outcome, l.summary.to_string(), l.said, l.revision[0] as i64, l.revision[1] as i64],
            ))?;
        }
        let changes = history::changes(&lines);
        for c in &changes {
            sql(tx.execute("INSERT INTO graph_changes VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![c.seq as i64, c.op.to_string(), c.kind, c.from, c.to, c.data]))?;
        }
        for r in history::rides(&lines) {
            sql(tx.execute(
                "INSERT INTO rides (rider, on_node, from_seq, to_seq, metres, ended, text) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![r.rider, r.on, r.from_seq as i64, r.to_seq as i64, r.metres, r.ended, history::ride_text(&r)],
            ))?;
        }
        let events = history::events(&lines);
        for e in &events {
            sql(tx.execute("INSERT INTO events (object, seq, what, detail) VALUES (?1, ?2, ?3, ?4)", params![e.object, e.seq as i64, e.what, e.detail]))?;
            // An object the log made and no save holds (an original that was cut): known, gone.
            let module = lines.iter().find(|l| l.seq == e.seq).and_then(|l| l.operation().1["module"].as_str()).unwrap_or_default().to_string();
            sql(tx.execute("INSERT OR IGNORE INTO objects (id, module, alive) VALUES (?1, ?2, 0)", params![e.object, module]))?;
        }
        // Without the save it ended in, what is in the world is what the log left there.
        if !has_end {
            for l in lines.iter().filter(|l| l.outcome == "done") {
                for (key, alive) in [("removed", 0), ("added", 1)] {
                    for id in history::ids(&l.summary[key]) {
                        sql(tx.execute("UPDATE objects SET alive = ?2 WHERE id = ?1", params![id, alive]))?;
                    }
                }
            }
        }
        // A piece's module is its original's.
        sql(tx.execute_batch(
            "UPDATE objects SET module = (SELECT o.module FROM graph_changes g JOIN objects o ON g.to_node = 'element:' || o.id WHERE g.kind = 'derived_from' AND g.from_node = 'element:' || objects.id AND o.module != '' LIMIT 1) WHERE module = '' OR module IS NULL;",
        ))?;
        said.push(format!("the log ({} actions, {} events, {} relation changes)", lines.len(), events.len(), changes.len()));
    }
    if let Some(path) = &inputs.trace {
        let spans = trace::read_trace(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut stmt = sql(tx.prepare("INSERT INTO spans VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"))?;
        for s in &spans {
            sql(stmt.execute(params![s.id as i64, s.name, s.ts, s.dur, s.tid as i64, s.args.to_string(), s.parent.map(|p| p as i64), s.depth as i64, s.seq as i64, s.following as i64]))?;
        }
        drop(stmt);
        said.push(format!("the trace ({} spans)", spans.len()));
    }
    sql(tx.commit())?;
    Ok(format!("{}: {}", db.display(), if said.is_empty() { "nothing".to_string() } else { said.join("; ") }))
}

fn load_code(tx: &rusqlite::Transaction, map: &Value) -> Result<String> {
    let list = |k: &str| map[k].as_array().cloned().unwrap_or_default();
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    for c in list("crates") {
        sql(tx.execute("INSERT INTO crates VALUES (?1, ?2, ?3, ?4)", params![s(&c["name"]), s(&c["ident"]), s(&c["folder"]), s(&c["doc"])]))?;
        for u in c["uses"].as_array().cloned().unwrap_or_default() {
            sql(tx.execute("INSERT INTO crate_uses VALUES (?1, ?2)", params![s(&c["name"]), s(&u)]))?;
        }
    }
    for m in list("modules") {
        let layers: Vec<String> = m["layers"].as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default();
        sql(tx.execute("INSERT INTO modules VALUES (?1, ?2, ?3, ?4, ?5)", params![s(&m["path"]), s(&m["crate"]), s(&m["file"]), s(&m["doc"]), layers.join(",")]))?;
        for u in m["uses"].as_array().cloned().unwrap_or_default() {
            sql(tx.execute("INSERT INTO module_uses VALUES (?1, ?2)", params![s(&m["path"]), s(&u)]))?;
        }
    }
    for i in list("items") {
        sql(tx.execute("INSERT OR IGNORE INTO items VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![s(&i["path"]), s(&i["module"]), s(&i["kind"]), s(&i["file"]), i["line"].as_i64(), s(&i["doc"])]))?;
    }
    for c in list("concepts") {
        sql(tx.execute("INSERT OR IGNORE INTO concepts VALUES (?1, ?2)", params![s(&c["word"]), s(&c["meaning"])]))?;
        for p in c["places"].as_array().cloned().unwrap_or_default() {
            sql(tx.execute("INSERT INTO concept_places VALUES (?1, ?2, ?3, ?4)", params![s(&c["word"]), s(&p["text"]), p["module"].as_str(), p["item"].as_str()]))?;
        }
    }
    for sp in list("spans") {
        sql(tx.execute("INSERT INTO span_sites VALUES (?1, ?2, ?3, ?4)", params![s(&sp["name"]), s(&sp["module"]), s(&sp["file"]), sp["line"].as_i64()]))?;
    }
    Ok(format!("the code map ({} crates, {} modules, {} items, {} concepts, {} span sites)", list("crates").len(), list("modules").len(), list("items").len(), list("concepts").len(), list("spans").len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the log alone says is left in the world is what the save it ended in holds.
    #[test]
    fn without_an_end_save_the_log_says_what_is_left() {
        let dir = std::env::temp_dir().join(format!("plateau-inspect-db-left-{}", std::process::id()));
        let alive = |inputs: &Inputs, name: &str| -> Vec<(u32, i64)> {
            let db = dir.join(name);
            load(&db, inputs).unwrap();
            let conn = open(&db).unwrap();
            let mut stmt = conn.prepare("SELECT id, alive FROM objects ORDER BY id").unwrap();
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect()
        };
        let mut inputs = Inputs::of_folder(&Path::new(env!("CARGO_MANIFEST_DIR")).join("showcase"));
        let told = alive(&inputs, "with-end.db");
        assert!(told.iter().any(|o| o.1 == 1) && told.iter().any(|o| o.1 == 0), "{told:?}");
        inputs.end = None;
        assert_eq!(alive(&inputs, "without-end.db"), told);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_a_project_from_the_save_and_follow_its_placements_in_the_log() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/corpus/house");
        let path = std::env::temp_dir().join(format!("plateau-inspect-project-{}.db", std::process::id()));
        let inputs = Inputs { start: Some(dir.join("partial.plateau")), log: Some(dir.join("project.jsonl")), ..Inputs::default() };
        load(&path, &inputs).unwrap();
        let db = open(&path).unwrap();
        let p = crate::query::project(&db, 12).unwrap();
        let text = crate::query::project_text(&p);
        assert!(text.contains("3/6 steps complete") && text.contains("next step back") && text.contains("6 stone reserved"), "{text}");
        // The log names the step alone; what it puts down is in the plan, that of the save or of the log.
        let why = |db: &Connection| crate::query::why_text(&crate::query::why(db, 2).unwrap());
        let door = why(&db);
        assert!(door.contains("hobbit-door.wasm") && door.contains("project #12, step entry.door"), "{door}");
        load(&path, &Inputs { start: None, ..inputs.clone() }).unwrap();
        assert_eq!(why(&open(&path).unwrap()), door);
        // What stands for a step is told by the save, whether the step put it there or it was found.
        let end = path.with_extension("plateau");
        let half = std::fs::read_to_string(dir.join("partial.plateau")).unwrap();
        std::fs::write(&end, half.replace("[null,null,null]", "[null,null,null,null,1,2]")).unwrap();
        load(&path, &Inputs { end: Some(end.clone()), ..inputs }).unwrap();
        assert!(why(&open(&path).unwrap()).contains("it is step entry.door of project #12"));
        let _ = (std::fs::remove_file(path), std::fs::remove_file(end));
    }

    #[test]
    fn a_water_check_is_distinct_from_the_wake_it_can_cancel() {
        let dir = std::env::temp_dir().join(format!("plateau-inspect-wick-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dump = include_str!("../../engine/tests/corpus/smart/wick-59.plateau");
        let start = dir.join("start.plateau");
        std::fs::write(&start, dump.replace("\"check_at\":null", "\"check_at\":60")).unwrap();
        let db_path = dir.join("wick.db");
        load(&db_path, &Inputs { start: Some(start), ..Inputs::default() }).unwrap();
        let conn = open(&db_path).unwrap();
        let text = crate::query::why_text(&crate::query::why(&conn, 2).unwrap());
        assert!(text.contains("next wake at tick 60, last reading wet, water check due at tick 60"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_with_start_save_only_marks_start_elements_alive() {
        let dir = std::env::temp_dir().join(format!("plateau-inspect-db-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let start = dir.join("start.plateau");
        let db_path = dir.join("start-only.db");
        std::fs::write(
            &start,
            "plateau-world 15\narea Test\nseed 1\nlife 7 {\"value\":{\"form\":1,\"wake_at\":120,\"stock\":210,\"last\":90},\"refusal\":\"Failed\"}\nelement 7 elements/modules/seed.wasm seed 1 pos 10 0 10 yaw 0 scale 1 size 1.7 after 0\n",
        )
        .unwrap();
        let inputs = Inputs { start: Some(start), ..Inputs::default() };
        load(&db_path, &inputs).unwrap();
        let conn = open(&db_path).unwrap();
        let alive: i64 = conn.query_row("SELECT alive FROM objects WHERE id = 7", [], |r| r.get(0)).unwrap();
        assert_eq!(alive, 1, "start-only save elements must have alive = 1");
        let text = crate::query::why_text(&crate::query::why(&conn, 7).unwrap());
        assert!(text.contains("form 1, next wake at tick 120, last refusal Failed, balance 210 at tick 90"), "{text}");
        conn.execute("UPDATE objects SET next_wake = NULL WHERE id = 7", []).unwrap();
        let text = crate::query::why_text(&crate::query::why(&conn, 7).unwrap());
        assert!(text.contains("stopped until the owner retries"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
