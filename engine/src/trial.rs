//! The tests an entry of the Gallery carries (ISLAND_PLAN.md, I4), and an upgrade tried on a copy
//! of a world.
//!
//! A test (`Case`) is data: a site, who stands by, what is done to the element or by the character,
//! and what must then be so. It asks for nothing the world does not do for a player, and it is run
//! in a world of its own (`run`: open ground, dry, with a puddle at the other site), so it comes to
//! the same on every machine and no kept world is touched. A made folder keeps its tests in
//! `tests.json`; published, they are its author's word on what it does (`gallery::Authored`), and
//! what is made of it is held to them too (`revision::inherit`).
//!
//! `on_copy` opens a copy of a save, makes one upgrade in it, runs its clock on, and undoes and
//! redoes it, so that its owner sees what would come of it before anything is changed.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::body::{Body, Intent};
use crate::compose::PlacedElement;
use crate::edit::{Edit, SavedTile, Shape, WorldSave};
use crate::gallery::{Kind, Observed};
use crate::live::{Action, Actor, Outcome, Refusal, SculptTarget, Upgrade, World};
use crate::math::Exact;
use crate::modules::ModuleCheck;
use crate::water::{WaterBasin, WaterBody};
use crate::{Limits, PlayerState, Region, SIZES, SMALLEST};

/// The most tests an entry carries, steps a test has, and seconds of the world's clock it runs.
pub const MOST_CASES: usize = 32;
pub const MOST_STEPS: usize = 32;
pub const MOST_SECONDS: f32 = 600.0;
/// The seed a tested thing is placed with: as it is judged and observed.
const SEED: u64 = 1;
const LONGEST_NAME: usize = 80;
/// Who tries it.
const TRIER: &str = "trier";
/// The ticks a frame runs, as a window's does at its slowest.
const FRAME: f32 = 4.0 / 60.0;
/// Where the dry site and the wet one are on the ground they are tried on.
const DRY: [f32; 2] = [16.0, 32.0];
const WET: [f32; 2] = [48.0, 32.0];

/// One test: a site, and steps taken in order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub name: String,
    /// Whether its foot stands in a puddle, a few centimetres deep.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wet: bool,
    /// How tall whoever tries it is (metres; a character is as tall as it is).
    #[serde(default = "person", skip_serializing_if = "is_person")]
    pub size: f32,
    /// How large it is placed.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub scale: f32,
    /// What it is given, by the names it declares.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, f32>,
    pub steps: Vec<Step>,
}

/// One step of a test.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Step {
    /// The world's clock runs on this many seconds.
    Wait(f32),
    /// A ball is carved out of an element: where, in its own metres, and how large.
    Carve { at: [f32; 3], radius: f32 },
    /// A character walks ahead this many seconds.
    Walk(f32),
    /// All of this is so now.
    Expect(Expect),
}

/// What must be so. Everything an element is asked is in its own metres, at scale one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    /// The form its life is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    /// Points within its solids, or outside everything solid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub solid: Vec<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open: Vec<[f32; 3]>,
    /// How tall it is, an element by its solids, from the least to the most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tall: Option<[f32; 2]>,
    /// How far a character has come from where it began, across the ground (metres).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub went: Option<[f32; 2]>,
    /// How much a character can carry (kg).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carries: Option<[f32; 2]>,
    /// What it is observed to offer or do (`Observed::capabilities`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub can: Vec<String>,
}

/// An inherited test changed or left out on purpose, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Changed {
    pub name: String,
    pub why: String,
}

/// The tests of an entry (`tests.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tests {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<Case>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<Changed>,
}

/// A test that was run: what broke it, if anything did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tried {
    pub name: String,
    pub broke: Option<String>,
}

fn person() -> f32 {
    SIZES[1].1
}

fn is_person(v: &f32) -> bool {
    *v == person()
}

fn one() -> f32 {
    1.0
}

fn is_one(v: &f32) -> bool {
    *v == 1.0
}

impl Tests {
    pub fn is_empty(&self) -> bool {
        self.cases.is_empty() && self.changed.is_empty()
    }

