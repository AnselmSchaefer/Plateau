//! The tests an entry of the Gallery carries (ISLAND_PLAN.md, I4), and an upgrade tried on a copy
//! of a world.
//!
//! A test (`Case`) is data: a site, who stands by, what is done to the element or by the character,
//! and what must then be so. It asks for nothing the world does not do for a player, and it is run
//! in a world of its own (`run`: open ground, dry, with a puddle at the other site), so it comes to
//! the same on every machine and no kept world is touched. What was seen after each step is told
//! with it (`Tried::saw`), for whoever mends what broke. A made folder keeps its tests in
//! `tests.json`; published, they are its author's word on what it does (`gallery::Authored`), and
//! what is made of it is held to them too (`revision::inherit`).
//!
//! `stands` sets a thing out in such a world to be walked about: dry, in a puddle, and, if it
//! grows, under a stone (`plateau-play --trial`).
//!
//! `left_alone` leaves copies of it to themselves where each wants for nothing, for as long as is
//! asked: what they come to, and which limit keeps them there, whatever the module would go on to do.
//!
//! `on_copy` opens a copy of a save, makes one upgrade in it, runs its clock on, and undoes and
//! redoes it, so that its owner sees what would come of it before anything is changed.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Material;
use crate::body::{Body, Intent};
use crate::compose::PlacedElement;
use crate::edit::{Edit, SavedTile, Shape, WorldSave};
use crate::gallery::{ELEMENT_CAPABILITIES, Kind, Observed};
use crate::live::lives::Next;
use crate::live::{Action, Actor, Footing, Gaze, Outcome, Refusal, SculptTarget, Summary, Upgrade, World};
use crate::math::Exact;
use crate::modules::ModuleCheck;
use crate::water::{WaterBasin, WaterBody};
use crate::{Limits, PlayerState, Region, SIZES, SMALLEST, START};

/// The most tests an entry carries, steps a test has, and seconds of the world's clock it runs.
pub const MOST_CASES: usize = 32;
pub const MOST_STEPS: usize = 32;
pub const MOST_SECONDS: f32 = 600.0;
/// The seed a tested thing is placed with: as it is judged and observed.
const SEED: u64 = 1;
const LONGEST_NAME: usize = 80;
/// Who tries it, and who else comes by.
const TRIER: &str = "trier";
const GUEST: &str = "guest";
/// Whose the clock is while no one is by.
const NOBODY: &str = "clock";
/// How many are left alone together.
const COPIES: usize = 4;
/// The ticks a frame runs, as a window's does at its slowest.
const FRAME: f32 = 4.0 / 60.0;
/// The ground's module, in a trial's own folder.
const GROUND: &str = "ground.area.wasm";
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
    /// An element, or a piece of it, is sawn through where `at` is, in its own metres.
    Cut {
        at: [f32; 3],
        #[serde(default, skip_serializing_if = "is_first")]
        piece: usize,
    },
    /// This piece of it, cut off, is taken away.
    Take(usize),
    /// `F` on the element's instance of this id (`SceneBuilder::spawn`), from where it is reached.
    Press(u32),
    /// Another player comes to stand at `at`, in the element's own metres, `size` metres tall, and
    /// goes again after `stay` seconds.
    Guest { at: [f32; 3], size: f32, stay: f32 },
    /// A ball of stone is put there, in the element's own metres.
    Block { at: [f32; 3], radius: f32 },
    /// This is tried, and the world, or the element, must refuse it. What cannot be asked at all (a
    /// piece it has not, an instance it does not show) is not refused, but wrong.
    Refused(Box<Step>),
    /// A character walks ahead this many seconds.
    Walk(f32),
    /// All of this is so now.
    Expect(Expect),
}

/// What must be so. Everything an element is asked is in its own metres, at scale one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    /// Which piece of it is asked, once it was cut: 0 what is left standing (or the first of what
    /// lay), then each that came off it, in turn.
    #[serde(default, skip_serializing_if = "is_first")]
    pub piece: usize,
    /// The form its life is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    /// Whether it has a life at all: what is cut off for good has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alive: Option<bool>,
    /// Points within its solids, or outside everything solid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub solid: Vec<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open: Vec<[f32; 3]>,
    /// How tall it is, an element by its solids, from the least to the most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tall: Option<[f32; 2]>,
    /// How much taller it is than when it was placed, or last cut or carved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grew: Option<[f32; 2]>,
    /// Whether it gives light.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lit: Option<bool>,
    /// How far a character has come from where it began, across the ground (metres).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub went: Option<[f32; 2]>,
    /// How much a character can carry (kg).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carries: Option<[f32; 2]>,
    /// What it is observed to offer or do (`Observed::capabilities`): of an element, seats,
    /// controls and holds to climb by as it now is, whatever it was placed as.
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

/// A test that was run: what was seen as it was placed and after each step, and what broke it, if
/// anything did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tried {
    pub name: String,
    pub saw: Vec<String>,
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

fn is_first(v: &usize) -> bool {
    *v == 0
}

impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Step::Wait(s) => write!(f, "{s} s pass"),
            Step::Walk(s) => write!(f, "it walks {s} s"),
            Step::Carve { at, radius } => write!(f, "a ball of {radius} m is carved out at {at:?}"),
            Step::Cut { at, piece: 0 } => write!(f, "it is sawn through at {at:?}"),
            Step::Cut { at, piece } => write!(f, "its piece {piece} is sawn through at {at:?}"),
            Step::Take(piece) => write!(f, "its piece {piece} is taken away"),
            Step::Press(id) => write!(f, "F is pressed on its instance {id}"),
            Step::Guest { at, size, stay } => write!(f, "someone {size} m tall stands at {at:?} for {stay} s"),
            Step::Block { at, radius } => write!(f, "a stone of {radius} m is put at {at:?}"),
            Step::Refused(step) => write!(f, "it is refused that {step}"),
            Step::Expect(e) => write!(f, "{e}"),
        }
    }
}

