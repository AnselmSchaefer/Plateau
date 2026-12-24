//! Everything an area's program needs (POC_PLAN.md, step 1). An area is one Rust file: a type that
//! is an `Area`, and `area!` naming it. The engine asks it, a batch of points at a time, what is at
//! each for a viewer of a size (`Area::sample`): how far to the nearest surface and that surface's
//! material. It asks once what the area is (`Area::describe`): its name, the places it means for
//! one size, its borders. The engine decides everything else: physics, who reaches where, what
//! players build.
//!
//! An area is 64 m square (`WIDTH`): x and z from 0 to 64, y up, in metres, the ground about y = 0.
//!
//! **Detail grows as the viewer shrinks.** A viewer `size` tall sees detail down to about a tenth
//! of their height (`View::finest`): a person (1.7 m) sees stone blocks, the tiny (1.7 cm) their
//! cracks and grains. Add a detail only where `View::sees` says it is seen,
//! and fade it in by that, so nothing jumps as a viewer grows or shrinks, and so what a smaller
//! viewer sees is the larger one's world with more in it, never another world.
//!
//! **Distances are never too long.** A distance may be less than the true one, never more: the
//! engine steps that far without looking. The sums here keep that; scaling a distance up does not.
//!
//! **The same everywhere.** An area must give the same answers, bit for bit, on every machine and
//! natively as in WebAssembly. So it uses only what IEEE 754 makes exact: `+ - * /`, `sqrt`,
//! `floor`, comparisons, and this crate's own `min`, `max`, `abs`, `sin`, `cos`, `atan2`. Never the
//! standard library's `sin`, `exp`, `powf` and the like (their results differ from one machine to
//! the next), its `min`, `max` or `clamp` (they may differ on the sign of a zero), `mul_add`, or a
//! float's bits.
//!
//! The crate needs nothing but `std`, and builds with the bindings it carries (made ahead of time
//! from `wit/region.wit`), so an area's build is this crate and one file.

#[doc(hidden)]
#[allow(clippy::all, dead_code, unused_imports, unused_unsafe)]
#[rustfmt::skip]
pub mod bindings;
pub mod character;
#[doc(hidden)]
#[allow(clippy::all, dead_code, unused_imports, unused_unsafe)]
#[rustfmt::skip]
pub mod character_bindings;
pub mod land;
pub mod mesh;
pub mod life;
pub mod workings;
#[doc(hidden)]
pub mod rt;

use std::ops::{Add, Div, Mul, Neg, Sub};

pub use bindings::plateau::region::types::{
    Affordances, Answer, Borders, Cardinality, Climb, Command, Control, Course, CourseKind, CoursePoint, Description, Edge, ElementBounds, Inputs, Instance, Light, Material,
    MeshData, OnCut, Part, PartInput, PartKind, Place, PlayerState, Point, Relation, RelationKind, Scatter, Scene, Seat, Size, Tie, Vertex, WayKind,
    Deed, Grip, Hearth, Mill, Plug, Seeding, Shaft, Socket, Stroke, Tank, Tinder, WaterWheel, Workings,
};
pub use land::{Channel, Land, RiversAt, Way, WaysAt, land};
pub use workings::materials;
pub use mesh::{MeshBuilder, Quat, SceneBuilder, instance, light};

/// How wide an area is, along x and along z, in metres.
pub const WIDTH: f32 = 64.0;

/// The two sizes' heights, in metres.
pub const TINY: f32 = 0.017;
pub const PERSON: f32 = 1.7;

/// What a script is told each time it runs (WORLD_PLAN.md, R2): the world's clock, and the players
/// nearest what it runs for, nearest first, at most `MOST_NEAR`, in its own frame (none when no
/// one is in the world).
#[derive(Clone, Debug, Default)]
pub struct Now {
    /// Seconds since the world began.
    pub time: f32,
    pub players: Vec<PlayerState>,
}

/// The most players a script is told of: those nearest it.
pub const MOST_NEAR: usize = 8;

impl Now {
    /// The player nearest it, if anyone is in the world.
    pub fn nearest(&self) -> Option<&PlayerState> {
        self.players.first()
    }

    /// The players whose feet are within `reach` metres of `at`, nearest it first.
    pub fn within(&self, at: Point, reach: f32) -> impl Iterator<Item = &PlayerState> {
        self.players.iter().filter(move |p| (p.feet - at).length() <= reach)
    }
}

/// An area: made once when it is loaded, with its seed, then asked what is where, what procedural
/// meshes/instances it builds (`scene`), and how it behaves at runtime (`tick`, `interact`).
pub trait Area: 'static {
    /// Opt in to durable events by returning `Some(self)` and implementing `life::Lifecycle`.
    fn lifecycle(&self) -> Option<&dyn life::Lifecycle> {
        None
    }

    fn new(seed: u64) -> Self;
    /// What the area is: its name, its places, its borders. Asked once.
    fn describe(&self) -> Description;
    /// What is at `at` for `view`: the distance to the nearest surface (negative inside) and its
    /// material.
    fn sample(&self, at: Point, view: &View) -> Answer;
    /// Raw procedural meshes, static/dynamic instances, and initial lights. Asked once on load.
    fn scene(&self) -> Scene {
        Scene { meshes: Vec::new(), instances: Vec::new(), lights: Vec::new() }
    }
    /// Run on the world's clock, `dt` seconds a step (optional animations, contraptions,
    /// physics): `now` is the clock and the players nearest the area.
    fn tick(&mut self, _dt: f32, _now: &Now) -> Vec<Command> {
        Vec::new()
    }
    /// `who` used it (`F` / right-click); `now` as `tick` has it, `who` among its players.
    fn interact(&mut self, _who: &PlayerState, _now: &Now) -> Vec<Command> {
        Vec::new()
    }
    /// Local SDF bounding box & blend width when this module is a standalone carvable landform
    /// element (`None` for full areas and pure procedural `Scene` elements).
    fn element_bounds(&self) -> Option<ElementBounds> {
        None
    }
    /// What it scatters over its surface (`Scatter`, `scatter`): what is thin and repeated (grass
    /// blades, tufts, flowers) belongs here, not in `sample`, which keeps what can be carved.
    /// Asked once.
    fn scatter(&self) -> Vec<Scatter> {
        Vec::new()
    }
    /// What it offers a character (`Affordances`: seats, controls and climbs; WORLD_PLAN.md
    /// phase M, ISLAND_PLAN.md I2). Asked once. An area's are not yet used: only an element's.
    fn affordances(&self) -> Affordances {
        Affordances { seats: Vec::new(), controls: Vec::new(), climbs: Vec::new() }
    }
    /// One of its controls worked by a character, each step: what it does about it. `Command::Drive` works one of its parts, `Command::Propel` moves the whole of it
    /// (an element without parts), `Command::Jolt` tells who sits in a seat.
    fn control(&mut self, _inputs: &Inputs, _worker: &PlayerState, _time: f32) -> Vec<Command> {
        Vec::new()
    }
    /// What it is made of that moves it (`Part`; WORLD_PLAN.md phase N).
    /// Asked once. An area's are not used: an area does not move.
    fn parts(&self) -> Vec<Part> {
        Vec::new()
    }
    /// What it does with other things (`Workings`; ISLAND_PLAN.md I5). Asked once. An area's are not used.
    fn workings(&self) -> Workings {
        Workings::default()
    }
    /// The kinds of relation it declares (`RelationKind`; WORLD_PLAN.md phase O). Asked once. An area's are not used.
    fn declares(&self) -> Vec<RelationKind> {
        Vec::new()
    }
    /// What it takes away from what it is placed on, an element's (`Element::opens`;
    /// WORLD_PLAN.md phase S). An area's is not asked.
    fn opens(&self, _at: Point, _view: &View) -> Option<f32> {
        None
    }
}

