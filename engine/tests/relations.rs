//! Phase O (`WORLD_PLAN.md`): relations players define. Kinds are declared by element modules as
//! properties, not code: a rope's `rope/tether` (it moves with what it is tied to, and ends when
//! cut), a crank's `crank/powers` (one crank to what it powers, kept by the piece holding its
//! socket when either is cut). Written and ended through `World::apply` (`Relate`, `Unrelate`),
//! checked against their declarations and caps, undone and redone, saved (`relkind`, then `rel`),
//! read by the elements they join, and replayed bit for bit. A module declaring one of the
//! engine's own kinds is refused.

mod made_wrong;

use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::compose::CompiledElement;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::graph::{Cardinality, Declaration, Kind, KindName, Lasting, Node, OnCut, Relation};
use plateau_engine::live::{Action, ActionLog, Actor, Footing, Outcome, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::{Inputs, Limits, Material, PlayerState, laws};

/// The one player of a world played alone.
const LOCAL_PLAYER: &str = "local";

const PERSON: f32 = 1.7;
const ROPE: &str = "elements/modules/rope.wasm";
const CRANK: &str = "elements/modules/crank.wasm";
const LANTERN: &str = "elements/modules/lantern.wasm";
const BOAT: &str = "elements/modules/boat.wasm";
const SLED: &str = "elements/modules/sled.wasm";
/// The crank's socket, in its own frame (`elements/crank/element.rs`), and where its wire is fixed
/// low on the lantern's post.
const SOCKET: [f32; 3] = [0.0, 0.3, 0.09];
const LANTERN_FOOT: [f32; 3] = [0.0, 0.3, 0.0];

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn garden() -> WorldSave {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save
}

fn open(save: WorldSave) -> World {
    World::open(save, None, &repo(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn act(world: &mut World, body: &mut Body, a: Action) -> Outcome {
    world.apply_settled(Actor { id: LOCAL_PLAYER, body }, a)
}

fn place(world: &mut World, body: &mut Body, module: &str, pos: [f32; 3], yaw: f32) -> u32 {
    let placed = act(world, body, Action::Place { module: module.into(), pos, yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: Vec::new() });
    match placed {
        Outcome::Done(s) => s.added[0],
        other => panic!("place {module}: {other:?}"),
    }
}

fn relate(kind: &str, from: Node, to: Node) -> Action {
    Action::Relate { kind: kind.into(), from, to, values: Vec::new(), from_at: None, to_at: None }
}

fn powers(crank: u32, lantern: u32) -> Action {
    Action::Relate { kind: "crank/powers".into(), from: Node::Element(crank), to: Node::Element(lantern), values: Vec::new(), from_at: Some(SOCKET), to_at: Some(LANTERN_FOOT) }
}

fn denied(o: Outcome) -> String {
    match o {
        Outcome::Denied(why) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn laws_hold(world: &mut World) {
    if let Err(e) = laws::world_graph(world).unwrap() {
        panic!("{e}");
    }
}

/// The declared relations of `kind` in the world, as (from, to).
fn of_kind(world: &World, kind: &str) -> Vec<(Node, Node)> {
    world.graph.relations().filter(|r| r.kind.name() == kind).map(|r| (r.from, r.to)).collect()
}

fn cut(world: &mut World, body: &mut Body, id: u32, hit: [f32; 3]) -> (u32, u32) {
    match act(world, body, Action::Cut { id, hit, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) }) {
        Outcome::Done(s) => (s.added[0], s.added[1]),
        other => panic!("cut #{id}: {other:?}"),
    }
}

/// Rows the boat (sat in, seat 0) `strokes` times on the world's clock.
fn row(world: &mut World, body: &mut Body, boat: u32, strokes: usize) {
    for _ in 0..strokes {
        let o = act(world, body, Action::Work { id: boat, control: 0, inputs: Inputs { control: 0, axes: vec![1.0, 0.0], buttons: 0 }, dt: 1.0 / 30.0 });
        assert!(o.is_done(), "rowing: {o:?}");
        if let Outcome::Done(s) = act(world, body, Action::Drive { ticks: 2 })
            && let Err(e) = laws::moves_keep_clear(world, &s.moved)
        {
            panic!("{e}");
        }
    }
}

#[test]
fn a_rope_tethers_a_boat_and_ends_when_cut() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [18.0, 40.0, 36.0], PERSON).unwrap();
    let boat = place(&mut world, &mut body, BOAT, [22.0, -0.3, 36.0], -std::f32::consts::FRAC_PI_2);
    let rope = place(&mut world, &mut body, ROPE, [22.0, -0.3, 34.2], 0.0);
    assert_eq!(world.footing(rope), Some(Footing::Floating), "the rope floats in the pond");
    // Declared by its module, as properties.
    let tether = *world.graph.declaration(Kind::from_name("rope/tether").unwrap()).expect("the rope declares rope/tether");
    assert_eq!((tether.cardinality, tether.moves_with, tether.on_cut, tether.on_move), (Cardinality::OnePerFrom, true, OnCut::Ends, Lasting::Stays));

    // Tied: the boat, rowed east, tows it.
    let tied = act(&mut world, &mut body, relate("rope/tether", Node::Element(rope), Node::Element(boat)));
    assert!(tied.is_done(), "{tied:?}");
    assert_eq!(of_kind(&world, "rope/tether"), vec![(Node::Element(rope), Node::Element(boat))]);
    // One thing to a rope.
    let why = denied(act(&mut world, &mut body, relate("rope/tether", Node::Element(rope), Node::Terrain)));
    assert!(why.contains("terrain"), "{why}");
    laws_hold(&mut world);
    let rower = world.seat_place(boat, 0).unwrap();
    body.feet = [rower.at[0] as f64, rower.at[1] as f64 + 0.2, rower.at[2] as f64 + 0.4];
    assert!(act(&mut world, &mut body, Action::Sit { id: boat, seat: 0 }).is_done());
    let (boat_from, rope_from) = (world.find(boat).unwrap().pos, world.find(rope).unwrap().pos);
    row(&mut world, &mut body, boat, 100);
    let (boat_to, rope_to) = (world.find(boat).unwrap().pos, world.find(rope).unwrap().pos);
    assert!(boat_to[0] > boat_from[0] + 1.0, "rowed east: {boat_from:?} → {boat_to:?}");
    let (went, towed) = (boat_to[0] - boat_from[0], rope_to[0] - rope_from[0]);
    assert!((towed - went).abs() < 0.25 * went, "the rope went with the boat: the boat {went} m, the rope {towed} m");
    assert_eq!(world.footing(rope), Some(Footing::Floating), "still afloat");
    assert_eq!(of_kind(&world, "rope/tether").len(), 1, "still tied");
    laws_hold(&mut world);

    // Cut through, it ties nothing: the boat rows on without its pieces.
    let rope_at = world.find(rope).unwrap().pos;
    let (a, b) = cut(&mut world, &mut body, rope, [rope_at[0] - 0.05, rope_at[1] + 0.05, rope_at[2]]);
    assert!(of_kind(&world, "rope/tether").is_empty(), "cut, the tether ends: {:?}", world.graph.relations().collect::<Vec<_>>());
    let pieces = [world.find(a).unwrap().pos, world.find(b).unwrap().pos];
    body.feet = {
        let r = world.seat_place(boat, 0).unwrap();
        [r.at[0] as f64, r.at[1] as f64, r.at[2] as f64]
    };
    let boat_before = world.find(boat).unwrap().pos;
    row(&mut world, &mut body, boat, 30);
    assert!(world.find(boat).unwrap().pos[0] > boat_before[0] + 0.3, "the boat rows on");
    for (p, was) in [a, b].into_iter().zip(pieces) {
        let now = world.find(p).unwrap().pos;
        assert!((now[0] - was[0]).abs() < 0.2, "piece #{p} was not towed: {was:?} → {now:?}");
    }
    laws_hold(&mut world);
    // Undone, it is the rope again, tied.
    assert!(act(&mut world, &mut body, Action::Leave).is_done());
    assert!(act(&mut world, &mut body, Action::Undo).is_done(), "the leaving undone");
}

#[test]
fn a_crank_powers_a_lantern_and_the_piece_with_its_socket_keeps_it() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [31.0, 5.0, 46.0], PERSON).unwrap();
    let crank = place(&mut world, &mut body, CRANK, [30.0, 0.0, 44.0], 0.0);
    let lantern = place(&mut world, &mut body, LANTERN, [32.0, 0.0, 44.0], 0.0);
    let ps = PlayerState { size: PERSON, ..PlayerState::default() };
    let light = |world: &World| world.scene.lights.get(&(lantern, 1)).map_or(0.0, |l| l.intensity);
    world.tick(0.2, Actor { id: LOCAL_PLAYER, body: &mut body }, &ps, 0, 0);
    assert!(light(&world) < 100.0, "unpowered, it burns as it did: {}", light(&world));

    // Refused: what no one declared, the engine's own kinds, what the declaration does not allow.
    assert!(denied(act(&mut world, &mut body, relate("crank/drives", Node::Element(crank), Node::Element(lantern)))).contains("declares"));
    assert!(denied(act(&mut world, &mut body, relate("rests_on", Node::Element(crank), Node::Element(lantern)))).contains("only the engine"));
    assert!(denied(act(&mut world, &mut body, relate("crank/powers", Node::Element(crank), Node::Terrain))).contains("cannot be the terrain"));
    let numbered = Action::Relate { kind: "crank/powers".into(), from: Node::Element(crank), to: Node::Element(lantern), values: vec![3.0], from_at: None, to_at: None };
    assert!(denied(act(&mut world, &mut body, numbered)).contains("numbers"));

    // Powered: the lantern reads it in its own tick, and burns brighter; the crank turns.
    let powered = act(&mut world, &mut body, powers(crank, lantern));
    assert!(powered.is_done(), "{powered:?}");
    if let Outcome::Done(s) = &powered {
        assert_eq!(s.graph.added.len(), 1, "{:?}", s.graph);
    }
    world.tick(0.2, Actor { id: LOCAL_PLAYER, body: &mut body }, &ps, 0, 0);
    assert_eq!(light(&world), 160.0, "powered, it burns brighter");
    let handle = world.scene.dynamic[&(crank, 1)].instance.rot;
    assert!(handle[3].abs() < 0.9999, "the crank's handle turns: {handle:?}");
    // One crank to a lantern.
    let other = place(&mut world, &mut body, CRANK, [30.0, 0.0, 42.0], 0.0);
    assert!(denied(act(&mut world, &mut body, powers(other, lantern))).contains("only one"));
    laws_hold(&mut world);
    // The neighbourhood Claude is told of names it.
    assert!(world.element_words(lantern).contains("crank/powers by"), "{}", world.element_words(lantern));

    // The lantern sawn through its post: the foot, which holds the socket, is still powered.
    let (lower, upper) = cut(&mut world, &mut body, lantern, [32.0, 1.0, 44.0]);
    assert_eq!(of_kind(&world, "crank/powers"), vec![(Node::Element(crank), Node::Element(lower))], "the lower piece keeps it, not #{upper}");
    // The crank sawn through: its foot, with the socket, powers the lantern's foot.
    let (crank_lower, crank_upper) = cut(&mut world, &mut body, crank, [30.0, 0.7, 44.0]);
    assert_eq!(of_kind(&world, "crank/powers"), vec![(Node::Element(crank_lower), Node::Element(lower))], "not #{crank_upper}");
    laws_hold(&mut world);
    // Undone, the crank is whole and powers the lantern's foot; redone, its foot does again.
    assert!(act(&mut world, &mut body, Action::Undo).is_done());
    assert_eq!(of_kind(&world, "crank/powers"), vec![(Node::Element(crank), Node::Element(lower))]);
    assert!(act(&mut world, &mut body, Action::Redo).is_done());
    assert_eq!(of_kind(&world, "crank/powers"), vec![(Node::Element(crank_lower), Node::Element(lower))]);

    // Ended by hand, and undone.
    let ended = act(&mut world, &mut body, Action::Unrelate { kind: "crank/powers".into(), from: Node::Element(crank_lower), to: Node::Element(lower) });
    assert!(ended.is_done(), "{ended:?}");
    assert!(of_kind(&world, "crank/powers").is_empty());
    assert!(act(&mut world, &mut body, Action::Undo).is_done());
    assert_eq!(of_kind(&world, "crank/powers").len(), 1);
    // Taken away, the wire goes with it.
    assert!(act(&mut world, &mut body, Action::Remove { id: lower }).is_done());
    assert!(of_kind(&world, "crank/powers").is_empty());
    laws_hold(&mut world);
}

#[test]
fn declared_relations_are_saved_and_replay_bit_for_bit() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("relations-replay");
    std::fs::create_dir_all(&dir).unwrap();
    let log_path = dir.join("session.jsonl");
    let _ = std::fs::remove_file(&log_path);
    let mut world = open(garden());
    let start = world.to_save();
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));
    let mut body = Body::standing(&mut world.combined(), [18.0, 40.0, 36.0], PERSON).unwrap();
    let boat = place(&mut world, &mut body, BOAT, [22.0, -0.3, 36.0], -std::f32::consts::FRAC_PI_2);
    let rope = place(&mut world, &mut body, ROPE, [22.0, -0.3, 34.2], 0.0);
    assert!(act(&mut world, &mut body, relate("rope/tether", Node::Element(rope), Node::Element(boat))).is_done());
    let rower = world.seat_place(boat, 0).unwrap();
    body.feet = [rower.at[0] as f64, rower.at[1] as f64 + 0.2, rower.at[2] as f64 + 0.4];
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Sit { id: boat, seat: 0 }).is_done());
    for _ in 0..30 {
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Work { id: boat, control: 0, inputs: Inputs { control: 0, axes: vec![1.0, 0.2], buttons: 0 }, dt: 1.0 / 30.0 });
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Drive { ticks: 2 });
    }
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Leave).is_done());
    body = Body::standing(&mut world.combined(), [31.0, 5.0, 46.0], PERSON).unwrap();
    let crank = place(&mut world, &mut body, CRANK, [30.0, 0.0, 44.0], 0.0);
    let lantern = place(&mut world, &mut body, LANTERN, [32.0, 0.0, 44.0], 0.0);
    assert!(act(&mut world, &mut body, powers(crank, lantern)).is_done());
    cut(&mut world, &mut body, lantern, [32.0, 1.0, 44.0]);
    assert!(act(&mut world, &mut body, Action::Undo).is_done());
    laws_hold(&mut world);
    let mut expected = world.to_save();
    expected.seal(&repo()).unwrap();
    world.set_log(None);
    let text = expected.to_text();
    assert!(text.contains("relkind crank/powers from element to element one_per_to cut anchor remove ends move ends values 0"), "{text}");
    assert!(text.contains("relkind rope/tether from element to element,object one_per_from moves_with cut ends remove ends move stays values 0"), "{text}");
    assert!(text.contains(&format!("rel crank/powers {crank} {lantern} from_at 0 0.3 0.09 to_at 0 0.3 0")), "{text}");
    assert!(text.contains(&format!("rel rope/tether {rope} {boat}")), "{text}");

    // Read back, the same world: and opened from it, the same graph.
    let again = WorldSave::from_text(&text).unwrap();
    assert_eq!(again.to_text(), text);
    let reopened = open(again);
    assert_eq!(reopened.graph, world.graph);

    // Replayed from where it began, the same world, bit for bit.
    let mut replayed = open(start);
    let lines = ActionLog::read(&log_path).unwrap();
    assert!(lines.iter().any(|l| l.action.name() == "relate"));
    replay(&mut replayed, &lines).expect("every logged outcome comes out the same");
    let mut actual = replayed.to_save();
    actual.seal(&repo()).unwrap();
    assert_eq!(actual.to_text(), text, "the same world, bit for bit");
}