impl std::fmt::Display for Expect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let range = |what: &str, r: &Option<[f32; 2]>, unit: &str| r.map(|[lo, hi]| format!("{what} {lo} to {hi} {unit}"));
        let points = |what: &str, p: &[[f32; 3]]| (!p.is_empty()).then(|| format!("{what} at {}", p.iter().map(|p| format!("{p:?}")).collect::<Vec<_>>().join(", ")));
        let is: Vec<String> = [
            self.form.as_ref().map(|form| format!("{form:?}")),
            self.alive.map(|a| if a { "alive" } else { "without life" }.to_string()),
            self.lit.map(|l| if l { "lit" } else { "dark" }.to_string()),
            points("solid", &self.solid),
            points("open", &self.open),
            range("tall", &self.tall, "m"),
            range("grown by", &self.grew, "m"),
            range("gone", &self.went, "m"),
            range("carrying up to", &self.carries, "kg"),
            (!self.can.is_empty()).then(|| format!("with {}", self.can.join(", "))),
        ]
        .into_iter()
        .flatten()
        .collect();
        let what = if self.piece == 0 { "it".to_string() } else { format!("its piece {}", self.piece) };
        write!(f, "{what} is {}", is.join(", "))
    }
}

impl std::fmt::Display for Case {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.name, if self.wet { "in a puddle, " } else { "" })?;
        if !self.params.is_empty() {
            write!(f, "given {}, ", self.params.iter().map(|(n, v)| format!("{n} {v}")).collect::<Vec<_>>().join(" and "))?;
        }
        write!(f, "{}", self.steps.iter().map(Step::to_string).collect::<Vec<_>>().join("; "))
    }
}

impl Tried {
    /// How it went, in lines: what broke it, and then what was seen on the way there.
    pub fn told(&self) -> Vec<String> {
        let mut out = vec![match &self.broke {
            None => format!("kept test {:?}", self.name),
            Some(why) => format!("BROKE test {:?}: {why}", self.name),
        }];
        if self.broke.is_some() {
            out.extend(self.saw.iter().map(|s| format!("  {s}")));
        }
        out
    }
}

/// The file a thing's tests are in, beside its source.
pub const TESTS: &str = "tests.json";

impl Tests {
    /// The tests in the folder `dir`, if it has any.
    pub fn beside(dir: &Path) -> Result<Option<Tests>, String> {
        let path = dir.join(TESTS);
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map(Some).map_err(|e| format!("{}: {e}", path.display())),
            Err(_) => Ok(None),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.cases.is_empty() && self.changed.is_empty()
    }