impl Scatter {
    /// One kind of thing to scatter over the surface (`Area::scatter`): `mesh` (made with
    /// `MeshBuilder`, its foot at the origin and up +y), `density` a square metre, on the materials
    /// `on`, for viewers from `seen_from` to `seen_to` tall. Grows on ground at least half upright,
    /// each tipped up to a tenth of a radian and a fifth larger or smaller, swaying a little; say
    /// otherwise with `upright`, `lean` and `sway`.
    pub fn of(mesh: MeshData, density: f32, on: &[Material], seen_from: f32, seen_to: f32) -> Scatter {
        Scatter { mesh, density, on: on.iter().fold(0u32, |m, &k| m | 1 << k as u32), upright: 0.5, seen_from, seen_to, lean: 0.1, vary: 0.2, sway: 0.05 }
    }

    /// How level the ground must be: the least upward part of its normal.
    pub fn upright(mut self, upright: f32) -> Scatter {
        self.upright = upright;
        self
    }

    /// How far each is tipped from upright at most (radians), and how much larger or smaller.
    pub fn lean(mut self, lean: f32, vary: f32) -> Scatter {
        self.lean = lean;
        self.vary = vary;
        self
    }

    /// How far its top sways, as a share of its height.
    pub fn sway(mut self, sway: f32) -> Scatter {
        self.sway = sway;
        self
    }
}

impl ElementBounds {
    pub fn new(lo: Point, hi: Point, blend: f32) -> ElementBounds {
        ElementBounds { lo, hi, blend }
    }
}

/// A standalone composable `.wasm` element that can be placed onto any existing area at any size
/// (tiny to person) without recompiling the base area.
///
/// Authored in element-local space centered around `(0, 0, 0)` with its base at `y = 0`:
/// - **Procedural `Scene` objects** (trees, bridges, lanterns, contraptions): leave `sdf_bounds()`
///   as `None` and emit raw meshes, instances (`solid: true` for collision), lights, and optional
///   local-space `tick` / `interact` commands.
/// - **Carvable SDF landforms** (hills, boulders, arches, caves): return `Some(ElementBounds)`
///   from `sdf_bounds()` and implement `sample()` in local coordinates (optionally also adding
///   procedural `Scene` details).
pub trait Element: 'static {
    /// Opt in to durable events by returning `Some(self)` and implementing `life::Lifecycle`.
    fn lifecycle(&self) -> Option<&dyn life::Lifecycle> {
        None
    }

    fn new(seed: u64) -> Self;
    fn name(&self) -> &str;
    fn sdf_bounds(&self) -> Option<ElementBounds> {
        None
    }
    fn sample(&self, _at: Point, _view: &View) -> Answer {
        Answer::new(1e4, Material::Soil)
    }
    fn scene(&self) -> Scene {
        Scene { meshes: Vec::new(), instances: Vec::new(), lights: Vec::new() }
    }
    /// Run on the world's clock (`Area::tick`): `now` the clock and the players nearest it, in its
    /// own frame.
    fn tick(&mut self, _dt: f32, _now: &Now) -> Vec<Command> {
        Vec::new()
    }
    /// `who` used it (`Area::interact`).
    fn interact(&mut self, _who: &PlayerState, _now: &Now) -> Vec<Command> {
        Vec::new()
    }
    /// What it scatters over its own surface, a landform's (`Area::scatter`): asked once.
    fn scatter(&self) -> Vec<Scatter> {
        Vec::new()
    }
    /// What it offers a character: seats it may sit in, controls it may work (`Area::affordances`,
    /// WORLD_PLAN.md phase M). Asked once for each placement, after `new` (its `params` known).
    fn affordances(&self) -> Affordances {
        Affordances { seats: Vec::new(), controls: Vec::new(), climbs: Vec::new() }
    }
    /// One of its controls worked, each step it is worked (`Area::control`): by `worker`, whose
    /// `velocity` and `spin` are its own, at the world's `time`.
    fn control(&mut self, _inputs: &Inputs, _worker: &PlayerState, _time: f32) -> Vec<Command> {
        Vec::new()
    }
    /// What it is made of that moves it (WORLD_PLAN.md, phase N): wheels, a hull, paddles,
    /// propellers, wings, rotors, sails, legs, jets and the motors that drive them (`Part`). An
    /// element with parts is a body the engine steps: gravity, what it touches and what it is in
    /// move it, and its parts, each only in its own medium. Its `control` works them
    /// (`Command::Drive`). Asked once for each placement, after `new`.
    fn parts(&self) -> Vec<Part> {
        Vec::new()
    }
    /// What it does with other things (ISLAND_PLAN.md, I5): the grips a hand holds it by, the strokes
    /// it makes held or worked, what fits on it and what it fits, what it runs on, the heat it gives
    /// off, how it burns, what it mills, how it seeds. Asked once for each placement, after `new`.
    fn workings(&self) -> Workings {
        Workings::default()
    }
    /// The kinds of relation it declares (WORLD_PLAN.md, phase O): what it may be tied, fixed or
    /// joined to, each by its bare name (`tether`; the engine names it `rope/tether`, after the
    /// module), as properties the engine keeps (`RelationKind`). At most 8. Asked once, when the
    /// module is loaded. What it is in now: `relations()`.
    fn declares(&self) -> Vec<RelationKind> {
        Vec::new()
    }
    /// What it takes away from what it is placed on (WORLD_PLAN.md phase S): how far `at` is from the space it opens, negative inside, as `sample` answers distances;
    /// `None` if it opens nothing and only adds (every element but a lake's, a river's, a pit's).
    /// What it opens is carved out of the ground and what was made before it, smoothly by its
    /// blend, the walls left of what they were; then what `sample` answers is added, not blended:
    /// the water in what it opened, a bed of sand. Answer `None` for every point or for none, and
    /// whatever its params.
    fn opens(&self, _at: Point, _view: &View) -> Option<f32> {
        None
    }
}

/// The sorts of thing an end of a declared relation may be (`RelationKind::new`), one bit each.
pub mod ends {
    /// A placed element.
    pub const ELEMENT: u8 = 1;
    /// An area's own solid object (the pond's raft).
    pub const OBJECT: u8 = 2;
    /// A character: a player, as whatever they are.
    pub const CHARACTER: u8 = 4;
    pub const TERRAIN: u8 = 8;
}

impl RelationKind {
    /// A kind named `name` (bare: the engine puts the module's name before it) relating `from`
    /// to `to` (`ends`' bits): many of it, nothing held up, nothing moved with, ending when an end
    /// is cut, taken away or moved, and carrying no numbers. Each property is changed by its method.
    pub fn new(name: &str, from: u8, to: u8) -> RelationKind {
        RelationKind {
            name: name.to_string(),
            from,
            to,
            cardinality: Cardinality::Many,
            holds_up: false,
            moves_with: false,
            acyclic: false,
            on_cut: OnCut::Ends,
            stays_removed: false,
            stays_moved: false,
            length: false,
            values: 0,
        }
    }

    pub fn cardinality(self, cardinality: Cardinality) -> RelationKind {
        RelationKind { cardinality, ..self }
    }

    /// The `from` is held up by its `to`.
    pub fn holds_up(self) -> RelationKind {
        RelationKind { holds_up: true, ..self }
    }