    /// Whether these can be a `kind`'s tests: few enough, each named once, asking only what a
    /// `kind` can be asked, and each asking something.
    pub fn check(&self, kind: Kind) -> Result<(), String> {
        if self.cases.len() > MOST_CASES || self.changed.len() > MOST_CASES {
            return Err(format!("an entry has at most {MOST_CASES} tests"));
        }
        let mut names = BTreeSet::new();
        for case in &self.cases {
            if !names.insert(&case.name) {
                return Err(format!("two tests are named {:?}", case.name));
            }
            case.check(kind).map_err(|why| format!("the test {:?}: {why}", case.name))?;
        }
        for c in &self.changed {
            if c.why.trim().is_empty() || c.why.len() > 400 {
                return Err(format!("say why the test {:?} is changed, in 1 to 400 bytes", c.name));
            }
        }
        Ok(())
    }
}

impl Case {
    fn check(&self, kind: Kind) -> Result<(), String> {
        if self.name.trim().is_empty() || self.name.len() > LONGEST_NAME {
            return Err(format!("a test's name must be 1 to {LONGEST_NAME} bytes"));
        }
        if self.steps.is_empty() || self.steps.len() > MOST_STEPS {
            return Err(format!("it must have 1 to {MOST_STEPS} steps"));
        }
        if !(0.02..=4.0).contains(&self.size) || !(0.01..=10.0).contains(&self.scale) {
            return Err("its size must be 0.02 to 4 m and its scale 0.01 to 10".into());
        }
        if self.params.values().any(|v| !v.is_finite()) {
            return Err("what it is given must be finite".into());
        }
        let near = |p: &[f32; 3]| p.iter().all(|c| c.abs() <= 1000.0);
        let range = |r: &Option<[f32; 2]>| r.is_none_or(|[lo, hi]| lo.is_finite() && hi.is_finite() && lo <= hi);
        let mut seconds = 0.0;
        for step in &self.steps {
            match (step, kind) {
                (Step::Wait(s) | Step::Walk(s), _) if !(0.0..=MOST_SECONDS).contains(s) => {
                    return Err(format!("a step takes 0 to {MOST_SECONDS} s"));
                }
                (Step::Walk(_), Kind::Element) => return Err("an element does not walk".into()),
                (Step::Carve { .. }, Kind::Character) => return Err("a character is not carved".into()),
                (Step::Wait(s) | Step::Walk(s), _) => seconds += s,
                (Step::Carve { at, radius }, _) if !near(at) || !(0.001..=100.0).contains(radius) => {
                    return Err("it carves where it cannot".into());
                }
                (Step::Carve { .. }, _) => {}
                (Step::Expect(e), _) => {
                    if *e == Expect::default() {
                        return Err("it expects nothing".into());
                    }
                    if !e.solid.iter().chain(&e.open).all(near) || ![e.tall, e.went, e.carries].iter().all(range) {
                        return Err("it expects what no number can be".into());
                    }
                    let foreign = match kind {
                        Kind::Character => e.form.is_some() || !e.solid.is_empty() || !e.open.is_empty(),
                        _ => e.went.is_some() || e.carries.is_some(),
                    };
                    if foreign {
                        return Err(format!("it expects what no {} has", kind.name()));
                    }
                }
            }
        }
        if seconds > MOST_SECONDS {
            return Err(format!("it runs {seconds} s, at most {MOST_SECONDS}"));
        }
        if !self.steps.iter().any(|s| matches!(s, Step::Expect(_))) {
            return Err("it expects nothing".into());
        }
        Ok(())
    }
}

/// A folder of its own that a world is opened in, gone when it is done.
struct Room(PathBuf);