    /// Whether these can be a `kind`'s tests: few enough, each named once, asking only what a
    /// `kind` can be asked, and each asking something.
    pub fn check(&self, kind: Kind) -> Result<(), String> {
        if kind == Kind::Blueprint && !self.is_empty() {
            return Err("a blueprint is held to the checks in it, tried where it is built".into());
        }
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
        if !(SMALLEST..=4.0).contains(&self.size) || !(0.01..=10.0).contains(&self.scale) {
            return Err(format!("its size must be {SMALLEST} to 4 m and its scale 0.01 to 10"));
        }
        if self.params.values().any(|v| !v.is_finite()) {
            return Err("what it is given must be finite".into());
        }
        let near = |p: &[f32; 3]| p.iter().all(|c| c.abs() <= 1000.0);
        let range = |r: &Option<[f32; 2]>| r.is_none_or(|[lo, hi]| lo.is_finite() && hi.is_finite() && lo <= hi);
        let mut seconds = 0.0;
        for step in &self.steps {
            // What is refused is asked as anything else is, and no step but a doing can be.
            let step = match step {
                Step::Refused(inner) => match &**inner {
                    step @ (Step::Carve { .. } | Step::Cut { .. } | Step::Take(_) | Step::Press(_) | Step::Block { .. }) => step,
                    other => return Err(format!("only a carve, a cut, a taking, a press or a block can be refused, not that {other}")),
                },
                step => step,
            };
            let takes = match step {
                Step::Wait(s) | Step::Walk(s) | Step::Guest { stay: s, .. } => *s,
                _ => 0.0,
            };
            if !(0.0..=MOST_SECONDS).contains(&takes) {
                return Err(format!("a step takes 0 to {MOST_SECONDS} s"));
            }
            seconds += takes;
            match step {
                Step::Walk(_) if kind == Kind::Element => return Err("an element does not walk".into()),
                Step::Carve { .. } | Step::Cut { .. } | Step::Take(_) | Step::Press(_) | Step::Block { .. } | Step::Guest { .. } if kind == Kind::Character => {
                    return Err("a character only waits, walks and is asked what it is".into());
                }
                Step::Carve { at, radius } | Step::Block { at, radius } if !near(at) || !(0.001..=100.0).contains(radius) => {
                    return Err("it carves or puts a stone where it cannot".into());
                }
                Step::Cut { at, .. } if !near(at) => return Err("it saws where it cannot".into()),
                Step::Guest { at, size, .. } if !near(at) || !(SMALLEST..=4.0).contains(size) => {
                    return Err(format!("whoever comes by is {SMALLEST} to 4 m tall, and stands near it"));
                }
                Step::Expect(e) => {
                    if (Expect { piece: 0, ..e.clone() }) == Expect::default() {
                        return Err("it expects nothing".into());
                    }
                    if !e.solid.iter().chain(&e.open).all(near) || ![e.tall, e.grew, e.went, e.carries].iter().all(range) {
                        return Err("it expects what no number can be".into());
                    }
                    let foreign = match kind {
                        Kind::Character => {
                            e.form.is_some() || e.alive.is_some() || e.lit.is_some() || e.grew.is_some() || e.piece != 0 || !e.solid.is_empty() || !e.open.is_empty()
                        }
                        _ => e.went.is_some() || e.carries.is_some(),
                    };
                    if foreign {
                        return Err(format!("it expects what no {} has", kind.name()));
                    }
                    if kind == Kind::Element
                        && let Some(what) = e.can.iter().find(|c| !ELEMENT_CAPABILITIES.contains(&c.as_str()))
                    {
                        return Err(format!("no element is ever seen to `{what}` (it may be or have: {})", ELEMENT_CAPABILITIES.join(", ")));
                    }
                }
                _ => {}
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

    /// One with the ground (`GROUND`) and the module to be tried in it: the module's path.
    fn with(ground: &[u8], bytes: &[u8], stem: &str) -> Result<(Room, String), String> {
        let room = Room::new()?;
        let module = format!("{stem}.wasm");
        for (name, data) in [(GROUND, ground), (module.as_str(), bytes)] {
            std::fs::write(room.0.join(name), data).map_err(|e| format!("{name}: {e}"))?;
        }
        Ok((room, module))
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// A world of open ground, the area `ground` under `root`, with a puddle a few centimetres deep about
/// each of `wet`: as it is saved, and where the ground is at each of `sites`.
fn grounds(root: &Path, ground: &str, wet: &[[f32; 2]], sites: &[[f32; 2]]) -> Result<(WorldSave, Vec<[f32; 3]>), String> {
    let mut save = WorldSave::new("A trial", SEED, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: ground.into(), seed: SEED });
    let mut world = open(save.clone(), root)?;
    // The ground itself, not a foot sunk into its grass.
    let mut floor = |[x, z]: [f32; 2]| {
        let hit = crate::body::look(&mut world.combined(), [x as f64, 100.0, z as f64], [0.0, -1.0, 0.0], person(), 200.0).map_err(words)?;
        hit.map(|p| p.map(|c| c as f32)).ok_or("there is no ground to try it on".to_string())
    };
    for (i, &at) in wet.iter().enumerate() {
        let at = floor(at)?;
        save.water.push(WaterBody {
            id: i as u32 + 1,
            level: at[1] + 0.05,
            seed_point: [at[0], at[1] + 0.03, at[2]],
            basins: vec![WaterBasin { center: at, shape: Shape::Box { half: [0.5, 0.3, 0.5], round: 0.0 }, pad: 0.0 }],
            author: None,
        });
    }
    let sites = sites.iter().map(|&at| floor(at)).collect::<Result<_, _>>()?;
    Ok((save, sites))
}

fn words(e: wasmtime::Error) -> String {
    format!("{e:#}")
}

fn open(save: WorldSave, root: &Path) -> Result<World, String> {
    World::open(save, None, root, Limits::default(), ModuleCheck::Strict, person()).map(|(w, _)| w).map_err(words)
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
    let is = crate::gallery::observe(bytes, kind, stem).map_err(words)?;
    let (room, module) = Room::with(ground, bytes, stem)?;
    let (save, sites) = grounds(&room.0, GROUND, &[WET], &[DRY, WET])?;
    let mut world = open(save, &room.0)?;
    let start = world.state();
    let mut tried = Vec::new();
    for case in &tests.cases {
        world.restore(&start).map_err(words)?;
        let mut saw = Vec::new();
        let broke = Trier::enter(&mut world, case, &is, &module, sites[case.wet as usize]).and_then(|mut t| {
            saw.push(format!("placed: {}", t.see()));
            case.steps.iter().enumerate().try_for_each(|(i, step)| {
                t.take(step, &is.capabilities).map_err(|not| format!("step {}: {}", i + 1, not.why()))?;
                if !matches!(step, Step::Expect(_)) {
                    saw.push(format!("step {}, {step}: {}", i + 1, t.see()));
                }
                Ok(())
            })
        });
        tried.push(Tried { name: case.name.clone(), saw, broke: broke.err() });
    }
    Ok(tried)
}

/// A copy of a thing set out to be walked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stand {
    pub id: u32,
    /// What it is set in: `in dry ground`, `in a puddle`, or `under a stone`.
    pub set: &'static str,
}

/// The element `module` (its path under `root`, as a save has it) set out in a world of its own on
/// the area `ground`, before where a player comes in, as `who`'s: in dry ground, in a puddle, and, if
/// it grows, under a stone it would grow into, all placed alike (`like`: a test's scale and params).
/// For a character, the ground and a puddle alone.
pub fn stands(root: &Path, ground: &str, module: &str, kind: Kind, like: Option<&Case>, who: &str) -> Result<(WorldSave, Vec<Stand>), String> {
    if kind != Kind::Element {
        return grounds(root, ground, &[[START[0] as f32, START[1] as f32 - 6.0]], &[]).map(|(save, _)| (save, Vec::new()));
    }
    let path = root.join(module);
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("element");
    let is = crate::gallery::observe(&bytes, Kind::Element, stem).map_err(words)?;
    let el = crate::compose::CompiledElement::load(module, &bytes, Limits::default()).map_err(words)?;
    let scale = planted_at(&el, like);
    let Spread { hi, grown, wide } = spread(&is, &el, scale);
    let apart = (2.0 * wide + 1.5).least(24.0);
    let far = (START[1] as f32 - 2.5 * wide - 3.0).most(6.0);
    let mid = START[0] as f32;
    let mut sets = vec![("in dry ground", [mid - 0.5 * apart, far]), ("in a puddle", [mid + 0.5 * apart, far])];
    let grows = is.capabilities.iter().any(|c| c == "grows");
    if grows {
        sets = vec![("in dry ground", [mid - apart, far]), ("in a puddle", [mid, far]), ("under a stone", [mid + apart, far])];
    }
    // What is under a stone would grow but for it: it stands in a puddle too.
    let wet: Vec<_> = sets.iter().skip(1).map(|s| s.1).collect();
    let (save, sites) = grounds(root, ground, &wet, &sets.iter().map(|s| s.1).collect::<Vec<_>>())?;
    let mut world = open(save, root)?;
    let mut body = Body::standing(&mut world.combined(), [START[0], sites[0][1] as f64 + 40.0, START[1]], person()).map_err(words)?;
    let mut out = Vec::new();
    for (&(set, _), at) in sets.iter().zip(&sites) {
        if set == "under a stone" {
            // Its lowest point a third of the way from its top now to its top grown.
            let radius = 0.3 * (grown[1] - hi[1]).most(0.1) * scale;
            let low = at[1] + (hi[1] + 0.34 * (grown[1] - hi[1])) * scale;
            put_stone(&mut world, Actor { id: who, body: &mut body }, [at[0], low + radius, at[2]], radius)?;
        }
        let params = like.map_or(Ok(Vec::new()), |c| given(&is, c))?;
        let place = Action::Place { module: module.into(), pos: *at, yaw: 0.0, rot: None, scale, fitted: false, opening: None, seed: Some(SEED), params };
        let id = done(world.apply_settled(Actor { id: who, body: &mut body }, place)).map_err(|why| format!("{set}: it could not be placed: {why}"))?.added.first().copied();
        out.push(Stand { id: id.ok_or("it was placed, but nothing was added")?, set });
    }
    Ok((world.to_save(), out))
}

/// The scale a thing is set out at: its own, as whoever plants it would, or, if it could not grow
/// as far as its author lets it there, the scale it is tested at.
fn planted_at(el: &crate::compose::CompiledElement, like: Option<&Case>) -> f32 {
    let most = crate::live::room::MOST_ROOM;
    let fits = el.definition.mature.is_none_or(|(lo, hi)| (0..3).all(|k| -most <= lo[k] && hi[k] <= most));
    if fits { 1.0 } else { like.map_or(1.0, |c| c.scale) }
}

/// How much ground a thing takes up.
struct Spread {
    /// Its highest corner as it is, and grown as far as it is let, in its own metres.
    hi: [f32; 3],
    grown: [f32; 3],
    /// How far out it then stands, in the world's.
    wide: f32,
}

fn spread(is: &Observed, el: &crate::compose::CompiledElement, scale: f32) -> Spread {
    let [lo, hi] = is.bounds.unwrap_or([[-0.5, 0.0, -0.5], [0.5, 1.0, 0.5]]);
    let most = crate::live::room::MOST_ROOM / scale;
    let (low, grown) = el.definition.mature.map_or((lo, hi), |(lo, hi)| (lo.map(|v| v.most(-most)), hi.map(|v| v.least(most))));
    let wide = [0, 2].iter().fold(0.25f32, |w, &k| w.most(-low[k]).most(grown[k])) * scale;
    Spread { hi, grown, wide }
}

/// What came of copies of a thing left alone where each wants for nothing: a puddle about each
/// foot, room between them, and no one by.
#[derive(Clone, Debug, PartialEq)]
pub struct Left {
    pub seconds: f32,
    pub copies: usize,
    /// How far each may ever grow and what limits that, if it grows (`live::room::Bounds`).
    pub bounds: Option<String>,
    /// What they came to and what keeps them there, each with how many did.
    pub came_to: Vec<(String, usize)>,
    /// The body revision the first of them grew to, if it grows: its first param.
    pub grown: Option<f32>,
    /// How many still have something to do.
    pub going: usize,
    /// How often the one woken most was woken.
    pub wakes: u64,
}

impl Left {
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!("{} left alone in puddles for {} min, no one by and no two of one seed", self.copies, self.seconds / 60.0)];
        out.extend(self.bounds.iter().map(|b| format!("each {b}")));
        out.extend(self.came_to.iter().map(|(what, n)| format!("{n} came to {what}")));
        out.push(match self.going {
            0 => format!("none of them goes on, after at most {} wakes each", self.wakes),
            n => format!("{n} of them go on, after at most {} wakes each", self.wakes),
        });
        out.push("held as it was while it was paused, and gone without a trace when taken away".into());
        out
    }
}

/// Copies of the element `bytes`, whose file is named `stem`, no two of one seed, placed on `ground`
/// (`run`) at its own scale (`planted_at`) and otherwise as `like` places it, and left alone for
/// `seconds`. Then one is paused, let go on, and all are taken away: `Err` if they cannot be, or
/// something of them is left.
pub fn left_alone(ground: &[u8], bytes: &[u8], stem: &str, like: Option<&Case>, seconds: f32) -> Result<Left, String> {
    let is = crate::gallery::observe(bytes, Kind::Element, stem).map_err(words)?;
    let (room, module) = Room::with(ground, bytes, stem)?;
    let el = crate::compose::CompiledElement::load(module.as_str(), bytes, Limits::default()).map_err(words)?;
    let scale = planted_at(&el, like);
    let half = (spread(&is, &el, scale).wide + 0.75).least(14.0);
    let mid = START[0] as f32;
    let at: Vec<[f32; 2]> = [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]].map(|[x, z]| [mid + half * x, mid + half * z]).into_iter().take(COPIES).collect();
    let (save, sites) = grounds(&room.0, GROUND, &at, &at)?;
    let mut world = open(save, &room.0)?;
    let mut body = Body::standing(&mut world.combined(), [START[0], sites[0][1] as f64 + 40.0, START[1]], person()).map_err(words)?;
    let params = like.map_or(Ok(Vec::new()), |c| given(&is, c))?;
    let mut ids = Vec::new();
    for (pos, seed) in sites.into_iter().zip(SEED..) {
        let place = Action::Place { module: module.clone(), pos, yaw: 0.0, rot: None, scale, fitted: false, opening: None, seed: Some(seed), params: params.clone() };
        ids.push(done(world.apply_settled(Actor { id: TRIER, body: &mut body }, place))?.added.first().copied().ok_or("it was placed, but nothing was added")?);
    }
    done(world.apply_settled(Actor { id: TRIER, body: &mut body }, Action::Depart))?;
    // Whose window runs the clock is nowhere near.
    let mut away = Body::of_size(person());
    away.feet = [2.0, 90.0, 2.0];
    pass(&mut world, NOBODY, &mut away, seconds);