    /// The `from` goes with its `to` wherever the world moves it.
    pub fn moves_with(self) -> RelationKind {
        RelationKind { moves_with: true, ..self }
    }

    pub fn acyclic(self) -> RelationKind {
        RelationKind { acyclic: true, ..self }
    }

    pub fn on_cut(self, on_cut: OnCut) -> RelationKind {
        RelationKind { on_cut, ..self }
    }

    /// It stays when an end is taken away, as history.
    pub fn stays_removed(self) -> RelationKind {
        RelationKind { stays_removed: true, ..self }
    }

    /// It stays when an end is carried or falls elsewhere.
    pub fn stays_moved(self) -> RelationKind {
        RelationKind { stays_moved: true, ..self }
    }

    /// Each relation of it carries `n` numbers (at most 4).
    pub fn values(self, n: u32) -> RelationKind {
        RelationKind { values: n, ..self }
    }

    /// Its first number is the tie's length (metres): what moves with its `to` goes only once
    /// farther than that, drawn back to it, and may follow a character. Carries at least one number.
    pub fn length(self) -> RelationKind {
        RelationKind { length: true, values: self.values.max(1), ..self }
    }
}

/// Asks the world to relate this element, as `from`, to `other` (as `Relation::other` names it,
/// or `@`: the player whose `interact` or `tick` this is) by its own module's kind `kind` (bare),
/// with `values`. Asked in `tick` or `interact`.
pub fn relate(kind: &str, other: &str, values: &[f32]) -> Command {
    Command::Relate(Tie { kind: kind.to_string(), outgoing: true, other: other.to_string(), values: values.to_vec() })
}

/// Asks the world to end the relation `kind` from this element to `other` (`relate`).
pub fn unrelate(kind: &str, other: &str) -> Command {
    Command::Unrelate(Tie { kind: kind.to_string(), outgoing: true, other: other.to_string(), values: Vec::new() })
}

impl Relation {
    /// Whether it is of the kind named `kind` (its full name, `crank/powers`, or its bare name).
    pub fn is(&self, kind: &str) -> bool {
        self.kind == kind || self.kind.split_once('/').is_some_and(|(_, bare)| bare == kind)
    }
}

/// The relations of declared kinds this element is an end of, as they are now
/// (WORLD_PLAN.md phase O): ask in `tick`, `interact` or `control`.
pub fn relations() -> Vec<Relation> {
    #[cfg(target_arch = "wasm32")]
    {
        bindings::plateau::region::host::relations()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Vec::new()
    }
}

impl Part {
    fn of(kind: PartKind, at: Point, axis: Point, size: Point) -> Part {
        Part { kind, at, axis, size, mass: 0.0, power: 0.0, drives: 0, steers: 0.0, brakes: false }
    }

    /// A wheel of `radius` whose hub is at `at`, its axle across the element (x).
    pub fn wheel(at: Point, radius: f32) -> Part {
        Part::of(PartKind::Wheel, at, point(1.0, 0.0, 0.0), point(radius, 0.0, 0.0))
    }

    /// A closed hull about `at`, `half` its half extents along the element's axes.
    pub fn hull(at: Point, half: Point) -> Part {
        Part::of(PartKind::Hull, at, point(0.0, 1.0, 0.0), half)
    }

    /// A paddle's blade at `at` (where it is in the stroke), `area` square metres, pushing the
    /// element forward (-z) when driven forward.
    pub fn paddle(at: Point, area: f32) -> Part {
        Part::of(PartKind::Paddle, at, point(0.0, 0.0, -1.0), point(area, 0.0, 0.0))
    }

    /// A propeller of `radius` at `at`, pushing along `axis` when driven forward.
    pub fn propeller(at: Point, axis: Point, radius: f32) -> Part {
        Part::of(PartKind::Propeller, at, axis, point(radius, 0.0, 0.0))
    }

    /// A wing at `at`, `span` wide and `chord` deep, its up `up` (its chord along the element's
    /// forward): a fin's up is across the element (x).
    pub fn wing(at: Point, up: Point, span: f32, chord: f32) -> Part {
        Part::of(PartKind::Wing, at, up, point(span, 0.0, chord))
    }

    /// A rotor of `radius` at `at`, lifting along `axis`.
    pub fn rotor(at: Point, axis: Point, radius: f32) -> Part {
        Part::of(PartKind::Rotor, at, axis, point(radius, 0.0, 0.0))
    }

    /// A sail of `area` square metres at `at`, its normal across the element (x) until trimmed.
    pub fn sail(at: Point, area: f32) -> Part {
        Part::of(PartKind::Sail, at, point(1.0, 0.0, 0.0), point(area, 0.0, 0.0))
    }

    /// A leg whose foot is at `at`, `reach` its foot's reach.
    pub fn leg(at: Point, reach: f32) -> Part {
        Part::of(PartKind::Leg, at, point(1.0, 0.0, 0.0), point(reach, 0.0, 0.0))
    }

    /// A jet at `at`, pushing along `axis`.
    pub fn jet(at: Point, axis: Point) -> Part {
        Part::of(PartKind::Jet, at, axis, point(0.0, 0.0, 0.0))
    }

    /// A motor of `power` watts weighing `mass` kg at `at`, driving the parts `drives` (their
    /// places in the parts).
    pub fn motor(at: Point, power: f32, mass: f32, drives: &[u32]) -> Part {
        let drives = drives.iter().fold(0u32, |m, &k| m | 1u32.checked_shl(k).unwrap_or(0));
        Part { power, mass, drives, ..Part::of(PartKind::Motor, at, point(0.0, 1.0, 0.0), point(0.0, 0.0, 0.0)) }
    }

    /// Its axis turned to `axis`.
    pub fn axis(mut self, axis: Point) -> Part {
        self.axis = axis;
        self
    }

    /// It weighs `mass` kg beyond the meshes.
    pub fn mass(mut self, mass: f32) -> Part {
        self.mass = mass;
        self
    }

    /// It turns up to `radians` when steered.
    pub fn steers(mut self, radians: f32) -> Part {
        self.steers = radians;
        self
    }

    /// It can be braked.
    pub fn brakes(mut self) -> Part {
        self.brakes = true;
        self
    }
}

/// Works part `part` (its place in `parts`): `throttle` -1 to 1, `steer` -1 to 1, `brake` 0 to 1.
pub fn drive(part: u32, throttle: f32, steer: f32, brake: f32) -> Command {
    Command::Drive(PartInput { part, throttle, steer, brake })
}

impl Seat {
    /// A seat named `name` whose top is at `at`, facing the element's forward (-z) turned `facing`
    /// radians about +y, for characters `shortest` to `tallest` metres tall and at most `heaviest`
    /// kg.
    pub fn new(name: &str, at: Point, facing: f32, shortest: f32, tallest: f32, heaviest: f32) -> Seat {
        Seat { name: name.into(), at, facing, shortest, tallest, heaviest }
    }
}

impl Control {
    /// A control named `name` worked from seat `seat` (its place in the seats), reached at `at`,
    /// with these axes and buttons, by characters `shortest` to `tallest` metres tall.
    pub fn from_seat(name: &str, seat: u32, at: Point, shortest: f32, tallest: f32, axes: &[&str], buttons: &[&str]) -> Control {
        Control {
            name: name.into(),
            seat: Some(seat),
            at,
            reach: 1.0,
            shortest,
            tallest,
            axes: axes.iter().map(|a| a.to_string()).collect(),
            buttons: buttons.iter().map(|b| b.to_string()).collect(),
        }
    }

