//! Phase K (`WORLD_PLAN.md`): the showcase kept for the inspector (`inspect/showcase/`): a tree
//! placed, a hill raised, a tiny's home carved into the trunk, a cave dug, the tree chopped, the
//! trunk carried and laid down as a bridge, the move undone and redone. Kept are the save it began
//! from, its action log, the save it ended with, and a Chrome trace of the engine's spans (the
//! chunks each action made stale made again, as the window would). `PLATEAU_KEEP=1` writes them
//! again; otherwise the saves and the log made must be the ones kept, and the trace has every
//! action's span. Alone in its own test binary: tracing's interest is process-wide.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use plateau_engine::body::Body;
use plateau_engine::chunk;
use plateau_engine::compose::{Composed, euler_quat};
use plateau_engine::cut::placement_pos_for_aim;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, SculptTarget, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::rings;
use plateau_engine::{Limits, Material};

const PERSON: f32 = 1.7;
const TINY: f32 = 0.017;
const LAWN: [f32; 3] = [38.0, 0.0, 50.0];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// A span not yet closed: its name, its fields as JSON members, when it was first entered, and how
/// many handles to it there are.
struct Open {
    name: &'static str,
    args: String,
    at: Option<Instant>,
    refs: usize,
}

/// Writes every span of Plateau's crates as a Chrome trace event (`"ph":"X"`), as `play --trace`
/// does: what the inspector reads.
struct ChromeTrace {
    open: Mutex<HashMap<u64, Open>>,
    out: Mutex<String>,
    next: AtomicU64,
    start: Instant,
}

/// A span's fields, as the members of a JSON object.
#[derive(Default)]
struct Args(String);

impl Args {
    fn member(&mut self, name: &str, value: String) {
        if !self.0.is_empty() {
            self.0.push(',');
        }
        let _ = write!(self.0, "{}:{value}", json_string(name));
    }
}

impl tracing::field::Visit for Args {
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.member(field.name(), value.to_string());
    }
    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.member(field.name(), value.to_string());
    }
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.member(field.name(), json_string(value));
    }
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.member(field.name(), json_string(format!("{value:?}").trim_matches('"')));
    }
}

fn json_string(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}

impl tracing::Subscriber for ChromeTrace {
    fn enabled(&self, meta: &tracing::Metadata<'_>) -> bool {
        meta.target().starts_with("plateau")
    }
    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        let id = 1 + self.next.fetch_add(1, Ordering::Relaxed);
        let mut args = Args::default();
        span.record(&mut args);
        self.open.lock().unwrap().insert(id, Open { name: span.metadata().name(), args: args.0, at: None, refs: 1 });
        tracing::span::Id::from_u64(id)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, _: &tracing::Event<'_>) {}
    fn enter(&self, id: &tracing::span::Id) {
        if let Some(open) = self.open.lock().unwrap().get_mut(&id.into_u64()) {
            open.at.get_or_insert_with(Instant::now);
        }
    }
    fn exit(&self, _: &tracing::span::Id) {}
    fn clone_span(&self, id: &tracing::span::Id) -> tracing::span::Id {
        if let Some(open) = self.open.lock().unwrap().get_mut(&id.into_u64()) {
            open.refs += 1;
        }
        id.clone()
    }
    fn try_close(&self, id: tracing::span::Id) -> bool {
        let mut open = self.open.lock().unwrap();
        let Some(o) = open.get_mut(&id.into_u64()) else { return false };
        o.refs -= 1;
        if o.refs > 0 {
            return false;
        }
        let o = open.remove(&id.into_u64()).unwrap();
        let Some(at) = o.at else { return true };
        let ts = at.duration_since(self.start).as_secs_f64() * 1e6;
        let dur = at.elapsed().as_secs_f64() * 1e6;
        let _ = writeln!(
            self.out.lock().unwrap(),
            "{{\"name\":{},\"cat\":\"plateau\",\"ph\":\"X\",\"ts\":{ts:.3},\"dur\":{dur:.3},\"pid\":1,\"tid\":1,\"args\":{{{}}}}},",
            json_string(o.name),
            o.args
        );
        true
    }
}

/// Makes again the chunks about `body` that the changes since the last call made stale, at a
/// person's levels, as the window does after each action.
fn remake_chunks(world: &mut World, body: &Body) -> usize {
    let changes = world.take_changes();
    let eye = [body.feet[0], body.feet[1] + 0.9 * PERSON as f64, body.feet[2]];
    let wanted = rings::wanted(eye, PERSON);
    let mut made = 0;
    for (log, stale) in changes.composed {
        let mut region = Composed::new(&mut world.region.region, log);
        for &key in wanted.iter().filter(|&&k| stale.affects(k, rings::finest(PERSON))) {
            chunk::make_for(&mut region, key, rings::finest(PERSON)).unwrap();
            made += 1;
        }
    }
    made
}