    let mut ends: Vec<(End, Vec<f32>)> = Vec::new();
    let (mut going, mut wakes) = (0, 0);
    for &id in &ids {
        let end = end_of(&mut world, id);
        going += usize::from(end.goes);
        wakes = wakes.max(world.life(id).map_or(0, |r| r.generation - 1));
        let tall = world.find(id).zip(world.physics_of(id)).map_or(0.0, |(pl, p)| p.local_hi[1] * pl.scale);
        match ends.iter_mut().find(|(e, _)| *e == end) {
            Some((_, all)) => all.push(tall),
            None => ends.push((end, vec![tall])),
        }
    }
    let came_to = ends.into_iter().map(|(end, tall)| {
        let (low, high) = tall.iter().fold((f32::INFINITY, 0.0f32), |(a, b), &t| (a.least(t), b.most(t)));
        let (low, high) = (format!("{low:.2}"), format!("{high:.2}"));
        let tall_ = if low == high { low } else { format!("{low} to {high}") };
        (format!("{}, {tall_} m tall{}", end.stage, end.why), tall.len())
    }).collect();
    let grown = world.find(ids[0]).filter(|_| el.definition.mature.is_some()).and_then(|pl| pl.params.first().copied());
    let left = Left { seconds, copies: ids.len(), bounds: world.bounds(ids[0]).map(|b| b.told()), came_to, grown, going, wakes };