#[test]
fn a_module_declaring_an_engine_kind_is_refused() {
    // Its own kinds, put under its name.
    let rope = CompiledElement::load(ROPE, &std::fs::read(repo().join(ROPE)).unwrap(), Limits::default()).unwrap();
    assert_eq!(rope.kinds.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), vec!["rope/tether"]);
    // A module declaring `rests_on`, `derived_from` or `owned_by` is refused, as is one naming
    // another's kind, or one declaring something that makes no sense.
    for (name, to, why) in [("rests_on", 1, "only the engine"), ("owned_by", 1, "only the engine"), ("crank/powers", 1, "another's"), ("tether", 0, "each end")] {
        let loaded = CompiledElement::load("elements/modules/wrong.wasm", &declaring(name, to), Limits::default());
        match loaded {
            Ok(c) => panic!("`{name}` was declared: {:?}", c.kinds),
            Err(e) => assert!(format!("{e:#}").contains(why), "{name}: {e:#}"),
        }
    }
    // Made right, the same module declares `wrong/tether`.
    let right = CompiledElement::load("elements/modules/wrong.wasm", &declaring("tether", 1), Limits::default()).unwrap();
    assert_eq!(right.kinds[0].name.as_str(), "wrong/tether");
    // Not by a save's rule book either.
    let declared = "relkind world/rests_on from element to terrain many holds_up cut ends remove ends move ends values 0";
    assert!(Declaration::parse_record(declared, 1).is_err());
    assert!(Declaration::parse_record("relkind rests_on from element to terrain many cut ends remove ends move ends values 0", 1).is_err());
    assert!(KindName::declared_by("rope", "derived_from").is_err());
    // A rule book's kind is `world/...`, saved and read as a module's.
    let mut world = open(garden());
    let fence = Declaration {
        name: KindName::new("world/x").unwrap(),
        from: plateau_engine::graph::Ends::ELEMENT,
        to: plateau_engine::graph::Ends::ELEMENT,
        cardinality: Cardinality::Many,
        holds_up: false,
        moves_with: false,
        acyclic: true,
        on_cut: OnCut::Each,
        on_remove: Lasting::Stays,
        on_move: Lasting::Stays,
        length: false,
        values: 2,
    };
    world.declare_world_kind(fence, "fenced_with").unwrap();
    assert!(world.declare_world_kind(fence, "rests_on").is_err());
    let text = world.to_save().to_text();
    assert!(text.contains("relkind world/fenced_with from element to element many acyclic cut each remove stays move stays values 2"), "{text}");
    assert_eq!(open(WorldSave::from_text(&text).unwrap()).graph, world.graph);
}