    /// A control named `name` worked standing, within `reach` of `at` (a handle, a lever).
    pub fn standing(name: &str, at: Point, reach: f32, shortest: f32, tallest: f32, axes: &[&str], buttons: &[&str]) -> Control {
        Control { seat: None, reach, ..Control::from_seat(name, 0, at, shortest, tallest, axes, buttons) }
    }
}

impl Climb {
    /// A hold named `name` running straight from `low` up to `high`, taken within `reach` of it by
    /// characters `shortest` to `tallest` metres tall (all at the element's scale of 1).
    pub fn new(name: &str, low: Point, high: Point, reach: f32, shortest: f32, tallest: f32) -> Climb {
        Climb { name: name.into(), low, high, reach, shortest, tallest }
    }
}

impl Inputs {
    /// Axis `k` (-1 to 1), or nought if it has not that many.
    pub fn axis(&self, k: usize) -> f32 {
        self.axes.get(k).copied().unwrap_or(0.0)
    }

    /// Whether button `k` is held.
    pub fn button(&self, k: u32) -> bool {
        k < 32 && (self.buttons >> k) & 1 == 1
    }
}

/// What this placement was given to fit (WORLD_PLAN.md phase I): at most
/// 64 finite numbers, the same for as long as the placement is, empty for an element placed with
/// none. An area in a world is given where its tile lies (`tile`). Ask once, in `new`. For a site they are its measures, in the order
/// `make/ELEMENT_GUIDE.md` ("Params") gives; `param` reads one with a default.
pub fn params() -> Vec<f32> {
    #[cfg(target_arch = "wasm32")]
    {
        bindings::plateau::region::host::params()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        native::PARAMS.with(|p| p.borrow().clone())
    }
}

/// Where this area's tile lies on the world's grid (WORLD_PLAN.md phase S):
/// `[gx, gz]`, its corner at x = 64 gx, z = 64 gz of the world; `[0, 0]` for an area by itself.
/// Ground made from where it is in the world (`x + 64 gx`, `z + 64 gz`) meets its neighbour's at
/// every edge without either being told the other's. Ask once, in `new`.
pub fn tile() -> [i32; 2] {
    let p = params();
    [param(&p, 0, 0.0) as i32, param(&p, 1, 0.0) as i32]
}

/// The `index`th of `params`, or `default` if there are not that many.
pub fn param(params: &[f32], index: usize, default: f32) -> f32 {
    params.get(index).copied().unwrap_or(default)
}

/// Exports a type implementing `Element` as a standalone composable Plateau `.wasm` module
/// (`element!(OakTree);`). Uses the exact same sandboxed `plateau:region` contract as
/// `area!`, plus `element-bounds` metadata and native `played(seed)` for tests.
#[macro_export]
macro_rules! element {
    ($ty:ty) => {
        #[doc(hidden)]
        pub struct __PlateauElementArea($ty);

        impl $crate::Area for __PlateauElementArea {
            fn lifecycle(&self) -> ::core::option::Option<&dyn $crate::life::Lifecycle> {
                <$ty as $crate::Element>::lifecycle(&self.0)
            }
            fn new(seed: u64) -> Self {
                __PlateauElementArea(<$ty as $crate::Element>::new(seed))
            }
            fn describe(&self) -> $crate::Description {
                $crate::Description {
                    name: <$ty as $crate::Element>::name(&self.0).into(),
                    places: ::std::vec::Vec::new(),
                    borders: $crate::Borders::of_ground(|_, _| 0.0),
                }
            }
            fn sample(&self, at: $crate::Point, view: &$crate::View) -> $crate::Answer {
                <$ty as $crate::Element>::sample(&self.0, at, view)
            }
            fn scene(&self) -> $crate::Scene {
                <$ty as $crate::Element>::scene(&self.0)
            }
            fn tick(&mut self, dt: f32, now: &$crate::Now) -> ::std::vec::Vec<$crate::Command> {
                <$ty as $crate::Element>::tick(&mut self.0, dt, now)
            }
            fn interact(&mut self, who: &$crate::PlayerState, now: &$crate::Now) -> ::std::vec::Vec<$crate::Command> {
                <$ty as $crate::Element>::interact(&mut self.0, who, now)
            }
            fn element_bounds(&self) -> ::core::option::Option<$crate::ElementBounds> {
                <$ty as $crate::Element>::sdf_bounds(&self.0)
            }
            fn scatter(&self) -> ::std::vec::Vec<$crate::Scatter> {
                <$ty as $crate::Element>::scatter(&self.0)
            }
            fn affordances(&self) -> $crate::Affordances {
                <$ty as $crate::Element>::affordances(&self.0)
            }
            fn control(&mut self, inputs: &$crate::Inputs, worker: &$crate::PlayerState, time: f32) -> ::std::vec::Vec<$crate::Command> {
                <$ty as $crate::Element>::control(&mut self.0, inputs, worker, time)
            }
            fn parts(&self) -> ::std::vec::Vec<$crate::Part> {
                <$ty as $crate::Element>::parts(&self.0)
            }
            fn workings(&self) -> $crate::Workings {
                <$ty as $crate::Element>::workings(&self.0)
            }
            fn declares(&self) -> ::std::vec::Vec<$crate::RelationKind> {
                <$ty as $crate::Element>::declares(&self.0)
            }
            fn opens(&self, at: $crate::Point, view: &$crate::View) -> ::core::option::Option<f32> {
                <$ty as $crate::Element>::opens(&self.0, at, view)
            }
        }

        $crate::area!(__PlateauElementArea);
    };
}