    let mut ask = |world: &mut World, action: Action, what: &str| done(world.apply_settled(Actor { id: TRIER, body: &mut body }, action)).map(|_| ()).map_err(|why| format!("it could not be {what}: {why}"));
    if let Some(&id) = ids.iter().find(|&&id| world.life(id).is_some()) {
        ask(&mut world, Action::Pause { id, paused: true, family: false }, "paused")?;
        let held = world.life(id).cloned();
        pass(&mut world, NOBODY, &mut away, 5.0);
        if world.life(id).cloned() != held {
            return Err("paused, it went on all the same".into());
        }
        ask(&mut world, Action::Pause { id, paused: false, family: false }, "let go on")?;
    }
    for &id in &ids {
        ask(&mut world, Action::Remove { id }, "taken away")?;
    }
    if !world.placed.is_empty() || ids.iter().any(|&id| world.life(id).is_some()) {
        return Err("taken away, something of it was left".into());
    }
    Ok(left)
}

/// After how many seconds the light goes out that an element `bytes`, whose file is named `stem`,
/// gives where it is set down on `ground` and left alone. `None`: it gives none, or it is lit after
/// `MOST_SECONDS` still.
pub fn goes_out(ground: &[u8], bytes: &[u8], stem: &str) -> Result<Option<u32>, String> {
    let (room, module) = Room::with(ground, bytes, stem)?;
    let (save, sites) = grounds(&room.0, GROUND, &[], &[DRY])?;
    let mut world = open(save, &room.0)?;
    let mut body = Body::of_size(person());
    body.feet = [START[0], f64::from(sites[0][1]), START[1]];
    let place = Action::Place { module, pos: sites[0], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(SEED), params: Vec::new() };
    let ids = done(world.apply_settled(Actor { id: TRIER, body: &mut body }, place))?.added;
    Ok(world.going_out(Actor { id: TRIER, body: &mut body }, &ids, MOST_SECONDS as u32).first().map(|&(_, after)| after))
}

/// What an element has come to and what keeps it there, in words, and whether it goes on.
#[derive(PartialEq)]
struct End {
    stage: String,
    why: String,
    goes: bool,
}

fn end_of(world: &mut World, id: u32) -> End {
    if world.find(id).is_none() {
        return End { stage: "nothing: it is gone".into(), why: String::new(), goes: false };
    }
    let Some(r) = world.reading(id, None) else {
        return End { stage: "stand as they were placed".into(), why: String::new(), goes: false };
    };
    let (why, goes) = match (r.next, r.then) {
        (Next::Stopped, Some(Err(why))) => (format!("stopped: {why}"), false),
        (Next::Stopped, _) => ("stopped after a failed step".into(), false),
        (Next::Paused(_), _) => ("paused".into(), false),
        (Next::Asleep, _) => ("at rest: it asks for nothing more".into(), false),
        (Next::Watching, _) => ("waiting for the water to change".into(), false),
        (Next::Wake(_) | Next::Retry(_), Some(Err(why))) => (format!("waiting: {why}"), true),
        (Next::Wake(_) | Next::Retry(_), _) => ("still going on".into(), true),
    };
    End { stage: format!("{:?}", r.stage), why: format!(", {why}"), goes }
}