#[test]
fn an_acyclic_kind_leads_nowhere_back_and_each_piece_of_a_cut_keeps_its_relation() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [31.0, 5.0, 46.0], PERSON).unwrap();
    let fence = Declaration {
        name: KindName::new("world/x").unwrap(),
        from: plateau_engine::graph::Ends::ELEMENT,
        to: plateau_engine::graph::Ends::ELEMENT | plateau_engine::graph::Ends::CHARACTER,
        cardinality: Cardinality::Many,
        holds_up: false,
        moves_with: false,
        acyclic: true,
        on_cut: OnCut::Each,
        on_remove: Lasting::Stays,
        on_move: Lasting::Stays,
        length: false,
        values: 1,
    };
    world.declare_world_kind(fence, "guards").unwrap();
    let a = place(&mut world, &mut body, CRANK, [30.0, 0.0, 44.0], 0.0);
    let b = place(&mut world, &mut body, LANTERN, [32.0, 0.0, 44.0], 0.0);
    let guards = |from: u32, to: Node| Action::Relate { kind: "world/guards".into(), from: Node::Element(from), to, values: vec![2.5], from_at: None, to_at: None };
    assert!(act(&mut world, &mut body, guards(a, Node::Element(b))).is_done());
    assert!(denied(act(&mut world, &mut body, guards(b, Node::Element(a)))).contains("lead back"));
    assert!(act(&mut world, &mut body, guards(a, Node::Player("ana".into()))).is_done(), "a character may be guarded");
    // Each piece of the lantern keeps it; the lantern itself stays, as history.
    let (lower, upper) = cut(&mut world, &mut body, b, [32.0, 1.0, 44.0]);
    let kept = of_kind(&world, "world/guards");
    for piece in [lower, upper, b] {
        assert!(kept.contains(&(Node::Element(a), Node::Element(piece))), "#{piece}: {kept:?}");
    }
    let rel = world.graph.relations().find(|r| r.kind.name() == "world/guards" && r.to == Node::Element(lower)).unwrap();
    assert_eq!(rel.data.declared().values(), &[2.5]);
    laws_hold(&mut world);
    // Saved and opened again, the same graph: and the id of what was cut, kept as history, is
    // given to nothing new.
    let saved = world.to_save().to_text();
    let mut again = open(WorldSave::from_text(&saved).unwrap());
    assert_eq!(again.graph, world.graph);
    let c = place(&mut again, &mut body, CRANK, [30.0, 0.0, 42.0], 0.0);
    assert!(c > upper, "#{c}");
    assert!(Relation::parse_record(&format!("rel world/guards {a} {b} values 2.5"), 1).is_ok());
}

