//! `plateau-inspect`, Plateau's inspector (`WORLD_PLAN.md`, phase K): how the SDK, the engine,
//! `play` and `make` work together, and why the world is as it is. It reads what they write (a
//! code map made by `inspect/gen.sh`, action logs, Chrome traces, world saves) into SQLite, and
//! links nothing of theirs, so the engine keeps its invariants whatever the inspector does.
//!
//! - `plateau-inspect codemap --metadata M.json --architecture ARCHITECTURE.md [--rustdoc C.json …]
//!   [--root DIR] --out codemap.json`: the code map (`gen.sh` runs it).
//! - `plateau-inspect load [--db FILE] [--code codemap.json] [--dir FOLDER] [--start S.plateau]
//!   [--end E.plateau] [--log L.jsonl] [--trace T.json]`: the store made again from these (`--dir`:
//!   a folder's `start.plateau`, `end.plateau`, `session.jsonl`, `trace.json`, as `inspect/showcase/`).
//! - `plateau-inspect project <id>` shows the latest saved progress, costs and component IDs.
//! - `plateau-inspect why <id>`: an object's history, from its originals on, each step by its line.
//! - `plateau-inspect trace <seq>`: an action's path: the stages it passed through, in order, with
//!   where each is in the code, what followed it, and what it changed.
//! - `plateau-inspect owns <module>`: what a module owns and who uses it.
//! - `plateau-inspect spans <name> [--top N]`: the longest spans of a name (`chunks`: a frame's chunk
//!   work in `play`), each with where its time went.
//! - `plateau-inspect graph <seq>`: the world's graph after that line, as JSON.
//! - `plateau-inspect rides`: who and what rode on what (phase P), each ride as one history.
//! - `plateau-inspect serve [--port N]`: the views, at `http://127.0.0.1:N/` (7878).
//!
//! `--json` gives `project`, `why`, `trace`, `owns` and `spans` as data. The store is `target/inspect/inspect.db`
//! unless `--db` says otherwise. `plateau inspect …` runs this.

mod codemap;
mod db;
mod history;
mod query;
mod save;
mod serve;
mod trace;

use std::collections::BTreeMap;
use std::path::PathBuf;

const DEFAULT_DB: &str = "target/inspect/inspect.db";

struct Args {
    words: Vec<String>,
    flags: BTreeMap<String, Vec<String>>,
}

impl Args {
    fn of(raw: impl Iterator<Item = String>) -> Args {
        let mut words = Vec::new();
        let mut flags: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let raw: Vec<String> = raw.collect();
        let mut i = 0;
        while i < raw.len() {
            if let Some(flag) = raw[i].strip_prefix("--") {
                let value = raw.get(i + 1).filter(|v| !v.starts_with("--")).cloned();
                i += if value.is_some() { 2 } else { 1 };
                flags.entry(flag.to_string()).or_default().push(value.unwrap_or_default());
            } else {
                words.push(raw[i].clone());
                i += 1;
            }
        }
        Args { words, flags }
    }

    fn one(&self, flag: &str) -> Option<PathBuf> {
        self.flags.get(flag).and_then(|v| v.last()).filter(|v| !v.is_empty()).map(PathBuf::from)
    }

    fn has(&self, flag: &str) -> bool {
        self.flags.contains_key(flag)
    }

    fn db(&self) -> PathBuf {
        self.one("db").unwrap_or_else(|| PathBuf::from(DEFAULT_DB))
    }

    fn word(&self, i: usize, what: &str) -> Result<String, String> {
        self.words.get(i).cloned().ok_or(format!("`{}` needs {what}", self.words[0]))
    }
}

