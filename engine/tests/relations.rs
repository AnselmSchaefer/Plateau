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
use plateau_engine::rules::LOCAL_PLAYER;
use plateau_engine::{Inputs, Limits, Material, PlayerState, laws};

const PERSON: f32 = 1.7;
const ROPE: &str = "elements/modules/rope.wasm";
const CRANK: &str = "elements/modules/crank.wasm";
const LANTERN: &str = "elements/modules/lantern.wasm";
const BOAT: &str = "elements/modules/boat.wasm";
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