/// The showcase, played: the start's save text, the log's path is where it was written.
fn play(log_path: &std::path::Path) -> (String, String) {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
    let mut world = World::open(save, None, &repo_root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
    let start = world.to_save().to_text();
    world.set_log(Some(ActionLog::create(log_path).unwrap()));
    let mut body = Body::standing(&mut world.combined(), [LAWN[0] as f64 - 3.0, 40.0, LAWN[2] as f64], PERSON).unwrap();
    let act = |world: &mut World, body: &mut Body, action: Action| {
        let outcome = world.apply(Actor { id: "local", body: &mut *body }, action);
        remake_chunks(world, body);
        outcome
    };

    // A tree on the lawn, a hill beside it.
    let place = Action::Place { module: "elements/modules/tree.wasm".into(), pos: LAWN, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: None, params: Vec::new() };
    let tree = match act(&mut world, &mut body, place) {
        Outcome::Done(s) => s.added[0],
        other => panic!("the tree was not placed: {other:?}"),
    };
    let hill = Edit::add(Shape::Sphere { radius: 1.2 }, [LAWN[0] + 4.0, -0.4, LAWN[2]], 0.3, Material::Soil, PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: hill, hit: [LAWN[0] + 4.0, 0.0, LAWN[2]], tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }).is_done());
    // A tiny's home in the trunk, a cave in the hill.
    let pos = world.find(tree).unwrap().pos;
    let at = [pos[0], pos[1] + 0.3, pos[2]];
    let home = Edit::carve(Shape::Sphere { radius: 0.02 }, at, 0.007, None, TINY);
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: home, hit: at, tool: Tool::Saw, target: SculptTarget::Element(tree) }).is_done());
    let cave = Edit::carve(Shape::Sphere { radius: 0.3 }, [LAWN[0] + 4.0, 0.5, LAWN[2]], 0.1, None, PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: cave, hit: [LAWN[0] + 4.0, 0.7, LAWN[2]], tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } }).is_done());

    // A shovel does not chop it; a saw does, and the top topples.
    let chop_at = [pos[0], pos[1] + 0.9, pos[2]];
    let cut = |tool| Action::Cut { id: tree, hit: chop_at, dir: [1.0, 0.0, 0.0], tool, material: Some(Material::Wood) };
    assert!(matches!(act(&mut world, &mut body, cut(Tool::Shovel)), Outcome::Denied(_)));
    let trunk = match act(&mut world, &mut body, cut(Tool::Saw)) {
        Outcome::Done(s) => s.added[1],
        other => panic!("not chopped: {other:?}"),
    };

    // Carried, and laid down across the lawn to the west as a bridge.
    assert!(act(&mut world, &mut body, Action::Grab { id: trunk }).is_done());
    let phys = world.physics_of(trunk).unwrap();
    let rot = euler_quat(0.0, std::f32::consts::FRAC_PI_2, 0.0);
    let lawn_y = Body::standing(&mut world.combined(), [LAWN[0] as f64 - 8.0, 40.0, LAWN[2] as f64 - 4.0], PERSON).unwrap().feet[1];
    let aim = [LAWN[0] - 8.0, lawn_y as f32, LAWN[2] - 4.0];
    let at = placement_pos_for_aim(&phys, aim, rot, 1.0);
    assert!(act(&mut world, &mut body, Action::Drop { pos: at, rot }).is_done());
    world.finish_all_falls(None);

    // The move undone, and done again.
    assert!(act(&mut world, &mut body, Action::Undo).is_done());
    assert!(act(&mut world, &mut body, Action::Redo).is_done());
    world.set_log(None);
    (start, world.to_save().to_text())
}

#[test]
fn the_showcase_kept_for_the_inspector_is_the_showcase_played() {
    let kept = repo_root().join("inspect/showcase");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("showcase");
    std::fs::create_dir_all(&dir).unwrap();
    let log_path = dir.join("session.jsonl");
    let trace = std::sync::Arc::new(ChromeTrace { open: Mutex::new(HashMap::new()), out: Mutex::new(String::new()), next: AtomicU64::new(0), start: Instant::now() });
    let (start, end) = tracing::subscriber::with_default(trace.clone(), || play(&log_path));
    let log = std::fs::read_to_string(&log_path).unwrap();
    let events = trace.out.lock().unwrap().clone();
    let trace_text = format!("[\n{}]\n", events.trim_end().trim_end_matches(','));

    // Every action has its span, by its line of the log.
    let lines = log.lines().count() - 1;
    let traced: Vec<serde_json::Value> = serde_json::from_str(&trace_text).unwrap();
    let mut seqs: Vec<u64> = traced.iter().filter(|e| e["name"] == "apply").filter_map(|e| e["args"]["seq"].as_u64()).collect();
    seqs.sort_unstable();
    assert_eq!(seqs, (1..=lines as u64).collect::<Vec<_>>(), "an apply span for each line of the log");
    for stage in ["tool", "rules", "promote", "edit_log", "commit", "chunk_sample", "chunk_mesh"] {
        assert!(traced.iter().any(|e| e["name"] == stage), "no `{stage}` span in the trace");
    }

    let files = [("start.plateau", start), ("session.jsonl", log), ("end.plateau", end)];
    if std::env::var_os("PLATEAU_KEEP").is_some() {
        std::fs::create_dir_all(&kept).unwrap();
        for (name, text) in &files {
            std::fs::write(kept.join(name), text).unwrap();
        }
        std::fs::write(kept.join("trace.json"), &trace_text).unwrap();
        return;
    }
    for (name, text) in &files {
        let was = std::fs::read_to_string(kept.join(name)).unwrap_or_default();
        assert!(&was == text, "inspect/showcase/{name} is not the showcase played: write it again with PLATEAU_KEEP=1");
    }
}