/// Makes the type an area: `area!(Garden);` once, in the area's file. Built for WebAssembly it
/// exports the world's functions; built for the machine (the engine's tests), it gives
/// `played(seed)`, the area to play natively (`native`).
#[macro_export]
macro_rules! area {
    ($ty:ty) => {
        /// The canonical ABI's allocator, exported for the engine to give the area its points.
        #[cfg(target_arch = "wasm32")]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn cabi_realloc(old: *mut u8, old_len: usize, align: usize, new_len: usize) -> *mut u8 {
            unsafe { $crate::rt::realloc(old, old_len, align, new_len) }
        }

        /// The area, played without WebAssembly.
        #[cfg(not(target_arch = "wasm32"))]
        pub fn played(seed: u64) -> ::std::boxed::Box<dyn $crate::native::Played> {
            ::std::boxed::Box::new(<$ty as $crate::Area>::new(seed))
        }

        #[cfg(target_arch = "wasm32")]
        const _: () = {
            thread_local!(static AREA: ::std::cell::RefCell<Option<$ty>> = const { ::std::cell::RefCell::new(None) });

            fn with<R>(f: impl FnOnce(&$ty) -> R) -> R {
                AREA.with(|cell| {
                    let mut guard = cell.borrow_mut();
                    let a = guard.get_or_insert_with(|| <$ty as $crate::Area>::new($crate::bindings::plateau::region::host::seed()));
                    f(a)
                })
            }

            fn with_mut<R>(f: impl FnOnce(&mut $ty) -> R) -> R {
                AREA.with(|cell| {
                    let mut guard = cell.borrow_mut();
                    let a = guard.get_or_insert_with(|| <$ty as $crate::Area>::new($crate::bindings::plateau::region::host::seed()));
                    f(a)
                })
            }

            use $crate::life as life_api;
            struct Exports;

            impl $crate::bindings::Guest for Exports {
                fn describe_forms() -> life_api::Definition {
                    with(|a| $crate::Area::lifecycle(a).map_or_else(
                        || life_api::Definition { forms: vec![], parameters: vec![], mature: None },
                        |life| life.describe_forms(),
                    ))
                }

                fn initial(input: life_api::DefinitionInput, form: u16, now: life_api::Context) -> ::core::result::Result<life_api::Start, life_api::Failure> {
                    with(|a| $crate::Area::lifecycle(a).ok_or(life_api::Failure::Unavailable)?.initial(input, form, now))
                }

                fn validate_life(input: life_api::DefinitionInput, current: life_api::Life) -> ::core::result::Result<(), life_api::Failure> {
                    with(|a| $crate::Area::lifecycle(a).ok_or(life_api::Failure::Unavailable)?.validate_life(input, current))
                }

                fn describe_body(input: life_api::DefinitionInput, current: life_api::Life, revision: u32) -> ::core::result::Result<life_api::Body, life_api::Failure> {
                    with(|a| $crate::Area::lifecycle(a).ok_or(life_api::Failure::Unavailable)?.describe_body(input, current, revision))
                }

                fn respond(input: life_api::DefinitionInput, current: life_api::Life, event: life_api::Cause, now: life_api::Context) -> ::core::result::Result<life_api::Proposal, life_api::Failure> {
                    with(|a| $crate::Area::lifecycle(a).ok_or(life_api::Failure::Unavailable)?.respond(input, current, event, now))
                }

                fn partition(input: life_api::DefinitionInput, current: life_api::Life, cut: life_api::Separation, pieces: ::std::vec::Vec<life_api::Fragment>, now: life_api::Context) -> ::core::result::Result<::std::vec::Vec<life_api::Survivor>, life_api::Failure> {
                    with(|a| $crate::Area::lifecycle(a).ok_or(life_api::Failure::Unavailable)?.partition(input, current, cut, pieces, now))
                }

                fn sample(points: ::std::vec::Vec<$crate::Point>, size: f32) -> ::std::vec::Vec<$crate::Answer> {
                    with(|a| $crate::sample_all(a, &points, size))
                }

                fn describe() -> $crate::Description {
                    with(|a| $crate::Area::describe(a))
                }

                fn scene() -> $crate::Scene {
                    with(|a| $crate::Area::scene(a))
                }

                fn tick(dt: f32, time: f32, players: ::std::vec::Vec<$crate::PlayerState>) -> ::std::vec::Vec<$crate::Command> {
                    with_mut(|a| $crate::Area::tick(a, dt, &$crate::Now { time, players }))
                }

                fn interact(time: f32, who: $crate::PlayerState, players: ::std::vec::Vec<$crate::PlayerState>) -> ::std::vec::Vec<$crate::Command> {
                    with_mut(|a| $crate::Area::interact(a, &who, &$crate::Now { time, players }))
                }

                fn element_bounds() -> ::core::option::Option<$crate::ElementBounds> {
                    with(|a| $crate::Area::element_bounds(a))
                }

                fn scatter() -> ::std::vec::Vec<$crate::Scatter> {
                    with(|a| $crate::Area::scatter(a))
                }

                fn affordances() -> $crate::Affordances {
                    with(|a| $crate::Area::affordances(a))
                }

                fn control(inputs: $crate::Inputs, time: f32, worker: $crate::PlayerState) -> ::std::vec::Vec<$crate::Command> {
                    with_mut(|a| $crate::Area::control(a, &inputs, &worker, time))
                }

                fn parts() -> ::std::vec::Vec<$crate::Part> {
                    with(|a| $crate::Area::parts(a))
                }

                fn workings() -> $crate::Workings {
                    with(|a| $crate::Area::workings(a))
                }

                fn declares() -> ::std::vec::Vec<$crate::RelationKind> {
                    with(|a| $crate::Area::declares(a))
                }

                fn opens(points: ::std::vec::Vec<$crate::Point>, size: f32) -> ::core::option::Option<::std::vec::Vec<f32>> {
                    with(|a| $crate::opens_all(a, &points, size))
                }
            }

            $crate::__export_region_impl!(Exports with_types_in $crate::bindings);
        };
    };
}

/// A batch answered: one answer a point, for a viewer `size` tall. Used by `area!`.
#[doc(hidden)]
pub fn sample_all<A: Area>(area: &A, points: &[Point], size: f32) -> Vec<Answer> {
    let view = View::new(size);
    points.iter().map(|&p| area.sample(p, &view)).collect()
}

/// What a batch opens, for a viewer `size` tall: a distance a point, or none if the first opens
/// nothing (`Area::opens`). Used by `area!`.
#[doc(hidden)]
pub fn opens_all<A: Area>(area: &A, points: &[Point], size: f32) -> Option<Vec<f32>> {
    let view = View::new(size);
    points.iter().map(|&p| area.opens(p, &view)).collect()
}

/// An area played without WebAssembly, its source compiled for the machine it runs on: the
/// engine's tests play the areas of `areas/` so, as stand-ins for their modules (`area!` gives
/// each a `played(seed)`).
#[cfg(not(target_arch = "wasm32"))]
#[doc(hidden)]
pub mod native {
    use crate::{Answer, Area, Command, Description, ElementBounds, Now, PlayerState, Point, Scatter, Scene};

    thread_local!(pub(crate) static PARAMS: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) });
    thread_local!(pub(crate) static LAND: std::cell::RefCell<Option<crate::bindings::plateau::region::types::Land>> = const { std::cell::RefCell::new(None) });

    /// Runs `f` (making an area natively, as `played`) with `land` as what `land()` answers, as the
    /// engine gives an area in a landscape its part of it.
    pub fn with_land<R>(land: Option<crate::bindings::plateau::region::types::Land>, f: impl FnOnce() -> R) -> R {
        let old = LAND.with(|l| std::mem::replace(&mut *l.borrow_mut(), land));
        let out = f();
        LAND.with(|l| *l.borrow_mut() = old);
        out
    }

    /// Runs `f` (making an area or element natively, as `played`) with `params` as what `params()`
    /// answers, as the engine gives them to a placement.
    pub fn with_params<R>(params: &[f32], f: impl FnOnce() -> R) -> R {
        let old = PARAMS.with(|p| std::mem::replace(&mut *p.borrow_mut(), params.to_vec()));
        let out = f();
        PARAMS.with(|p| *p.borrow_mut() = old);
        out
    }

    /// An area as the engine's tests play it, as the world's exports are called.
    pub trait Played {
        fn sample(&self, points: &[Point], size: f32, out: &mut Vec<Answer>);
        fn describe(&self) -> Description;
        fn scene(&self) -> Scene {
            Scene { meshes: Vec::new(), instances: Vec::new(), lights: Vec::new() }
        }
        fn tick(&mut self, _dt: f32, _now: &Now) -> Vec<Command> {
            Vec::new()
        }
        fn interact(&mut self, _who: &PlayerState, _now: &Now) -> Vec<Command> {
            Vec::new()
        }
        fn element_bounds(&self) -> Option<ElementBounds> {
            None
        }
        fn scatter(&self) -> Vec<Scatter> {
            Vec::new()
        }
        fn affordances(&self) -> crate::Affordances {
            crate::Affordances { seats: Vec::new(), controls: Vec::new(), climbs: Vec::new() }
        }
        fn control(&mut self, _inputs: &crate::Inputs, _worker: &PlayerState, _time: f32) -> Vec<Command> {
            Vec::new()
        }
        fn parts(&self) -> Vec<crate::Part> {
            Vec::new()
        }
        fn workings(&self) -> crate::Workings {
            crate::Workings::default()
        }
        fn declares(&self) -> Vec<crate::RelationKind> {
            Vec::new()
        }
        fn opens(&self, _points: &[Point], _size: f32) -> Option<Vec<f32>> {
            None
        }
    }

    impl<T: Area> Played for T {
        fn sample(&self, points: &[Point], size: f32, out: &mut Vec<Answer>) {
            *out = crate::sample_all(self, points, size);
        }
        fn describe(&self) -> Description {
            Area::describe(self)
        }
        fn scene(&self) -> Scene {
            Area::scene(self)
        }
        fn tick(&mut self, dt: f32, now: &Now) -> Vec<Command> {
            Area::tick(self, dt, now)
        }
        fn interact(&mut self, who: &PlayerState, now: &Now) -> Vec<Command> {
            Area::interact(self, who, now)
        }
        fn element_bounds(&self) -> Option<ElementBounds> {
            Area::element_bounds(self)
        }
        fn scatter(&self) -> Vec<Scatter> {
            Area::scatter(self)
        }
        fn affordances(&self) -> crate::Affordances {
            Area::affordances(self)
        }
        fn control(&mut self, inputs: &crate::Inputs, worker: &PlayerState, time: f32) -> Vec<Command> {
            Area::control(self, inputs, worker, time)
        }
        fn parts(&self) -> Vec<crate::Part> {
            Area::parts(self)
        }
        fn workings(&self) -> crate::Workings {
            Area::workings(self)
        }
        fn declares(&self) -> Vec<crate::RelationKind> {
            Area::declares(self)
        }
        fn opens(&self, points: &[Point], size: f32) -> Option<Vec<f32>> {
            crate::opens_all(self, points, size)
        }
    }
}