impl Room {
    fn new() -> Result<Room, String> {
        static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("plateau-trial-{}-{n}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Room(dir))
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// Runs `cases` of the module `bytes`, a `kind` whose file is named `stem`, on `ground` (an area
/// module: `areas/modules/ground.wasm`). Each begins in the same world. `Err` only where none could
/// be tried.
pub fn run(ground: &[u8], bytes: &[u8], kind: Kind, stem: &str, tests: &Tests) -> Result<Vec<Tried>, String> {
    tests.check(kind)?;
    if tests.cases.is_empty() {
        return Ok(Vec::new());
    }
    if kind == Kind::Area {
        return Err("an area has no tests: `plateau check` judges it".into());
    }
    let words = |e: wasmtime::Error| format!("{e:#}");
    let is = crate::gallery::observe(bytes, kind, stem).map_err(words)?;
    let room = Room::new()?;
    let module = format!("{stem}.wasm");
    for (name, data) in [("ground.area.wasm", ground), (module.as_str(), bytes)] {
        std::fs::write(room.0.join(name), data).map_err(|e| format!("{name}: {e}"))?;
    }
    let mut save = WorldSave::new("A trial", SEED, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: "ground.area.wasm".into(), seed: SEED });
    let open = |save: WorldSave| World::open(save, None, &room.0, Limits::default(), ModuleCheck::Strict, person()).map(|(w, _)| w).map_err(words);
    // The ground itself, not a foot sunk into its grass.
    let floor = |world: &mut World, [x, z]: [f32; 2]| {
        let hit = crate::body::look(&mut world.combined(), [x as f64, 100.0, z as f64], [0.0, -1.0, 0.0], person(), 200.0).map_err(words)?;
        hit.map(|p| p.map(|c| c as f32)).ok_or("there is no ground to try it on".to_string())
    };
    let mut world = open(save.clone())?;
    let (dry, wet) = (floor(&mut world, DRY)?, floor(&mut world, WET)?);
    save.water.push(WaterBody {
        id: 1,
        level: wet[1] + 0.05,
        seed_point: [wet[0], wet[1] + 0.03, wet[2]],
        basins: vec![WaterBasin { center: wet, shape: Shape::Box { half: [0.5, 0.3, 0.5], round: 0.0 }, pad: 0.0 }],
        author: None,
    });
    let mut world = open(save)?;
    let start = world.state();
    let mut tried = Vec::new();
    for case in &tests.cases {
        world.restore(&start).map_err(words)?;
        let site = if case.wet { wet } else { dry };
        let broke = Trier::enter(&mut world, case, &is, &module, site).and_then(|mut t| {
            case.steps.iter().enumerate().try_for_each(|(i, step)| t.take(step, &is.capabilities).map_err(|why| format!("step {}: {why}", i + 1)))
        });
        tried.push(Tried { name: case.name.clone(), broke: broke.err() });
    }
    Ok(tried)
}

/// Whoever tries a case, in its world.
struct Trier<'w> {
    world: &'w mut World,
    body: Body,
    /// The element tried, or `None` for the character they are.
    id: Option<u32>,
    from: [f64; 3],
}

fn within(what: &str, v: f32, [lo, hi]: [f32; 2]) -> Result<(), String> {
    if (lo..=hi).contains(&v) { Ok(()) } else { Err(format!("{what} {v:.3}, not {lo} to {hi}")) }
}

fn done(out: Outcome) -> Result<Option<u32>, String> {
    match out {
        Outcome::Done(s) => Ok(s.added.first().copied()),
        other => Err(other.said().map_or_else(|| format!("{other:?}"), str::to_string)),
    }
}

impl<'w> Trier<'w> {
    fn enter(world: &'w mut World, case: &Case, is: &Observed, module: &str, site: [f32; 3]) -> Result<Trier<'w>, String> {
        let words = |e: wasmtime::Error| format!("{e:#}");
        // An element's trier stands beside it, clear of what it is and of what it may soon be.
        let south = match is.character {
            Some(_) => 0.0,
            None => (is.bounds.map_or(0.0, |b| b[1][2]).most(3.0) * case.scale) + 2.0 * case.size,
        };
        let above = [site[0] as f64, site[1] as f64 + 40.0, (site[2] + south) as f64];
        let mut body = Body::standing(&mut world.combined(), above, case.size).map_err(words)?;
        let id = if is.character.is_some() {
            if !case.params.is_empty() {
                return Err("a character's params have no names to be given by".into());
            }
            let action = Action::Become { module: module.into(), params: Vec::new(), seed: Some(SEED) };
            done(world.apply_settled(Actor { id: TRIER, body: &mut body }, action))?;
            None
        } else {
            if let Some(name) = case.params.keys().find(|n| !is.params.iter().any(|p| p.name == **n)) {
                return Err(format!("it declares no parameter {name:?}"));
            }
            let params = is.params.iter().map(|p| case.params.get(&p.name).copied().unwrap_or(p.initial)).collect();
            let place = Action::Place { module: module.into(), pos: site, yaw: 0.0, rot: None, scale: case.scale, fitted: false, opening: None, seed: Some(SEED), params };
            Some(done(world.apply_settled(Actor { id: TRIER, body: &mut body }, place))?.ok_or("it was placed, but nothing was added")?)
        };
        let from = body.feet;
        Ok(Trier { world, body, id, from })
    }

    fn take(&mut self, step: &Step, can: &[String]) -> Result<(), String> {
        match step {
            Step::Wait(seconds) => {
                pass(self.world, TRIER, &mut self.body, *seconds);
                Ok(())
            }
            Step::Walk(seconds) => {
                let frames = (seconds * 60.0).round() as u32;
                for _ in 0..frames {
                    self.body
                        .step(&mut self.world.combined(), Intent { forward: 1.0, ..Intent::default() }, 1.0 / 60.0)
                        .map_err(|e| format!("{e:#}"))?;
                }
                Ok(())
            }
            Step::Carve { at, radius } => {
                let id = self.id.ok_or("there is nothing to carve")?;
                let pl = self.world.find(id).cloned().ok_or("it is gone")?;
                if self.distances(&pl, &[*at], *radius)?[0] >= *radius {
                    return Err(format!("there is nothing within {radius} m of {at:?} to carve"));
                }
                let (hit, radius) = (pl.transform().local_to_world_point(*at), radius * pl.scale);
                let edit = Edit::carve(Shape::Sphere { radius }, hit, 0.0, None, self.body.size);
                let tool = self.world.default_tool();
                let out = self.world.apply_settled(Actor { id: TRIER, body: &mut self.body }, Action::Sculpt { edit, hit, tool, target: SculptTarget::Element(id) });
                done(out).map(|_| ()).map_err(|why| format!("it could not be carved: {why}"))
            }
            Step::Expect(e) => self.expect(e, can),
        }
    }

    /// How far each of `points` (in `pl`'s own metres, as the answers are) is from what is solid
    /// there, asked no farther than `within`: negative within it.
    fn distances(&mut self, pl: &PlacedElement, points: &[[f32; 3]], within: f32) -> Result<Vec<f32>, String> {
        if points.is_empty() {
            return Ok(Vec::new());
        }
        let words = |e: wasmtime::Error| format!("{e:#}");
        // Whole, a crafted thing is triangles, and what is within them is asked of the solid they
        // close; carved, it is in the world's own field, as a landform is.
        let whole = match self.world.sdf_bounds_of(pl) {
            Some(_) => None,
            None => self.world.catalog.mesh_sdf_of(pl).map_err(words)?,
        };
        let there: Vec<[f32; 3]> = points.iter().map(|&p| pl.transform().local_to_world_point(p)).collect();
        let near = self.body.size.least(0.01 * pl.scale).most(SMALLEST);
        let mut out = Vec::new();
        self.world.combined().sample(&there, near, &mut out).map_err(words)?;
        let own = |p: [f32; 3]| whole.as_ref().and_then(|w| w.sample(p, within)).map_or(f32::INFINITY, |a| a.distance);
        Ok(points.iter().zip(&out).map(|(&p, s)| own(p).least(s.distance / pl.scale)).collect())
    }

    fn expect(&mut self, e: &Expect, can: &[String]) -> Result<(), String> {
        if let Some(want) = e.can.iter().find(|w| !can.contains(w)) {
            return Err(format!("it has no `{want}` (it has {})", can.join(", ")));
        }
        let Some(id) = self.id else {
            let spec = self.world.active_character(TRIER).ok_or("it is no character any more")?.spec.clone();
            if let Some(tall) = e.tall {
                within("it is this tall (m):", self.body.size, tall)?;
            }
            if let Some(carries) = e.carries {
                within("it carries (kg)", spec.capabilities.strength, carries)?;
            }
            if let Some(went) = e.went {
                let [x, _, z] = [0, 1, 2].map(|k| self.body.feet[k] - self.from[k]);
                within("it went (m)", (x * x + z * z).sqrt() as f32, went)?;
            }
            return Ok(());
        };
        let pl = self.world.find(id).cloned().ok_or("it is gone")?;
        if let Some(form) = &e.form {
            let is = self.world.reading(id, None).map(|r| r.stage).ok_or("it has no life, so no form")?;
            if is != *form {
                return Err(format!("it is {is:?}, not {form:?}"));
            }
        }
        let points: Vec<[f32; 3]> = e.solid.iter().chain(&e.open).copied().collect();
        for (i, (p, d)) in points.iter().zip(self.distances(&pl, &points, 0.01)?).enumerate() {
            let is = d < 0.0;
            if is != (i < e.solid.len()) {
                return Err(format!("{p:?} is {}", if is { "solid, not open" } else { "open, not solid" }));
            }
        }
        if let Some(tall) = e.tall {
            let top = match self.world.physics_of(id) {
                Some(phys) => phys.local_hi[1],
                None => self.world.sdf_bounds_of(&pl).ok_or("it has no shape to be tall")?.hi[1],
            };
            within("it is this tall (m):", top, tall)?;
        }
        Ok(())
    }
}

/// `seconds` of the world's clock, as a window runs it, `who` standing by.
fn pass(world: &mut World, who: &str, body: &mut Body, seconds: f32) {
    let seen = |b: &Body| PlayerState { feet: b.feet.map(|c| c as f32), size: b.size, ..PlayerState::default() };
    for _ in 0..(seconds / FRAME).round() as u32 {
        let ps = seen(body);
        world.tick(FRAME, Actor { id: who, body }, &ps, 0, 0);
    }
}

/// What came of an upgrade tried on a copy of a world.
#[derive(Clone, Debug, PartialEq)]
pub struct Outlook {
    pub upgrade: Upgrade,
    /// What the copy's thing was seen to be, a line each.
    pub seen: Vec<String>,
}

/// The upgrade `Action::Upgrade` would make (`id`: `who`'s placement, or `None` the character they
/// are) tried on a copy of the world `save`, opened under `root`: made, `seconds` of its clock run,
/// taken back and made again. `look` is shown the copy before the upgrade and after its clock has
/// run. `Err`: why it was refused, or what came apart.
#[allow(clippy::too_many_arguments)]
pub fn on_copy(save: WorldSave, root: &Path, who: &str, mut body: Body, id: Option<u32>, module: &str, params: &[f32], seconds: f32, look: &mut dyn FnMut(&mut World, bool)) -> Result<Outlook, String> {
    let (mut world, _) = World::open(save, None, root, Limits::default(), ModuleCheck::Strict, body.size).map_err(|e| format!("the copy could not be opened: {e:#}"))?;
    let upgrade = world.try_upgrade(&Actor { id: who, body: &mut body }, id, module, params)?;
    look(&mut world, false);
    let kept = |world: &World| {
        let save = world.to_save();
        (save.elements.iter().filter(|e| Some(e.id) != id).cloned().collect::<Vec<_>>(), save.edits)
    };
    let was = id.and_then(|id| world.find(id).cloned());
    let others = kept(&world);
    let act = |world: &mut World, body: &mut Body, action: Action, what: &str| match world.apply_settled(Actor { id: who, body }, action) {
        Outcome::Done(_) => Ok(()),
        other => Err(format!("in the copy it could not be {what}: {}", other.said().map_or_else(|| format!("{other:?}"), str::to_string))),
    };
    let asked = Action::Upgrade { id, module: module.into(), from: upgrade.from.clone(), to: upgrade.to.clone(), params: upgrade.params.clone() };
    act(&mut world, &mut body, asked, "made")?;
    if kept(&world) != others {
        return Err("in the copy it changed something else too".into());
    }
    let mut seen = Vec::new();
    pass(&mut world, who, &mut body, seconds);
    if let Some(id) = id {
        let Some(pl) = world.find(id).cloned() else { return Err(format!("in the copy it was gone after {seconds} s")) };
        if let Some(r) = world.reading(id, None) {
            let wrong = match world.life(id).and_then(|l| l.refusal) {
                Some(Refusal::OutOfRoom) => ", stopped where its room ends",
                Some(_) => ", stopped: its last step failed",
                None => "",
            };
            seen.push(format!("{seconds} s on it is {}{wrong}", r.stage));
        } else if was.as_ref().is_some_and(|w| w.pos != pl.pos || w.rot != pl.rot) {
            seen.push(format!("{seconds} s on it has moved"));
        } else {
            seen.push(format!("{seconds} s on it stands as it was"));
        }
    } else if let Some(c) = world.active_character(who) {
        seen.push(format!("{seconds} s on you are {}, {:.2} m tall", c.spec.body.name, c.spec.body.height));
    }
    look(&mut world, true);
    act(&mut world, &mut body, Action::Undo, "taken back")?;
    match (&was, id.and_then(|id| world.find(id))) {
        (Some(was), Some(now)) if now.module != was.module || now.local_edits != was.local_edits || now.clips != was.clips => {
            return Err("in the copy, taken back, it was not what it had been".into());
        }
        (Some(_), None) => return Err("in the copy, taken back, it was gone".into()),
        _ => {}
    }
    act(&mut world, &mut body, Action::Redo, "made again")?;
    seen.push("taken back it is what it was, and it can be made again".into());
    Ok(Outlook { upgrade, seen })
}