/// Where the element `id` is.
fn pos(world: &World, id: u32) -> [f32; 3] {
    world.find(id).unwrap().pos
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]) * (a[k] - b[k])).sum::<f32>().sqrt()
}

/// The player as the scripts see them, standing as `body` does.
fn standing(body: &Body) -> PlayerState {
    let feet = body.feet.map(|c| c as f32);
    PlayerState { feet, eye: [feet[0], feet[1] + 0.9 * PERSON, feet[2]], size: PERSON, grounded: true, ..PlayerState::default() }
}

/// `F` pressed on the element `id` by `who`: what it said.
fn press(world: &mut World, who: &str, body: &mut Body, id: u32) -> Vec<String> {
    let ps = standing(body);
    world.interact(Actor { id: who, body }, &ps, id, 0).into_iter().filter_map(|a| a.said).collect()
}

/// `who` walks to `(x, z)` on the ground in steps of `step` metres, the world's clock ticking a
/// thirtieth of a second a step: the farthest the element `id` was from their hand on the way.
fn walk(world: &mut World, who: &str, body: &mut Body, to: [f32; 2], step: f32, id: u32) -> f32 {
    let mut farthest = 0.0f32;
    loop {
        let (dx, dz) = (to[0] - body.feet[0] as f32, to[1] - body.feet[2] as f32);
        let left = (dx * dx + dz * dz).sqrt();
        let k = if left <= step { 1.0 } else { step / left };
        let (x, z) = (body.feet[0] as f32 + dx * k, body.feet[2] as f32 + dz * k);
        let y = world.ground_height(x, z).unwrap();
        body.feet = [x as f64, y as f64, z as f64];
        let ps = standing(body);
        world.tick(1.0 / 30.0, Actor { id: who, body }, &ps, 0, 0);
        let hand = [x, y + 0.5 * PERSON, z];
        farthest = farthest.max(dist(hand, pos(world, id)));
        if left <= step {
            return farthest;
        }
    }
}