fn read_json(path: &PathBuf) -> Result<serde_json::Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn run(args: &Args) -> Result<String, String> {
    let print = |v: serde_json::Value, text: fn(&serde_json::Value) -> String| if args.has("json") { serde_json::to_string_pretty(&v).unwrap() } else { text(&v) };
    match args.words.first().map(String::as_str) {
        Some("codemap") => {
            let metadata = read_json(&args.one("metadata").ok_or("--metadata (cargo metadata's JSON) is needed")?)?;
            let architecture_path = args.one("architecture").ok_or("--architecture (ARCHITECTURE.md) is needed")?;
            let architecture = std::fs::read_to_string(&architecture_path).map_err(|e| format!("{}: {e}", architecture_path.display()))?;
            // Absolute, as cargo names the crates' manifests.
            let root = args.one("root").unwrap_or_else(|| PathBuf::from(metadata["workspace_root"].as_str().unwrap_or(".")));
            let root = root.canonicalize().map_err(|e| format!("{}: {e}", root.display()))?;
            let mut rustdoc = BTreeMap::new();
            for f in args.flags.get("rustdoc").into_iter().flatten() {
                let path = PathBuf::from(f);
                let ident = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                rustdoc.insert(ident, read_json(&path)?);
            }
            let map = codemap::make(&metadata, &rustdoc, &root, &architecture);
            let out = args.one("out").ok_or("--out is needed")?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&out, serde_json::to_string_pretty(&map).unwrap()).map_err(|e| format!("{}: {e}", out.display()))?;
            let count = |k: &str| map[k].as_array().map_or(0, Vec::len);
            Ok(format!("{}: {} crates, {} modules, {} items, {} concepts, {} span sites", out.display(), count("crates"), count("modules"), count("items"), count("concepts"), count("spans")))
        }
        Some("load") => {
            let mut inputs = args.one("dir").map(|d| db::Inputs::of_folder(&d)).unwrap_or_default();
            inputs.code = args.one("code").or(inputs.code);
            inputs.start = args.one("start").or(inputs.start);
            inputs.end = args.one("end").or(inputs.end);
            inputs.log = args.one("log").or(inputs.log);
            inputs.trace = args.one("trace").or(inputs.trace);
            db::load(&args.db(), &inputs)
        }
        Some("project") => {
            let id: u32 = args.word(1, "a project id")?.parse().map_err(|_| "a project id is a number")?;
            Ok(print(query::project(&db::open(&args.db())?, id)?, query::project_text))
        }
        Some("why") => {
            let id: i64 = args.word(1, "an object's id")?.trim_start_matches('#').parse().map_err(|_| "an id is a number".to_string())?;
            Ok(print(query::why(&db::open(&args.db())?, id)?, query::why_text))
        }
        Some("trace") => {
            let seq: i64 = args.word(1, "a line of the log (its seq)")?.parse().map_err(|_| "a seq is a number".to_string())?;
            Ok(print(query::action_path(&db::open(&args.db())?, seq)?, query::action_path_text))
        }
        Some("spans") => {
            let top = args.one("top").and_then(|t| t.to_string_lossy().parse().ok()).unwrap_or(5);
            Ok(print(query::slowest(&db::open(&args.db())?, &args.word(1, "a span's name")?, top)?, query::slowest_text))
        }
        Some("owns") => Ok(print(query::owns(&db::open(&args.db())?, &args.word(1, "a module")?)?, query::owns_text)),
        Some("graph") => {
            let seq: i64 = args.word(1, "a line of the log (its seq)")?.parse().map_err(|_| "a seq is a number".to_string())?;
            Ok(serde_json::to_string_pretty(&query::graph_at(&db::open(&args.db())?, seq)?).unwrap())
        }
        Some("rides") => {
            let conn = db::open(&args.db())?;
            let mut stmt = conn.prepare("SELECT text FROM rides ORDER BY n").map_err(|e| e.to_string())?;
            let rows: Vec<String> = stmt.query_map([], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
            Ok(if rows.is_empty() { "no rides in the log".into() } else { rows.join("\n") })
        }
        Some("serve") => {
            let port = args.one("port").and_then(|p| p.to_string_lossy().parse().ok()).unwrap_or(7878);
            serve::serve(&args.db(), port).map(|_| String::new())
        }
        _ => Err(include_str!("main.rs").lines().take_while(|l| l.starts_with("//!")).map(|l| l.trim_start_matches("//!").trim_start_matches(' ')).collect::<Vec<_>>().join("\n")),
    }
}