/// The params `case` gives what `is`, in the order it declares them.
fn given(is: &Observed, case: &Case) -> Result<Vec<f32>, String> {
    if let Some(name) = case.params.keys().find(|n| !is.params.iter().any(|p| p.name == **n)) {
        return Err(format!("it declares no parameter {name:?}"));
    }
    Ok(is.params.iter().map(|p| case.params.get(&p.name).copied().unwrap_or(p.initial)).collect())
}

/// Whoever tries a case, in its world.
struct Trier<'w> {
    world: &'w mut World,
    body: Body,
    /// The element tried and what was cut from it, as `Expect::piece` counts them; none, if it is
    /// the character they are.
    ids: Vec<u32>,
    /// How tall each was when it was placed or last cut.
    was: Vec<f32>,
    from: [f64; 3],
}

fn within(what: &str, v: f32, [lo, hi]: [f32; 2]) -> Result<(), String> {
    if (lo..=hi).contains(&v) { Ok(()) } else { Err(format!("{what} {v:.3}, not {lo} to {hi}")) }
}

fn done(out: Outcome) -> Result<Summary, String> {
    match out {
        Outcome::Done(s) => Ok(s),
        other => Err(other.said().map_or_else(|| format!("{other:?}"), str::to_string)),
    }
}

/// Why a step was not taken.
enum Not {
    /// It was asked of the world, or the element, and refused.
    Refused(String),
    /// It could not be asked, or what must be so is not.
    Wrong(String),
}

impl From<String> for Not {
    fn from(why: String) -> Not {
        Not::Wrong(why)
    }
}

impl Not {
    /// Told as what it was that was not done.
    fn told(self, what: &str) -> Not {
        match self {
            Not::Refused(why) => Not::Refused(format!("{what}: {why}")),
            Not::Wrong(why) => Not::Wrong(format!("{what}: {why}")),
        }
    }

    fn why(self) -> String {
        let (Not::Refused(why) | Not::Wrong(why)) = self;
        why
    }
}

/// A ball of stone where `at` is in `world`, or why it is refused.
fn put_stone(world: &mut World, who: Actor<'_>, at: [f32; 3], radius: f32) -> Result<(), String> {
    let edit = Edit::add(Shape::Sphere { radius }, at, 0.0, Material::Stone, who.body.size);
    let tool = world.default_tool();
    done(world.apply_settled(who, Action::Sculpt { edit, hit: at, tool, target: SculptTarget::Terrain { aimed: None } })).map(|_| ()).map_err(|why| format!("no stone could be put there: {why}"))
}