#[test]
fn a_sled_takes_its_lead_itself_and_is_drawn_after_whoever_holds_it() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sled-replay");
    std::fs::create_dir_all(&dir).unwrap();
    let log_path = dir.join("session.jsonl");
    let _ = std::fs::remove_file(&log_path);
    let mut world = open(garden());
    let start = world.to_save();
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    let sled = place(&mut world, &mut body, SLED, [36.0, 0.5, 44.8], 0.0);
    assert_eq!(world.footing(sled), Some(Footing::Loose), "it lies loose on the lawn");
    let lead = *world.graph.declaration(Kind::from_name("sled/lead").unwrap()).expect("the sled declares sled/lead");
    assert!(lead.moves_with && lead.length && lead.values == 1, "{lead:?}");

    // `F` on it: the sled asks for its own lead to be taken by whoever pressed it, as theirs.
    let said = press(&mut world, LOCAL_PLAYER, &mut body, sled);
    assert!(said.iter().any(|s| s.contains("take its lead")), "{said:?}");
    let me = Node::Player(LOCAL_PLAYER.into());
    assert_eq!(of_kind(&world, "sled/lead"), vec![(Node::Element(sled), me.clone())]);
    let rel = world.graph.relations().find(|r| r.kind.name() == "sled/lead").unwrap();
    assert_eq!(rel.data.declared().values(), &[1.6], "its lead is 1.6 m long");
    laws_hold(&mut world);

    // Within its lead's length it stays where it is: slack.
    let at = pos(&world, sled);
    walk(&mut world, LOCAL_PLAYER, &mut body, [36.4, 46.0], 0.08, sled);
    assert_eq!(pos(&world, sled), at, "slack, it is not drawn");

    // Walked six metres east, it is drawn after them over the lawn, its lead never much longer
    // than it is, and it rests on the ground where it is.
    let farthest = walk(&mut world, LOCAL_PLAYER, &mut body, [42.4, 46.0], 0.08, sled);
    let now = pos(&world, sled);
    assert!(now[0] - at[0] > 4.5, "drawn east: {at:?} → {now:?}");
    assert!(farthest < 1.6 + 0.15, "the lead held it within its length: {farthest} m at most");
    assert_eq!(world.footing(sled), Some(Footing::Loose));
    assert!(!world.graph.supports_of(sled).is_empty(), "it rests on the ground");
    assert!((now[1] - world.ground_height(now[0], now[2]).unwrap()).abs() < 0.12, "on the lawn, not lifted: {now:?}");
    laws_hold(&mut world);

    // Pressed again, it lets go of its lead; walked on, it stays where it was left.
    press(&mut world, LOCAL_PLAYER, &mut body, sled);
    assert!(of_kind(&world, "sled/lead").is_empty());
    let left = pos(&world, sled);
    walk(&mut world, LOCAL_PLAYER, &mut body, [44.0, 44.0], 0.08, sled);
    assert_eq!(pos(&world, sled), left, "let go, it is drawn no more");
    // Undone, its lead is held again.
    assert!(act(&mut world, &mut body, Action::Undo).is_done());
    assert_eq!(of_kind(&world, "sled/lead"), vec![(Node::Element(sled), me)]);
    laws_hold(&mut world);

    // Replayed from where it began, the same world, bit for bit: what the sled asked and how it
    // was drawn are in the log.
    world.set_log(None);
    let mut expected = world.to_save();
    expected.seal(&repo()).unwrap();
    let lines = ActionLog::read(&log_path).unwrap();
    assert!(lines.iter().any(|l| l.action.name() == "draw") && lines.iter().any(|l| l.action.name() == "relate"));
    let mut replayed = open(start);
    replay(&mut replayed, &lines).expect("every logged outcome comes out the same");
    let mut actual = replayed.to_save();
    actual.seal(&repo()).unwrap();
    assert_eq!(actual.to_text(), expected.to_text(), "the same world, bit for bit");
}