fn main() {
    let args = Args::of(std::env::args().skip(1));
    match run(&args) {
        Ok(text) => {
            if !text.is_empty() {
                println!("{}", text.trim_end());
            }
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
    }

    fn codemap_json() -> &'static str {
        static MAP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        MAP.get_or_init(|| {
            // A code map from the sources alone (`gen.sh` adds rustdoc's), for where each span is opened.
            let metadata = std::process::Command::new(std::env::var("CARGO").unwrap_or("cargo".into())).args(["metadata", "--no-deps", "--format-version", "1"]).current_dir(repo()).output().unwrap();
            let metadata: serde_json::Value = serde_json::from_slice(&metadata.stdout).unwrap();
            let architecture = std::fs::read_to_string(repo().join("ARCHITECTURE.md")).unwrap();
            codemap::make(&metadata, &BTreeMap::new(), &repo(), &architecture).to_string()
        })
    }

    fn showcase_db(name: &str) -> PathBuf {
        let base = std::env::var_os("CARGO_TARGET_TMPDIR").map(PathBuf::from).unwrap_or_else(|| repo().join("target/tmp"));
        let dir = base.join(format!("inspect-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join(format!("{name}.db"));
        let mut inputs = db::Inputs::of_folder(&repo().join("inspect/showcase"));
        let code = dir.join(format!("{name}-codemap.json"));
        std::fs::write(&code, codemap_json()).unwrap();
        inputs.code = Some(code);
        assert!(inputs.log.is_some() && inputs.trace.is_some() && inputs.end.is_some(), "inspect/showcase/ is made by engine/tests/showcase.rs");
        db::load(&db, &inputs).unwrap();
        db
    }

    /// Phase K's first done-when: the showcase's trunk, chopped from the tree it was, shows its
    /// history from being placed to being laid down, each step by its line of the log.
    #[test]
    fn the_trunks_history_is_told_from_planting_to_being_laid_down() {
        let db = showcase_db("why");
        let conn = db::open(&db).unwrap();
        // The trunk: the piece of the cut that was carried.
        let trunk: i64 = conn.query_row("SELECT object FROM events WHERE what = 'carried'", [], |r| r.get(0)).unwrap();
        let v = query::why(&conn, trunk).unwrap();
        let text = query::why_text(&v);
        println!("{text}");
        let steps: Vec<(i64, String)> = v["steps"].as_array().unwrap().iter().filter(|s| s.get("what").is_some()).map(|s| (s["seq"].as_i64().unwrap(), s["what"].as_str().unwrap().to_string())).collect();
        let order = ["placed", "carved", "cut", "cut from", "carried", "laid down"];
        let mut at = 0;
        for want in order {
            let found = steps[at..].iter().position(|(_, w)| w == want).unwrap_or_else(|| panic!("no `{want}` after {:?} in {steps:?}", steps.get(at)));
            at += found + 1;
        }
        // Each step names its line, and the lines are the log's, in order.
        let seqs: Vec<i64> = steps.iter().map(|s| s.0).collect();
        assert!(seqs.windows(2).all(|w| w[0] <= w[1]) && seqs.iter().all(|&s| s >= 1));
        assert!(text.contains("descended from: #1 → #"), "{text}");
        assert!(text.contains("rests_on #") && text.contains("the terrain"), "{text}");
    }

    /// The carve's path: the stages a tiny's carve into the trunk passed through, in order, each
    /// with where it is opened in the code; then the chunks it made stale made again.
    #[test]
    fn a_carves_path_shows_its_stages_in_order() {
        let db = showcase_db("trace");
        let conn = db::open(&db).unwrap();
        let seq: i64 = conn.query_row("SELECT seq FROM events WHERE what = 'carved' ORDER BY seq LIMIT 1", [], |r| r.get(0)).unwrap();
        let v = query::action_path(&conn, seq).unwrap();
        let text = query::action_path_text(&v);
        println!("{text}");
        let names: Vec<&str> = v["stages"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
        let mut at = 0;
        for want in ["apply", "rules", "edit_log", "promote", "commit"] {
            at += names[at..].iter().position(|n| *n == want).unwrap_or_else(|| panic!("no `{want}` in order in {names:?}"));
        }
        let following: Vec<&str> = v["following"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
        assert!(following.contains(&"chunk_sample") && following.contains(&"chunk_mesh"), "{following:?}");
        assert!(text.contains("engine/src/live/action.rs:"), "every stage linked to its code: {text}");
    }

    #[test]
    fn the_graph_is_told_at_any_line_of_the_log() {
        let db = showcase_db("graph");
        let conn = db::open(&db).unwrap();
        let edges = |seq: i64| -> Vec<String> {
            query::graph_at(&conn, seq).unwrap()["edges"].as_array().unwrap().iter().map(|e| format!("{} {} {}", e["kind"].as_str().unwrap(), e["from"].as_str().unwrap(), e["to"].as_str().unwrap())).collect()
        };
        let cut: i64 = conn.query_row("SELECT seq FROM events WHERE what = 'cut'", [], |r| r.get(0)).unwrap();
        assert!(edges(1).iter().any(|e| e == "owned_by element:1 player:local"), "{:?}", edges(1));
        assert!(!edges(cut - 1).iter().any(|e| e.starts_with("derived_from")));
        assert!(edges(cut).iter().any(|e| e.starts_with("derived_from") && e.ends_with("element:1")));
        let last: i64 = conn.query_row("SELECT MAX(seq) FROM actions", [], |r| r.get(0)).unwrap();
        let end: Vec<String> = edges(last);
        assert!(end.iter().any(|e| e.starts_with("rests_on") && e.ends_with("terrain")), "{end:?}");
    }
}