impl<'w> Trier<'w> {
    fn enter(world: &'w mut World, case: &Case, is: &Observed, module: &str, site: [f32; 3]) -> Result<Trier<'w>, String> {
        // An element's trier stands beside it, clear of what it is and of what it may soon be.
        let south = match is.character {
            Some(_) => 0.0,
            None => (is.bounds.map_or(0.0, |b| b[1][2]).most(3.0) * case.scale) + 2.0 * case.size,
        };
        let above = [site[0] as f64, site[1] as f64 + 40.0, (site[2] + south) as f64];
        let mut body = Body::standing(&mut world.combined(), above, case.size).map_err(words)?;
        let mut ids = Vec::new();
        if is.character.is_some() {
            if !case.params.is_empty() {
                return Err("a character's params have no names to be given by".into());
            }
            let action = Action::Become { module: module.into(), params: Vec::new(), seed: Some(SEED) };
            done(world.apply_settled(Actor { id: TRIER, body: &mut body }, action))?;
        } else {
            let place = Action::Place { module: module.into(), pos: site, yaw: 0.0, rot: None, scale: case.scale, fitted: false, opening: None, seed: Some(SEED), params: given(is, case)? };
            ids.push(done(world.apply_settled(Actor { id: TRIER, body: &mut body }, place))?.added.first().copied().ok_or("it was placed, but nothing was added")?);
        };
        let from = body.feet;
        let mut trier = Trier { world, body, ids, was: Vec::new(), from };
        trier.measure();
        Ok(trier)
    }

    /// How tall each piece is now, for what it grows from here on.
    fn measure(&mut self) {
        self.was = self.ids.iter().map(|&id| self.world.find(id).cloned().and_then(|pl| self.top(&pl)).unwrap_or(0.0)).collect();
    }

    /// Where the top of `pl`'s solids is, in its own metres.
    fn top(&self, pl: &PlacedElement) -> Option<f32> {
        match self.world.physics_of(pl.id) {
            Some(phys) => Some(phys.local_hi[1]),
            None => self.world.sdf_bounds_of(pl).map(|b| b.hi[1]),
        }
    }

    fn piece(&self, k: usize) -> Result<PlacedElement, String> {
        let id = *self.ids.get(k).ok_or_else(|| match self.ids.len() {
            0 => "it is a character".to_string(),
            1 => format!("it has no piece {k}: it was not cut"),
            n => format!("it has no piece {k}, only 0 to {}", n - 1),
        })?;
        self.world.find(id).cloned().ok_or_else(|| "it is gone".to_string())
    }

    fn act(&mut self, action: Action) -> Result<Summary, Not> {
        let did = done(self.world.apply_settled(Actor { id: TRIER, body: &mut self.body }, action)).map_err(Not::Refused)?;
        // A thing that came apart goes on as its pieces: what still stands first.
        if let Some(k) = self.ids.iter().position(|id| did.removed.contains(id) && self.world.find(*id).is_none()) {
            let mut pieces: Vec<u32> = did.added.iter().copied().filter(|&id| self.world.find(id).is_some()).collect();
            pieces.sort_by_key(|&id| self.world.footing(id) != Some(Footing::Rooted));
            if let Some((&first, rest)) = pieces.split_first() {
                self.ids[k] = first;
                self.ids.extend(rest);
            }
        }
        Ok(did)
    }

    fn take(&mut self, step: &Step, can: &[String]) -> Result<(), Not> {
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
                        .map_err(words)?;
                }
                Ok(())
            }
            Step::Carve { at, radius } => {
                let pl = self.piece(0)?;
                if self.distances(&pl, &[*at], *radius)?[0] >= *radius {
                    return Err(Not::Wrong(format!("there is nothing within {radius} m of {at:?} to carve")));
                }
                let (hit, radius) = (pl.transform().local_to_world_point(*at), radius * pl.scale);
                let edit = Edit::carve(Shape::Sphere { radius }, hit, 0.0, None, self.body.size);
                let tool = self.world.default_tool();
                self.act(Action::Sculpt { edit, hit, tool, target: SculptTarget::Element(pl.id) }).map_err(|not| not.told("it could not be carved"))?;
                self.measure();
                Ok(())
            }
            Step::Cut { at, piece } => {
                let pl = self.piece(*piece)?;
                let hit = pl.transform().local_to_world_point(*at);
                let tool = self.world.default_tool();
                self.act(Action::Cut { id: pl.id, hit, dir: [1.0, 0.0, 0.0], tool, material: None }).map_err(|not| not.told("it could not be cut"))?;
                self.measure();
                Ok(())
            }
            Step::Take(piece) => {
                let id = self.piece(*piece)?.id;
                self.act(Action::Remove { id }).map(|_| ()).map_err(|not| not.told("it could not be taken away"))
            }
            Step::Press(instance) => self.press(*instance),
            Step::Guest { at, size, stay } => {
                let pl = self.piece(0)?;
                let mut guest = Body::of_size(*size);
                guest.feet = pl.transform().local_to_world_point(*at).map(f64::from);
                done(self.world.apply_settled(Actor { id: GUEST, body: &mut guest }, Action::Join))?;
                pass(self.world, TRIER, &mut self.body, *stay);
                done(self.world.apply_settled(Actor { id: GUEST, body: &mut guest }, Action::Depart))?;
                Ok(())
            }
            Step::Block { at, radius } => {
                let pl = self.piece(0)?;
                put_stone(self.world, Actor { id: TRIER, body: &mut self.body }, pl.transform().local_to_world_point(*at), radius * pl.scale).map_err(Not::Refused)
            }
            Step::Refused(step) => match self.take(step, can) {
                Ok(()) => Err(Not::Wrong(format!("it was not refused that {step}"))),
                Err(Not::Refused(_)) => Ok(()),
                Err(wrong) => Err(wrong),
            },
            Step::Expect(e) => Ok(self.expect(e, can)?),
        }
    }

    /// `F` on `instance`, from the first place about it (as near as half their reach) where nothing
    /// stands between; the trier goes back to where they stood.
    fn press(&mut self, instance: u32) -> Result<(), Not> {
        let id = self.piece(0)?.id;
        let hit = (id, instance);
        let is = self.world.scene.dynamic.get(&hit).filter(|i| i.visible).ok_or_else(|| {
            let has: Vec<String> = self.world.scene.dynamic.range((id, 0)..=(id, u32::MAX)).map(|(k, _)| k.1.to_string()).collect();
            format!("it shows no instance {instance} to press (it has {})", if has.is_empty() { "none".into() } else { has.join(", ") })
        })?;
        let aim = [0, 1, 2].map(|a| 0.5 * (is.world_lo[a] + is.world_hi[a]));
        let half = 0.5 * [0, 2].iter().fold(0.0f32, |w, &a| w.most(is.world_hi[a] - is.world_lo[a]));
        let stood = self.body.clone();
        let far = 0.5 * stood.reach_distance() + half;
        let mut from: Option<Body> = None;
        // South first, then all round.
        for [x, z] in [[0.0, 1.0], [0.0, -1.0], [1.0, 0.0], [-1.0, 0.0], [0.7, 0.7], [-0.7, 0.7], [0.7, -0.7], [-0.7, -0.7]] {
            let above = [(aim[0] + far * x) as f64, (aim[1] + stood.size) as f64, (aim[2] + far * z) as f64];
            let body = Body { feet: Body::standing(&mut self.world.combined(), above, stood.size).map_err(words)?.feet, ..stood.clone() };
            let (dir, away) = towards(body.eye(), aim);
            let clear = away <= body.reach_distance() && !matches!(crate::body::look(&mut self.world.combined(), body.eye(), dir, body.size, away - half), Ok(Some(_)));
            if clear || from.is_none() {
                from = Some(body);
            }
            if clear {
                break;
            }
        }
        self.body = from.unwrap_or_else(|| stood.clone());
        let (look, _) = towards(self.body.eye(), aim);
        let who = Actor { id: TRIER, body: &mut self.body };
        let answer = if self.world.has_switch(id) {
            done(self.world.apply(who, Action::Press { gaze: Gaze { look, aim, hit, using: true } })).map(|_| ())
        } else {
            let ps = PlayerState { eye: who.body.eye().map(|c| c as f32), look, grounded: true, holding_use: true, target: instance, aim, ..seen(who.body) };
            match self.world.interact(who, &ps, id, instance).iter().any(|a| a.owner == id) {
                true => Ok(()),
                false => Err("nothing in it answers".into()),
            }
        };
        self.body = stood;
        answer.map_err(|why| Not::Refused(format!("pressed, it did nothing: {why}")))
    }

    /// What it is now, in words: each piece's form and height, and what keeps it from going on.
    fn see(&mut self) -> String {
        if self.ids.is_empty() {
            let [x, _, z] = [0, 1, 2].map(|k| self.body.feet[k] - self.from[k]);
            return format!("{:.3} m tall, {:.2} m from where it began", self.body.size, (x * x + z * z).sqrt());
        }
        let all: Vec<String> = (0..self.ids.len())
            .map(|k| {
                let Ok(pl) = self.piece(k) else { return "gone".to_string() };
                let mut said = match self.world.reading(pl.id, None) {
                    Some(r) => match (r.next, r.then) {
                        (Next::Stopped, Some(Err(why))) => format!("{:?} (stopped: {why})", r.stage),
                        (Next::Stopped, _) => format!("{:?} (stopped)", r.stage),
                        (Next::Paused(_), _) => format!("{:?} (paused)", r.stage),
                        (_, Some(Err(why))) => format!("{:?} (waits: {why})", r.stage),
                        _ => format!("{:?}", r.stage),
                    },
                    None => "without life".to_string(),
                };
                if let Some(top) = self.top(&pl) {
                    said += &format!(", {top:.3} m tall");
                }
                if self.world.is_lit(pl.id) {
                    said += ", lit";
                }
                if k == 0 { said } else { format!("piece {k} {said}") }
            })
            .collect();
        all.join("; ")
    }

    /// What the element `id` offers now, one whose module was observed to be able to do `can`.
    fn offers(&self, id: u32, can: &[String]) -> Vec<String> {
        let now = self.world.runtime.affordances_of(id);
        let has = |of: fn(&crate::Affordances) -> bool| now.is_some_and(of);
        let alive = self.world.life(id).is_some();
        let mut out: Vec<String> = can.iter().filter(|c| match c.as_str() {
            "seat" | "control" | "climb" => false,
            "grows" | "lifecycle" => alive,
            "use" => self.world.has_switch(id),
            "light" if can.iter().any(|c| c == "use") => self.world.has_switch(id),
            _ => true,
        }).cloned().collect();
        for (is, what) in [(has(|a| !a.seats.is_empty()), "seat"), (has(|a| !a.controls.is_empty()), "control"), (has(|a| !a.climbs.is_empty()), "climb")] {
            if is {
                out.push(what.into());
            }
        }
        out.sort();
        out
    }

    /// How far each of `points` (in `pl`'s own metres, as the answers are) is from what is solid
    /// there, asked no farther than `within`: negative within it.
    fn distances(&mut self, pl: &PlacedElement, points: &[[f32; 3]], within: f32) -> Result<Vec<f32>, String> {
        if points.is_empty() {
            return Ok(Vec::new());
        }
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
        let can = match self.ids.is_empty() || e.can.is_empty() {
            true => can.to_vec(),
            false => self.offers(self.piece(e.piece)?.id, can),
        };
        if let Some(want) = e.can.iter().find(|w| !can.contains(w)) {
            return Err(format!("it has no `{want}` (it has {})", can.join(", ")));
        }
        if self.ids.is_empty() {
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
        }
        let pl = self.piece(e.piece)?;
        let id = pl.id;
        if let Some(alive) = e.alive
            && alive != self.world.life(id).is_some()
        {
            return Err(if alive { "it has no life" } else { "it is alive" }.into());
        }
        if let Some(lit) = e.lit
            && lit != self.world.is_lit(id)
        {
            return Err(if lit { "it gives no light" } else { "it gives light" }.into());
        }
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
        if e.tall.is_some() || e.grew.is_some() {
            let top = self.top(&pl).ok_or("it has no shape to be tall")?;
            if let Some(tall) = e.tall {
                within("it is this tall (m):", top, tall)?;
            }
            if let Some(grew) = e.grew {
                within("it grew (m)", top - self.was.get(e.piece).copied().unwrap_or(top), grew)?;
            }
        }
        Ok(())
    }
}