#[test]
fn an_element_writes_only_its_own_kinds_and_as_the_rule_book_lets_whoever_asked() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    let alice = "alice";
    let sled = match world.apply_settled(Actor { id: alice, body: &mut body }, Action::Place { module: SLED.into(), pos: [36.0, 0.5, 44.8], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: Vec::new() }) {
        Outcome::Done(s) => s.added[0],
        other => panic!("{other:?}"),
    };
    // The garden is alice's: a visitor may move only what they own.
    let mut area = plateau_engine::AreaPolicy::owned([0, 0], alice);
    area.visitor_policy = plateau_engine::RolePolicy { cut_carry: plateau_engine::CutCarryPolicy::OwnOnly, ..plateau_engine::RolePolicy::full() };
    world.rules.set_area(area);
    let said = press(&mut world, "bob", &mut body, sled);
    assert!(said.iter().any(|s| s.contains("only modify objects you own")), "bob may not lead alice's sled: {said:?}");
    assert!(of_kind(&world, "sled/lead").is_empty());

    // The rule book asks a declared relation as it asks `owned_by`: lent to bob, he may.
    let lent = Declaration {
        name: KindName::new("world/x").unwrap(),
        from: plateau_engine::graph::Ends::ELEMENT,
        to: plateau_engine::graph::Ends::CHARACTER,
        cardinality: Cardinality::Many,
        holds_up: false,
        moves_with: false,
        acyclic: false,
        on_cut: OnCut::Each,
        on_remove: Lasting::Ends,
        on_move: Lasting::Stays,
        length: false,
        values: 0,
    };
    world.declare_world_kind(lent, "lent_to").unwrap();
    assert!(world.grant("world/nothing").is_err(), "a kind no one declared is granted nothing");
    let rope = place(&mut world, &mut body, ROPE, [33.0, 0.5, 44.0], 0.0);
    assert!(world.grant("rope/tether").is_err(), "a kind joining no character grants nothing: #{rope}");
    world.grant("world/lent_to").unwrap();
    let lend = Action::Relate { kind: "world/lent_to".into(), from: Node::Element(sled), to: Node::Player("bob".into()), values: Vec::new(), from_at: None, to_at: None };
    assert!(world.apply_settled(Actor { id: alice, body: &mut body }, lend).is_done());
    let said = press(&mut world, "bob", &mut body, sled);
    assert!(said.iter().any(|s| s.contains("take its lead")), "{said:?}");
    assert_eq!(of_kind(&world, "sled/lead"), vec![(Node::Element(sled), Node::Player("bob".into()))]);
    // Not a kind the sled's module does not declare: a crank asking for the sled's lead would be
    // refused (`ask_ties`), as would carol, to whom nothing is lent.
    let lead = Action::Relate { kind: "sled/lead".into(), from: Node::Element(sled), to: Node::Player("carol".into()), values: vec![1.6], from_at: None, to_at: None };
    assert!(denied(world.apply_settled(Actor { id: "carol", body: &mut body }, lead)).contains("own"));
    laws_hold(&mut world);

    // Saved with its grant, read back the same.
    let text = world.to_save().to_text();
    assert!(text.contains("grant world/lent_to\n"), "{text}");
    let again = WorldSave::from_text(&text).unwrap();
    assert!(again.rules.grants.contains("world/lent_to"));
    assert_eq!(again.to_text(), text);
    // A grant of a kind the save does not declare is refused.
    assert!(WorldSave::from_text(&text.replace("grant world/lent_to", "grant world/borrowed")).is_err());
}