/// Who is looking: how tall they are, and the finest detail worth giving them.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// The viewer's height, in metres.
    pub size: f32,
    /// The finest detail they see, in metres across: a tenth of their height, about two of the
    /// engine's cells near them (a cell is a twentieth).
    pub finest: f32,
}

impl View {
    pub fn new(size: f32) -> View {
        View { size, finest: size * 0.1 }
    }

    /// How much of a detail `width` metres across this viewer sees: none at `finest` or below, all
    /// of it from twice that, in between growing. Multiply the detail by it, so it fades in as the
    /// viewer shrinks.
    pub fn sees(&self, width: f32) -> f32 {
        clamp(width / self.finest - 1.0, 0.0, 1.0)
    }

    /// How far apart the corners are that the engine draws this viewer's world through: a
    /// twentieth of them. Far off it asks as the viewer its coarse voxels are for (up to 160 m
    /// tall, voxels of 8 m, `0.12.0`).
    pub fn voxel(&self) -> f32 {
        self.size / 20.0
    }

    /// A radius `r`, or more, so what is that thick is drawn for this viewer: never thinner than
    /// three quarters of a voxel, so a corner of every layer of voxels falls inside it, wherever it
    /// stands. A trunk far off is drawn a voxel thick, not lost between the corners and its crown
    /// drawn floating (the law `nothing floats far off`). Near (a person's voxels are 8.5 cm) it
    /// changes nothing thicker than 6 cm.
    pub fn drawn_at_least(&self, r: f32) -> f32 {
        max(r, 0.75 * self.voxel())
    }
}

// Points as vectors.

/// A point, or a vector, from its three coordinates.
pub const fn point(x: f32, y: f32, z: f32) -> Point {
    Point { x, y, z }
}

impl Point {
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }

    pub fn dot(self, o: Point) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Point) -> Point {
        point(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }

    /// Each coordinate made positive.
    pub fn abs(self) -> Point {
        point(abs(self.x), abs(self.y), abs(self.z))
    }

    /// Each coordinate's larger with `o`'s.
    pub fn max(self, o: Point) -> Point {
        point(max(self.x, o.x), max(self.y, o.y), max(self.z, o.z))
    }

    pub fn min(self, o: Point) -> Point {
        point(min(self.x, o.x), min(self.y, o.y), min(self.z, o.z))
    }

    /// The largest coordinate.
    pub fn largest(self) -> f32 {
        max(self.x, max(self.y, self.z))
    }

    /// How far it is across the ground, ignoring height.
    pub fn flat_length(self) -> f32 {
        (self.x * self.x + self.z * self.z).sqrt()
    }

    /// Turned about the vertical by `angle` radians, counter-clockwise seen from above.
    pub fn turned(self, angle: f32) -> Point {
        let (s, c) = (sin(angle), cos(angle));
        point(c * self.x + s * self.z, self.y, c * self.z - s * self.x)
    }

    /// Each coordinate scaled by `o`'s.
    pub fn scaled(self, o: Point) -> Point {
        point(self.x * o.x, self.y * o.y, self.z * o.z)
    }
}