/// `seconds` of the world's clock, as a window runs it, `who` standing by.
fn pass(world: &mut World, who: &str, body: &mut Body, seconds: f32) {
    for _ in 0..(seconds / FRAME).round() as u32 {
        let ps = seen(body);
        world.tick(FRAME, Actor { id: who, body }, &ps, 0, 0);
    }
}

fn seen(body: &Body) -> PlayerState {
    PlayerState { feet: body.feet.map(|c| c as f32), size: body.size, ..PlayerState::default() }
}

/// Which way `aim` is from `eye`, and how far.
fn towards(eye: [f64; 3], aim: [f32; 3]) -> ([f32; 3], f32) {
    let d = [0, 1, 2].map(|a| aim[a] - eye[a] as f32);
    let far = crate::math::dot3(d, d).sqrt().most(1e-6);
    (d.map(|c| c / far), far)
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
    let asked = Action::Upgrade { id, module: module.into(), from: upgrade.from.clone(), to: upgrade.to.clone(), params: upgrade.params.clone(), parted: Vec::new() };
    act(&mut world, &mut body, asked, "made")?;
    if kept(&world) != others {
        return Err("in the copy it changed something else too".into());
    }
    let mut seen = Vec::new();
    pass(&mut world, who, &mut body, seconds);
    if let Some(id) = id {
        let Some(pl) = world.find(id).cloned() else { return Err(format!("in the copy it was gone after {seconds} s")) };
        if let Some(r) = world.reading(id, None) {
            let wrong = match (world.life(id).and_then(|l| l.refusal), r.next, r.then) {
                (Some(Refusal::OutOfRoom), ..) => ", stopped where its room ends".into(),
                (_, Next::Stopped, Some(Err(why))) => format!(", stopped: {why}"),
                (_, Next::Stopped, _) => ", stopped after a failed step".into(),
                (Some(_), _, Some(Err(why))) => format!(", waits: {why}"),
                _ => String::new(),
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