#[test]
fn a_tie_of_some_length_draws_only_once_taut() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [18.0, 40.0, 36.0], PERSON).unwrap();
    let boat = place(&mut world, &mut body, BOAT, [22.0, -0.3, 36.0], -std::f32::consts::FRAC_PI_2);
    let sled = place(&mut world, &mut body, SLED, [22.0, -0.3, 33.4], 0.0);
    assert_eq!(world.footing(sled), Some(Footing::Floating), "the sled floats in the pond");
    // Its lead tied to the boat, three metres long.
    let tie = Action::Relate { kind: "sled/lead".into(), from: Node::Element(sled), to: Node::Element(boat), values: vec![3.0], from_at: None, to_at: None };
    assert!(act(&mut world, &mut body, tie).is_done());
    let short = Action::Relate { kind: "sled/lead".into(), from: Node::Element(sled), to: Node::Element(boat), values: vec![-1.0], from_at: None, to_at: None };
    assert!(denied(act(&mut world, &mut body, short)).contains("less than nought"));
    let rower = world.seat_place(boat, 0).unwrap();
    body.feet = [rower.at[0] as f64, rower.at[1] as f64 + 0.2, rower.at[2] as f64 + 0.4];
    assert!(act(&mut world, &mut body, Action::Sit { id: boat, seat: 0 }).is_done());
    let (b0, s0) = (pos(&world, boat), pos(&world, sled));
    // Rowed a little, the tie is slack: the sled stays.
    let mut stroke = 0;
    while dist(pos(&world, boat), pos(&world, sled)) < 2.9 && stroke < 200 {
        row(&mut world, &mut body, boat, 1);
        stroke += 1;
        if dist(pos(&world, boat), pos(&world, sled)) < 2.9 {
            assert_eq!(pos(&world, sled), s0, "slack, it stays: stroke {stroke}");
        }
    }
    // Rowed on, it is towed, its tie no longer than three metres (and a little, a stroke's).
    row(&mut world, &mut body, boat, 100);
    let (b1, s1) = (pos(&world, boat), pos(&world, sled));
    let boat_went = dist(b0, b1);
    assert!(boat_went > 1.5, "the boat rowed: {b0:?} → {b1:?}");
    assert!(dist(s0, s1) > 0.5 * (boat_went - 3.0), "the sled was towed: {s0:?} → {s1:?}");
    assert!(dist(b1, s1) < 3.0 + 0.3, "within its length: {}", dist(b1, s1));
    assert_eq!(world.footing(sled), Some(Footing::Floating), "and afloat");
    laws_hold(&mut world);
}

/// A module that answers `declares` with one kind named `name`, from an element to `to` (bits).
fn declaring(name: &str, to: u8) -> Vec<u8> {
    let le = |v: u32| v.to_le_bytes().iter().map(|b| format!("\\{b:02x}")).collect::<String>();
    // The record at 4096: its name at 4200, from an element (1), to `to`, many, no flags, ends
    // when cut, no numbers.
    let record = format!("{}{}\\01\\{to:02x}\\00\\00\\00\\00\\00\\00\\00\\00\\00\\00{}", le(4200), le(name.len() as u32), le(0));
    let area = made_wrong::area(made_wrong::GROUND);
    let tail = area.rfind(')').unwrap();
    let mut module = area[..tail].to_string();
    module.push_str(&format!(
        r#"  (data (i32.const 4096) "{record}")
  (data (i32.const 4200) "{name}")
  (func (export "declares") (result i32)
    (i32.store (i32.const 40) (i32.const 4096))
    (i32.store (i32.const 44) (i32.const 1))
    (i32.const 40))
  (func (export "cabi_post_declares") (param i32)))
"#
    ));
    wat::parse_str(module).unwrap()
}