impl Add for Point {
    type Output = Point;
    fn add(self, o: Point) -> Point {
        point(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for Point {
    type Output = Point;
    fn sub(self, o: Point) -> Point {
        point(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f32> for Point {
    type Output = Point;
    fn mul(self, k: f32) -> Point {
        point(self.x * k, self.y * k, self.z * k)
    }
}

impl Div<f32> for Point {
    type Output = Point;
    fn div(self, k: f32) -> Point {
        point(self.x / k, self.y / k, self.z / k)
    }
}

impl Neg for Point {
    type Output = Point;
    fn neg(self) -> Point {
        point(-self.x, -self.y, -self.z)
    }
}

impl PartialEq for Point {
    fn eq(&self, o: &Point) -> bool {
        self.x == o.x && self.y == o.y && self.z == o.z
    }
}

// Numbers, the same on every machine.

/// The smaller of two, the same everywhere (the standard `f32::min` may differ on the sign of a
/// zero from one machine to the next).
pub fn min(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

pub fn max(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

pub fn abs(a: f32) -> f32 {
    if a < 0.0 { -a } else { a }
}

pub fn clamp(a: f32, lo: f32, hi: f32) -> f32 {
    min(max(a, lo), hi)
}

/// From `a` to `b` as `t` goes from 0 to 1.
pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `t` from 0 to 1, eased in and out; 0 below, 1 above.
pub fn ease(t: f32) -> f32 {
    let t = clamp(t, 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far `x` has gone from `a` to `b`, eased: 0 at `a`, 1 at `b`.
pub fn between(x: f32, a: f32, b: f32) -> f32 {
    if abs(b - a) <= 1e-12 {
        if x < a { 0.0 } else { 1.0 }
    } else {
        ease((x - a) / (b - a))
    }
}

pub const PI: f32 = std::f32::consts::PI;
pub const TAU: f32 = std::f32::consts::TAU;

/// The sine, to within about a ten-millionth, the same everywhere.
pub fn sin(x: f32) -> f32 {
    // Into -pi..pi, then -pi/2..pi/2 by symmetry, then the series to x^11.
    let turns = x * (1.0 / TAU);
    let mut r = (turns - (turns + 0.5).floor()) * TAU;
    if r > PI / 2.0 {
        r = PI - r;
    } else if r < -PI / 2.0 {
        r = -PI - r;
    }
    let r2 = r * r;
    r * (1.0 + r2 * (-1.0 / 6.0 + r2 * (1.0 / 120.0 + r2 * (-1.0 / 5040.0 + r2 * (1.0 / 362_880.0 + r2 * (-1.0 / 39_916_800.0))))))
}

pub fn cos(x: f32) -> f32 {
    sin(x + PI / 2.0)
}

/// The angle of `(x, y)` from the x axis, in radians from -pi to pi, to within about a
/// hundred-thousandth, the same everywhere.
pub fn atan2(y: f32, x: f32) -> f32 {
    let (ax, ay) = (abs(x), abs(y));
    if ax == 0.0 && ay == 0.0 {
        return 0.0;
    }
    let z = min(ax, ay) / max(ax, ay);
    let z2 = z * z;
    let mut a = z * (0.999_866 + z2 * (-0.330_299_5 + z2 * (0.180_141 + z2 * (-0.085_133 + z2 * 0.020_835_1))));
    if ay > ax {
        a = PI / 2.0 - a;
    }
    if x < 0.0 {
        a = PI - a;
    }
    if y < 0.0 { -a } else { a }
}

// Distances to shapes, each about the origin: move the point, not the shape (`at - centre`).

/// A ball of radius `r`.
pub fn sphere(p: Point, r: f32) -> f32 {
    p.length() - r
}

/// A box reaching `half` from its middle along each axis.
pub fn cuboid(p: Point, half: Point) -> f32 {
    let q = p.abs() - half;
    q.max(point(0.0, 0.0, 0.0)).length() + min(q.largest(), 0.0)
}

/// A box with its edges rounded by `r`, within the same `half`.
pub fn rounded_cuboid(p: Point, half: Point, r: f32) -> f32 {
    cuboid(p, half - point(r, r, r)) - r
}

/// An upright cylinder of radius `r`, reaching `half_height` above and below its middle.
pub fn cylinder(p: Point, r: f32, half_height: f32) -> f32 {
    let (qx, qy) = (p.flat_length() - r, abs(p.y) - half_height);
    (max(qx, 0.0) * max(qx, 0.0) + max(qy, 0.0) * max(qy, 0.0)).sqrt() + min(max(qx, qy), 0.0)
}

/// A rod of radius `r` from `a` to `b`, rounded at its ends.
pub fn capsule(p: Point, a: Point, b: Point, r: f32) -> f32 {
    let (pa, ba) = (p - a, b - a);
    let h = clamp(pa.dot(ba) / ba.dot(ba), 0.0, 1.0);
    (pa - ba * h).length() - r
}

/// A flat ring lying on the ground: `big` from its middle to the middle of its rod, `small` the
/// rod's radius.
pub fn torus(p: Point, big: f32, small: f32) -> f32 {
    let q = p.flat_length() - big;
    (q * q + p.y * p.y).sqrt() - small
}

// Distances summed. Each keeps distances never too long, given distances that are not.

/// Both shapes.
pub fn union(a: f32, b: f32) -> f32 {
    min(a, b)
}

/// Both shapes, blended where they meet over about `k` metres.
pub fn smooth_union(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return min(a, b);
    }
    let h = max(k - abs(a - b), 0.0) / k;
    min(a, b) - h * h * k * 0.25
}

/// `a` with `b` cut out of it.
pub fn cut(a: f32, b: f32) -> f32 {
    max(a, -b)
}

/// `a` with `b` cut out of it, the cut's edge rounded over about `k` metres.
pub fn smooth_cut(a: f32, b: f32, k: f32) -> f32 {
    -smooth_union(-a, b, k)
}

/// Only where both are.
pub fn intersect(a: f32, b: f32) -> f32 {
    max(a, b)
}

/// The shape grown by `r` all round: its edges rounded.
pub fn round(d: f32, r: f32) -> f32 {
    d - r
}

/// A shell `thickness` thick about the shape's surface.
pub fn shell(d: f32, thickness: f32) -> f32 {
    abs(d) - thickness * 0.5
}

// Answers summed: as the distances, each keeping the material of the surface that is nearest.

impl Answer {
    /// What is at a point, with no water near (`water` a long way off).
    pub fn new(distance: f32, material: Material) -> Answer {
        Answer { distance, material, water: DRY }
    }

    /// Both: the nearer surface's material.
    pub fn or(self, o: Answer) -> Answer {
        let water = min(self.water, o.water);
        let a = if o.distance < self.distance { o } else { self };
        Answer { water, ..a }
    }

    /// Both, blended where they meet over about `k` metres: the nearer surface's material.
    pub fn smooth_or(self, o: Answer, k: f32) -> Answer {
        let material = if o.distance < self.distance { o.material } else { self.material };
        Answer { distance: smooth_union(self.distance, o.distance, k), material, water: min(self.water, o.water) }
    }

    /// With water standing in it and over it (`0.12.0`): `water` the water's own shape, as if nothing
    /// were cut out of it (below its level, within its reach, on into the ground under it and about
    /// it: its reach a voxel or more past its shore).
    /// Where this is, it stays (the water is cut out of it); where it is not, the water is. Inside,
    /// what is met is told apart from what is drawn: `distance` is to the bed under the water,
    /// `water` to its top, so a brook's top is drawn at its level in voxels coarser than it is deep.
    /// Add water last, after every solid it stands about (a bank, a stone, a pier, a lily pad),
    /// or a solid added after it is cut out of the water only where it is nearer than the water's
    /// own top.
    pub fn with_water(self, water: f32) -> Answer {
        self.or(Answer { distance: cut(water, self.distance), material: Material::Water, water })
    }

    /// With a shape `d` cut out of it: what is left keeps its own material, inside the cut too. Its
    /// water is cut too: what is cut out is open, not drawn full.
    pub fn cut(self, d: f32) -> Answer {
        Answer { distance: cut(self.distance, d), material: self.material, water: cut(self.water, d) }
    }

    pub fn smooth_cut(self, d: f32, k: f32) -> Answer {
        Answer { distance: smooth_cut(self.distance, d, k), material: self.material, water: smooth_cut(self.water, d, k) }
    }

    /// Only where `d` is too.
    pub fn within(self, d: f32) -> Answer {
        Answer { distance: intersect(self.distance, d), material: self.material, water: intersect(self.water, d) }
    }

    /// Grown by `r`, or worn away by a negative `r`: rough stone is a cuboid grown by its detail.
    pub fn grown(self, r: f32) -> Answer {
        Answer { distance: self.distance - r, ..self }
    }
}

/// How far water is where none is near (`Answer::water`): a long way.
pub const DRY: f32 = 1.0e9;

/// Chooses a material by `depth` (metres inside the local surface; `<= 0.0` on or outside it)
/// through ordered `(material, thickness)` layers from outside in (`WORLD_PLAN.md`, phase H).
///
/// The last layer is the core material and is returned for any deeper point, regardless of its
/// thickness (`0.0` is idiomatic for the core). Returns `Material::Stone` if `layers` is empty.
/// Uses deterministic SDK arithmetic only.
pub fn strata(depth: f32, layers: &[(Material, f32)]) -> Material {
    if layers.is_empty() {
        return Material::Stone;
    }
    let d = max(depth, 0.0);
    let mut acc = 0.0;
    for &(mat, thickness) in &layers[..layers.len() - 1] {
        acc += max(thickness, 0.0);
        if d < acc {
            return mat;
        }
    }
    layers[layers.len() - 1].0
}

// Noise.

/// A number for each whole point and seed, the same everywhere.
pub fn hash(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut h = seed ^ (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h
}

fn corner(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    (hash(x, y, z, seed) >> 8) as f32 * (2.0 / 16_777_216.0) - 1.0
}

/// Smooth noise from -1 to 1, changing about once a metre: a value at each whole point, eased
/// between. Scale the point to change its size: `noise(p / 4.0, seed)` changes every 4 m.
pub fn noise(p: Point, seed: u32) -> f32 {
    let (fx, fy, fz) = (p.x.floor(), p.y.floor(), p.z.floor());
    let (ix, iy, iz) = (fx as i32, fy as i32, fz as i32);
    let (tx, ty, tz) = (ease(p.x - fx), ease(p.y - fy), ease(p.z - fz));
    let v = |dx: i32, dy: i32, dz: i32| corner(ix.wrapping_add(dx), iy.wrapping_add(dy), iz.wrapping_add(dz), seed);
    let x00 = mix(v(0, 0, 0), v(1, 0, 0), tx);
    let x10 = mix(v(0, 1, 0), v(1, 1, 0), tx);
    let x01 = mix(v(0, 0, 1), v(1, 0, 1), tx);
    let x11 = mix(v(0, 1, 1), v(1, 1, 1), tx);
    mix(mix(x00, x10, ty), mix(x01, x11, ty), tz)
}

/// Roughness from `widest` metres across down to the finest the viewer sees, each octave half as
/// wide as the one before and `steep` times as tall as it is wide (0.05 for worn stone, 0.1 for
/// rough ground), the finest faded in as the viewer shrinks. Add it to a distance to roughen a
/// surface. Its steepness adds up over the octaves the viewer sees, and with it how much shorter
/// the distance must be made to stay never too long: keep `steep` small.
pub fn detail(p: Point, view: &View, widest: f32, steep: f32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut wide = widest;
    let mut octave = 0;
    while wide > view.finest && octave < 16 {
        sum += view.sees(wide) * steep * wide * noise(p / wide, seed.wrapping_add(octave));
        wide *= 0.5;
        octave += 1;
    }
    sum
}

/// Things scattered over the ground, one in each square `spacing` metres wide: the distance to the
/// nearest. `thing(q, seeds)` is the distance to one thing from `q`, which is relative to its own
/// place (a random spot near its square's middle, at y = 0); `seeds` are its own, to choose its
/// size and kind. A thing must reach no further than `spacing` from its place.
pub fn scatter(p: Point, spacing: f32, seed: u32, thing: impl Fn(Point, &mut Seeds) -> f32) -> f32 {
    let (cx, cz) = ((p.x / spacing).floor() as i32, (p.z / spacing).floor() as i32);
    let mut best = f32::MAX;
    for dz in -1..=1 {
        for dx in -1..=1 {
            let (i, j) = (cx.wrapping_add(dx), cz.wrapping_add(dz));
            let mut seeds = Seeds::of(seed as u64, hash(i, 0, j, seed) as usize);
            let place = point((i as f32 + seeds.next(0.2, 0.8)) * spacing, 0.0, (j as f32 + seeds.next(0.2, 0.8)) * spacing);
            best = min(best, thing(p - place, &mut seeds));
        }
    }
    best
}

/// A little generator of numbers, the same for the same seed and number (Plateau's own).
#[derive(Clone, Debug)]
pub struct Seeds(u64);

impl Seeds {
    pub fn of(seed: u64, k: usize) -> Seeds {
        // splitmix64: every seed and number gives a number of its own, the same on every machine.
        let mut z = seed ^ (k as u64).wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        Seeds((z ^ (z >> 31)) | 1)
    }

    /// A number from `lo` to `hi`.
    pub fn next(&mut self, lo: f32, hi: f32) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        lo + (hi - lo) * (self.0 % 10_000) as f32 / 10_000.0
    }

    /// A whole number below `n` (0 when `n == 0`).
    pub fn below(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as u32
    }
}

// What an area says of itself.

impl Place {
    pub fn new(name: &str, size: Size, at: Point) -> Place {
        Place { name: name.into(), size, at }
    }
}

/// Linearly interpolates a border height table (one height per metre along `0..=64`) at
/// coordinate `s`, clamped to `[0, WIDTH]`, using deterministic IEEE-754 arithmetic.
pub fn edge_height(ground: &[f32], s: f32) -> f32 {
    if ground.is_empty() {
        return 0.0;
    }
    let last = (ground.len() - 1) as f32;
    let u = clamp(s, 0.0, last);
    let i = u.floor() as usize;
    if i + 1 >= ground.len() {
        return ground[ground.len() - 1];
    }
    mix(ground[i], ground[i + 1], u - i as f32)
}

impl Edge {
    /// The ground along an edge, `height(s)` at each metre `s` from its first corner to the next;
    /// no water crossing it.
    pub fn along(height: impl Fn(f32) -> f32) -> Edge {
        Edge { ground: (0..=WIDTH as u32).map(|s| height(s as f32)).collect(), water: None }
    }

    /// The ground along an edge with an optional water level crossing it.
    pub fn along_with_water(height: impl Fn(f32) -> f32, water: Option<f32>) -> Edge {
        Edge { ground: (0..=WIDTH as u32).map(|s| height(s as f32)).collect(), water }
    }

    /// The ground's height at coordinate `s` (`0..=64` m) along this edge, linearly interpolated.
    pub fn height_at(&self, s: f32) -> f32 {
        edge_height(&self.ground, s)
    }
}

impl Borders {
    /// The four edges of ground whose height at `(x, z)` is `height(x, z)`.
    pub fn of_ground(height: impl Fn(f32, f32) -> f32) -> Borders {
        Borders {
            north: Edge::along(|s| height(s, 0.0)),
            east: Edge::along(|s| height(WIDTH, s)),
            south: Edge::along(|s| height(s, WIDTH)),
            west: Edge::along(|s| height(0.0, s)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_and_edge_helpers_handle_degenerate_inputs() {
        // Inputs::button must not shift-overflow for k >= 32.
        let inp = Inputs { control: 0, axes: Vec::new(), buttons: 0xFFFF_FFFF };
        assert!(inp.button(0));
        assert!(inp.button(31));
        assert!(!inp.button(32));
        assert!(!inp.button(99));

        // between(x, a, b) with equal endpoints returns finite 0.0/1.0 without NaN.
        assert_eq!(between(4.0, 5.0, 5.0), 0.0);
        assert_eq!(between(5.0, 5.0, 5.0), 1.0);
        assert_eq!(between(6.0, 5.0, 5.0), 1.0);
        assert!((between(5.0, 0.0, 10.0) - 0.5).abs() < 1e-6);

        // smooth_union with k <= 0 degrades cleanly to sharp min (never NaN).
        assert_eq!(smooth_union(2.0, 5.0, 0.0), 2.0);
        assert_eq!(smooth_union(2.0, 5.0, -1.0), 2.0);
        assert!(smooth_union(2.0, 2.0, 0.5) < 2.0);

        // Seeds::below(0) returns 0 without dividing by zero.
        let mut s = Seeds::of(42, 0);
        assert_eq!(s.below(0), 0);
        assert!(s.below(10) < 10);

        // edge_height handles empty slices and clamping cleanly.
        assert_eq!(edge_height(&[], 10.0), 0.0);
        let b = Borders::of_ground(|x, z| x * 0.1 + z * 0.2);
        assert!((b.north.height_at(10.0) - 1.0).abs() < 1e-5);
        assert!((b.east.height_at(10.0) - (WIDTH * 0.1 + 2.0)).abs() < 1e-5);
        assert!((b.south.height_at(-5.0) - (WIDTH * 0.2)).abs() < 1e-5);
        assert!((b.west.height_at(100.0) - (WIDTH * 0.2)).abs() < 1e-5);
    }
}
