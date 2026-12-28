//! A player's body (POC_PLAN.md, step 2): a capsule as tall as the player's size, colliding with
//! the area's distances asked at that size, walking, jumping and sitting, growing and shrinking.
//! The engine's physics by size, which no area writes:
//!
//! - **Everything in proportion.** A body's width, its step, its jump and its pace are fractions of
//!   its height, and gravity is scaled with it, so each size moves through its own world as a
//!   person moves through ours: the tiny take a minute to cross a paving stone.
//! - **The tiny stand on water**: surface tension holds up whoever is smaller than `FLOATS_BELOW`.
//!   Anyone else wades through it to the floor, found where the area's answers turn from water to
//!   a solid (an answer in water says how far the water's surface is, not the floor's).
//! - **Heavier bodies sink into soft ground**: weight grows with the cube of size and what holds it
//!   up with the square, so the larger the body, the deeper it stands in mud, sand and soil
//!   (`sinks`).
//!
//! The feet are held up by the ground found under them (five rays down, from a step above the feet
//! to a little below), so a body climbs anything lower than its step and follows the ground down
//! slopes; above the step, spheres along its axis are pushed out of whatever they touch. Positions
//! are in 64-bit floats, the area asked in 32.
//!
//! **A distance is not a contact.** An area's distances may be shorter than the true ones, and are
//! wherever it cuts a shape out of another: in the garden's gate, the wall says the nearest surface
//! is the gate's own outline, 15 cm off in open air. So the body never takes a short distance for
//! a touch: it looks for the surface itself, with rays stepped as far as each distance allows,
//! which stop only where a surface really is.

use crate::character::{BodyShape, CharacterSpec};
use crate::{Answer, LARGEST, Material, Region, Result, SMALLEST, chunk, math};
use crate::math::Exact;

/// A body's proportions, as fractions of its height: its radius, its eye standing and seated
/// (above the seat), the highest step it climbs without jumping, how high it jumps, its pace
/// walking and running (heights a second), and how fast it falls at most.
pub const RADIUS: f32 = 0.15;
pub const EYE: f32 = 0.93;
pub const SEATED_EYE: f32 = 0.5;
pub const STEP: f32 = 0.25;
pub const JUMP: f32 = 0.35;
pub const WALK: f32 = 0.8;
pub const RUN: f32 = 2.4;
pub const FASTEST_FALL: f32 = 20.0;
/// Gravity for a person (1.7 m), in metres a second a second; scaled with height for other sizes.
pub const GRAVITY: f32 = 9.81;
const PERSON: f32 = 1.7;
/// How long growing or shrinking takes, in seconds.
pub const CHANGE_SECONDS: f32 = 1.0;
/// Water holds up whoever is shorter than this, in metres.
pub const FLOATS_BELOW: f32 = 0.05;
/// What a seat is, as fractions of the body's height: its top from this high above the feet...
pub const SEAT_LOWEST: f32 = 0.15;
/// ...to this high, within this far across the ground.
pub const SEAT_HIGHEST: f32 = 0.45;
pub const SEAT_REACH: f32 = 0.45;

/// Maximum foot sink into a material, as a fraction of body height, at high ground pressure.
pub fn give(m: Material) -> f32 {
    match m {
        Material::Mud => 0.06,
        Material::Sand => 0.03,
        Material::Soil | Material::Moss => 0.02,
        Material::Grass => 0.015,
        Material::Stone | Material::Wood | Material::Leaf | Material::Water | Material::Cloud | Material::Mist => 0.0,
    }
}

/// How far a body `size` tall sinks into a material, in metres: nothing for the tiny, a little for
/// a person, growing with ground pressure as size increases.
pub fn sinks(m: Material, size: f32) -> f32 {
    give(m) * size * (math::log10(size / 0.17) * 0.5).clamp(0.0, 1.0)
}

/// What the player asks of the body this moment: to go forward and to the right (each -1 to 1),
/// to run, to jump.
#[derive(Clone, Copy, Debug, Default)]
pub struct Intent {
    pub forward: f32,
    pub right: f32,
    pub run: bool,
    pub jump: bool,
}

/// A size being changed: from and to (metres), and how much of it is done (0 to 1).
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Change {
    pub from: f32,
    pub to: f32,
    pub done: f32,
    /// The size it goes back to if the room it grows into is taken meanwhile: the last it had whole.
    pub back: f32,
    /// How it is still to be carried to where it has room when it is grown.
    pub way: Way,
}

/// The way a body is carried to where it has room, in metres: up, across the ground (x, z), then
/// down. All nought: it stays where it stands.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Way {
    pub up: f64,
    pub across: [f64; 2],
    pub down: f64,
}

impl Way {
    /// Where it leads from `at`.
    pub fn from(&self, at: [f64; 3]) -> [f64; 3] {
        [at[0] + self.across[0], at[1] + self.up - self.down, at[2] + self.across[1]]
    }

    fn length(&self) -> f64 {
        self.up + self.level() + self.down
    }

    fn level(&self) -> f64 {
        (self.across[0] * self.across[0] + self.across[1] * self.across[1]).sqrt()
    }

    /// Goes `share` (0 to 1) of what is left of it: how far that leads.
    fn go(&mut self, share: f64) -> [f64; 3] {
        let before = self.from([0.0; 3]);
        let mut left = share * self.length();
        let up = left.least(self.up);
        self.up -= up;
        left -= up;
        let level = self.level();
        if level > 0.0 && left > 0.0 {
            let part = (left / level).least(1.0);
            self.across = self.across.map(|c| c * (1.0 - part));
            left -= part * level;
        }
        self.down -= left.most(0.0).least(self.down);
        let after = self.from([0.0; 3]);
        [0, 1, 2].map(|a| before[a] - after[a])
    }
}

/// How far aside a growing body looks for room, in radii of the body it is to be, nearest first.
const ASIDE: [f64; 5] = [0.5, 1.0, 1.5, 2.0, 3.0];
/// A body is taken where nothing is within this much of its radius (as `reach::ROOM`): more than it is
/// left with (`Body::room`), so what it then touches does not push it into something else.
const FITS: f64 = 0.9;
/// A growing body that ends this much of its height higher, or less, climbs that by itself.
const CLIMBS: f64 = 0.1;

/// Sitting: where (the seat's top), and where the body stood before, to stand up again.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Seat {
    pub at: [f64; 3],
    pub stood: [f64; 3],
    /// An element's seat (its id, and which of its seats; phase M), whose sitter the world keeps
    /// (`seated_in`): only `Leave` gets up from it. `None`: the ground, a rock, a ledge.
    pub element: Option<(u32, u32)>,
    /// Which way a seat makes the one in it face (a body's yaw), if it says.
    pub facing: Option<f32>,
}

/// Physical profile supplied by an active player-made character (`WORLD_PLAN.md`, phase L).
/// When `Body::profile` is `None`, all methods use the legacy size-proportional constants so
/// bodies without a character remain bit-for-bit identical to earlier versions.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BodyProfile {
    pub name: String,
    pub shape: BodyShape,
    pub radius: f32,
    pub eye_ratio: f32,
    pub mass_kg: f32,
    pub walk: f32,
    pub run: f32,
    pub swim: f32,
    pub jump: f32,
    pub strength_kg: f32,
    pub reach: f32,
    pub grip: f32,
    pub climb: f32,
    pub shove: f32,
}

impl BodyProfile {
    pub fn for_size(size: f32) -> BodyProfile {
        let caps = crate::character::Capabilities::standard(size);
        let r = RADIUS * size;
        BodyProfile {
            name: String::new(),
            shape: BodyShape::Capsule(r),
            radius: r,
            eye_ratio: EYE,
            mass_kg: crate::physics::player_mass_kg(size),
            walk: caps.walk,
            run: caps.run,
            swim: caps.swim,
            jump: caps.jump,
            strength_kg: caps.strength,
            reach: caps.reach,
            grip: caps.grip,
            climb: 0.0,
            shove: 0.0,
        }
    }

    pub fn from_spec(spec: &CharacterSpec) -> BodyProfile {
        BodyProfile {
            name: spec.body.name.clone(),
            shape: spec.body.shape.clone(),
            radius: spec.body.shape.radius(),
            eye_ratio: spec.body.eye,
            mass_kg: spec.body.mass,
            walk: spec.capabilities.walk,
            run: spec.capabilities.run,
            swim: spec.capabilities.swim,
            jump: spec.effective_jump(),
            strength_kg: spec.capabilities.strength,
            reach: spec.capabilities.reach,
            grip: spec.capabilities.grip,
            climb: spec.effective_climb(),
            shove: spec.effective_shove(),
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Body {
    /// The bottom of the body, in the area's metres.
    pub feet: [f64; 3],
    pub velocity: [f32; 3],
    /// Its height, in metres.
    pub size: f32,
    /// Which way it faces, in radians about the vertical: 0 is north (-z), and it turns
    /// counter-clockwise seen from above (west is a quarter turn).
    pub yaw: f32,
    /// What it stands on, if anything.
    pub on: Option<Material>,
    pub seat: Option<Seat>,
    pub change: Option<Change>,
    /// The last change of size stopped for want of room.
    pub blocked: bool,
    /// Optional character profile overriding default size-proportional capabilities.
    pub profile: Option<BodyProfile>,
}

/// What a ray found.
#[derive(Clone, Copy, Debug)]
enum Hit {
    /// A surface this far along it, of this material.
    At(f64, Material),
    /// It started inside a solid.
    Inside(Material),
    Miss,
}

/// A ray: from a point, along a direction of length one, at most so far.
#[derive(Clone, Copy, Debug)]
struct Ray {
    from: [f64; 3],
    along: [f64; 3],
    length: f64,
}

impl Ray {
    fn at(&self, t: f64) -> [f32; 3] {
        [0, 1, 2].map(|a| (self.from[a] + self.along[a] * t) as f32)
    }
}

/// The 26 ways out of a cube's middle, to its faces, edges and corners: where a sphere looks for
/// what it touches.
fn around() -> [[f64; 3]; 26] {
    let mut ways = [[0.0; 3]; 26];
    let mut k = 0;
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                if (x, y, z) != (0, 0, 0) {
                    let l = ((x * x + y * y + z * z) as f64).sqrt();
                    ways[k] = [x as f64 / l, y as f64 / l, z as f64 / l];
                    k += 1;
                }
            }
        }
    }
    ways
}

/// A surface a sphere touches: how far from its middle, and the way out of it (of length one).
type Touch = (f64, [f64; 3], Material);

const DOWN: [f64; 3] = [0.0, -1.0, 0.0];
const UP: [f64; 3] = [0.0, 1.0, 0.0];

impl Body {
    /// A body `size` tall standing on the ground under `from`, dropped from there.
    pub fn standing(area: &mut dyn Region, from: [f64; 3], size: f32) -> Result<Body> {
        let mut body = Body { feet: from, ..Body::of_size(size.clamp(SMALLEST, LARGEST)) };
        if let Hit::At(t, m) = body.cast(area, &[Ray { from, along: DOWN, length: 200.0 }])?[0] {
            body.feet[1] = from[1] - t - sinks(m, size) as f64;
            body.on = Some(m);
        }
        Ok(body)
    }

    /// A body `size` tall, nowhere yet: for asking what it touches (`reach`).
    pub fn of_size(size: f32) -> Body {
        Body { feet: [0.0; 3], velocity: [0.0; 3], size, yaw: 0.0, on: None, seat: None, change: None, blocked: false, profile: None }
    }

    /// Applies an already-capped character spec to this body, setting height and profile.
    pub fn apply_character(&mut self, spec: &CharacterSpec) {
        self.size = spec.body.height.clamp(SMALLEST, LARGEST);
        self.change = None;
        self.blocked = false;
        self.profile = Some(BodyProfile::from_spec(spec));
    }

    /// Restores the body to plain size-proportional defaults with no character module active.
    pub fn reset_to_size(&mut self, size: f32) {
        self.size = size.clamp(SMALLEST, LARGEST);
        self.change = None;
        self.blocked = false;
        self.profile = None;
    }

    pub fn radius(&self) -> f32 {
        match &self.profile {
            Some(p) => p.radius,
            None => RADIUS * self.size,
        }
    }

    pub fn walk_speed(&self) -> f32 {
        match &self.profile {
            Some(p) => p.walk,
            None => WALK * self.size,
        }
    }

    pub fn run_speed(&self) -> f32 {
        match &self.profile {
            Some(p) => p.run,
            None => RUN * self.size,
        }
    }

    pub fn swim_speed(&self) -> f32 {
        match &self.profile {
            Some(p) => p.swim,
            None => 0.6 * self.size,
        }
    }

    pub fn jump_height(&self) -> f32 {
        match &self.profile {
            Some(p) => p.jump,
            None => JUMP * self.size,
        }
    }

    pub fn mass_kg(&self) -> f32 {
        match &self.profile {
            Some(p) => p.mass_kg,
            None => crate::physics::player_mass_kg(self.size),
        }
    }

    pub fn strength_kg(&self) -> f32 {
        match &self.profile {
            Some(p) => p.strength_kg,
            None => crate::cut::max_carry_mass_kg(self.size),
        }
    }

    pub fn reach_distance(&self) -> f32 {
        match &self.profile {
            Some(p) => p.reach,
            None => 3.0 * self.size,
        }
    }

    pub fn climb_grip(&self) -> f32 {
        match &self.profile {
            Some(p) => p.climb.most(p.grip),
            None => 0.0,
        }
    }

    pub fn shove_impulse(&self) -> f32 {
        match &self.profile {
            Some(p) => p.shove,
            None => 0.0,
        }
    }

    /// Whether it swims: held up on water, or with water above its middle.
    pub fn swimming(&self, area: &mut dyn Region) -> Result<bool> {
        if self.on == Some(Material::Water) {
            return Ok(true);
        }
        if self.seat.is_some() {
            return Ok(false);
        }
        let mut out = Vec::new();
        let middle = [self.feet[0] as f32, self.feet[1] as f32 + 0.55 * self.size, self.feet[2] as f32];
        chunk::sample(area, &[middle], self.size, &mut out)?;
        Ok(out.first().is_some_and(|a| a.material == Material::Water && a.distance < 0.0))
    }

    /// Whether water holds it up.
    pub fn floats(&self) -> bool {
        self.size < FLOATS_BELOW
    }

    /// Where its eyes are.
    pub fn eye(&self) -> [f64; 3] {
        let eye_ratio = match &self.profile {
            Some(p) => p.eye_ratio,
            None => EYE,
        };
        match self.seat {
            Some(seat) => [seat.at[0], seat.at[1] + (SEATED_EYE * self.size) as f64, seat.at[2]],
            None => [self.feet[0], self.feet[1] + (eye_ratio * self.size) as f64, self.feet[2]],
        }
    }

    /// Forward across the ground, as x and z.
    pub fn forward(&self) -> [f32; 2] {
        [-math::sin(self.yaw), -math::cos(self.yaw)]
    }

    /// Starts growing or shrinking to `size`, over `CHANGE_SECONDS`, if a body that size has room
    /// here or a little aside (`room_for`); else nothing changes and it is `blocked`. Whether it
    /// has. A body that is a made character (`profile`) keeps the character's height: it changes
    /// size by becoming another (`World::apply`'s `Become`), which the world checks, caps and logs.
    pub fn grow_to(&mut self, area: &mut dyn Region, size: f32) -> Result<bool> {
        let to = size.clamp(SMALLEST, LARGEST);
        let way = if self.profile.is_some() { None } else { self.room_for(area, &Body::of_size(to))? };
        self.blocked = way.is_none();
        let Some(way) = way else { return Ok(false) };
        // Turned about half way, what it goes back to is still a size it was whole.
        let back = self.change.map_or(self.size, |c| c.from.least(c.to));
        self.change = (to != self.size).then_some(Change { from: self.size, to, done: 0.0, back, way });
        Ok(true)
    }

    /// Where, as near as can be to where this body stands (or would stand up), it has room whole as
    /// `to` (its size and shape; where that is and what it does is not asked), and the way there
    /// free for it as it is now. Straight up out of a hole first, as far as `to` is tall; else a
    /// little aside. `None`: nowhere. A body no larger any way than this one has room where it is.
    ///
    /// The one question for growing and for becoming a character (`World::become_character`): the
    /// sizes on the way are not asked, only what it is to be.
    pub fn room_for(&self, area: &mut dyn Region, to: &Body) -> Result<Option<Way>> {
        let balls = |b: &Body| matches!(&b.profile, Some(BodyProfile { shape: BodyShape::Balls(_), .. }));
        if to.size <= self.size + 1e-4 && to.radius() <= self.radius() + 1e-4 && !balls(to) {
            return Ok(Some(Way::default()));
        }
        let from = self.seat.map_or(self.feet, |s| s.stood);
        let mut now = Body { feet: from, seat: None, ..self.clone() };
        let mut then = Body { yaw: self.yaw, seat: None, on: None, change: None, ..to.clone() };
        let (h, r) = (then.size as f64, then.radius() as f64);
        let step = STEP as f64 * h;
        // In the ground itself (one who sank in a little as another, larger), it starts from on it.
        let raise = STEP as f64 * now.size as f64;
        while now.inside_at(area, &[(STEP + RADIUS) * now.size])? && now.feet[1] - from[1] < CLIMBS * h {
            now.feet[1] += raise;
        }
        let out = now.feet[1] - from[1];
        let out = if out > 0.0 { out + raise } else { 0.0 };
        let start = [from[0], from[1] + out, from[2]];
        // No higher than it may rise as it is: under a roof, nothing over the roof is asked.
        let rises = out + now.free_along(area, start, UP, h)?;
        let mut spots: Vec<(f64, [f64; 2], f64)> = Vec::new();
        for lift in (0..).map(|k| k as f64 * step).take_while(|l| *l <= rises.least(h - step)) {
            spots.push((lift, [0.0; 2], lift));
            for aside in ASIDE {
                for [dx, dz] in [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0], [1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0f64]] {
                    let k = aside * r / (dx * dx + dz * dz).sqrt();
                    // Lifting is nearer than going aside by as much: it comes out where it went in.
                    spots.push((2.0 * aside * r + lift, [dx * k, dz * k], lift));
                }
            }
        }
        spots.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, across, lift) in spots {
            let here = across == [0.0; 2];
            then.feet = [from[0] + across[0], from[1] + lift, from[2] + across[1]];
            let below = if lift > 0.0 { 0.0 } else if here { CLIMBS * h } else { step };
            let y = match then.ground(area, below as f32)? {
                // Every ray began in something.
                Some((y, _)) if y >= then.feet[1] + step => continue,
                Some((y, _)) if here => y.most(from[1]),
                Some((y, m)) => y + sinks(m, then.size) as f64,
                None if here && lift == 0.0 => from[1],
                None => continue,
            };
            if y - from[1] > rises {
                continue;
            }
            then.feet[1] = y;
            if !then.clear_within(area, FITS)? {
                continue;
            }
            let over = y.most(start[1]);
            for clear in [0.0, 0.5 * step] {
                let level = over + if here { 0.0 } else { clear };
                let way = Way { up: level - from[1], across, down: level - y };
                if !now.way_free(area, start, &Way { up: way.up - out, ..way })? {
                    continue;
                }
                // What it climbs by itself as it grows, it is not carried up, and may walk meanwhile.
                if here && y - from[1] <= CLIMBS * h {
                    then.feet[1] = from[1];
                    if then.clear_within(area, FITS)? {
                        return Ok(Some(Way::default()));
                    }
                }
                return Ok(Some(way));
            }
        }
        Ok(None)
    }

    /// Whether this body can be carried along `way` from `from` and meets nothing solid.
    fn way_free(&self, area: &mut dyn Region, from: [f64; 3], way: &Way) -> Result<bool> {
        let over = [from[0], from[1] + way.up, from[2]];
        let beyond = [over[0] + way.across[0], over[1], over[2] + way.across[1]];
        let level = way.level();
        for (at, along, length) in [(from, UP, way.up), (over, [way.across[0] / level.most(1e-9), 0.0, way.across[1] / level.most(1e-9)], level), (beyond, DOWN, way.down)] {
            if length > 0.0 && self.free_along(area, at, along, length)? < length {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// How far, up to `length`, this body standing at `feet` can go `along` before it meets something
    /// solid: rays from the middle of each of its spheres and from most of its radius about it.
    fn free_along(&self, area: &mut dyn Region, feet: [f64; 3], along: [f64; 3], length: f64) -> Result<f64> {
        let mut rays = Vec::new();
        for (m, r) in self.collision_spheres_at(feet) {
            let r = 0.7 * r;
            for [x, y, z] in [[0.0; 3], [r, 0.0, 0.0], [-r, 0.0, 0.0], [0.0, 0.0, r], [0.0, 0.0, -r], [0.0, r, 0.0]] {
                rays.push(Ray { from: [m[0] + x, m[1] + y, m[2] + z], along, length });
            }
        }
        Ok(self.cast(area, &rays)?.into_iter().fold(length, |far, hit| match hit {
            Hit::At(t, _) => far.least(t),
            Hit::Inside(_) => 0.0,
            Hit::Miss => far,
        }))
    }

    /// The body moved on by `dt` seconds, as the player asks.
    pub fn step(&mut self, area: &mut dyn Region, intent: Intent, dt: f32) -> Result<()> {
        if let Some(seat) = self.seat {
            // An element's seat is got up from by `Leave`, which the world keeps.
            if seat.element.is_some() || (intent.forward == 0.0 && intent.right == 0.0 && !intent.jump) {
                self.change = None;
                return Ok(());
            }
            self.feet = seat.stood;
            self.seat = None;
        }
        if self.change_size(area, dt)? {
            return Ok(());
        }
        let [fx, fz] = self.forward();
        let (rx, rz) = (-fz, fx);
        let mut wish = [fx * intent.forward + rx * intent.right, fz * intent.forward + rz * intent.right];
        let len = (wish[0] * wish[0] + wish[1] * wish[1]).sqrt();
        if len > 1.0 {
            wish = wish.map(|w| w / len);
        }
        // A made character in water deep enough to swim (or held up on it) goes at its own swimming
        // pace, walking or running alike. A body with no character goes as it always has.
        let pace = if self.profile.is_some() && self.swimming(area)? {
            self.swim_speed()
        } else if intent.run {
            self.run_speed()
        } else {
            self.walk_speed()
        };
        let wish = wish.map(|w| w * pace);
        if self.on.is_some() {
            (self.velocity[0], self.velocity[2]) = (wish[0], wish[1]);
            if intent.jump {
                self.velocity[1] = (2.0 * self.gravity() * self.jump_height()).sqrt();
                self.on = None;
            }
        } else {
            let k = (3.0 * dt).least(1.0);
            self.velocity[0] += (wish[0] - self.velocity[0]) * k;
            self.velocity[2] += (wish[1] - self.velocity[2]) * k;
        }
        // A hold offered to climb by grips for whoever it is made for, whatever their own grip,
        // but only while they press toward it: it lends no grip to a wall beside it.
        let hold = self.hold_near(area)?;
        let holding = hold.is_some();
        let toward = hold.is_some_and(|[dx, dz]| {
            let (l, w) = ((dx * dx + dz * dz).sqrt(), (wish[0] * wish[0] + wish[1] * wish[1]).sqrt());
            if w <= 0.0 || l > 1e-6 && (wish[0] * dx + wish[1] * dz) < 0.5 * l * w {
                return false;
            }
            // They are drawn to it: a rope is thinner than they can aim, and turned them aside to slide
            // past it (hand test, G32).
            if l > 1e-6 && intent.forward > 0.1 {
                (self.velocity[0], self.velocity[2]) = (dx / l * w, dz / l * w);
            }
            true
        });
        let climb_grip = if toward { 1.0 } else { self.climb_grip() };
        let climb_speed = if climb_grip >= 0.5 && intent.forward > 0.1 {
            self.walk_speed() * climb_grip
        } else {
            0.0
        };
        let speed = self.velocity.iter().map(|v| v * v).sum::<f32>().sqrt() + self.gravity() * dt + climb_speed;
        let substeps = ((speed * dt / (0.3 * self.radius())).ceil() as usize).clamp(1, 32);
        for _ in 0..substeps {
            self.substep(area, dt / substeps as f32, climb_speed, holding)?;
        }
        Ok(())
    }

    /// Whether a hold offered to climb by (`Region::holds`, ISLAND_PLAN.md I2) is in reach: one
    /// made for a body this tall, whose run comes within its reach of the body's axis.
    pub fn holding(&self, area: &mut dyn Region) -> Result<bool> {
        Ok(self.hold_near(area)?.is_some())
    }

    /// The nearest hold in reach, as the way across the ground from the body's axis to it.
    fn hold_near(&self, area: &mut dyn Region) -> Result<Option<[f32; 2]>> {
        if self.seat.is_some() {
            return Ok(None);
        }
        let (h, r) = (self.size, self.radius());
        let [x, y, z] = self.feet.map(|v| v as f32);
        let holds = area.holds([x - r, y, z - r], [x + r, y + h, z + r])?;
        let mut best: Option<(f32, [f32; 2])> = None;
        for k in holds.iter().filter(|k| k.shortest <= h && h <= k.tallest) {
            let gap = segments_gap([x, y, z], [x, y + h, z], k.low, k.high);
            let apart = (gap[0] * gap[0] + gap[1] * gap[1] + gap[2] * gap[2]).sqrt();
            if apart <= k.reach + r && best.is_none_or(|(b, _)| apart < b) {
                best = Some((apart, [-gap[0], -gap[2]]));
            }
        }
        Ok(best.map(|(_, way)| way))
    }

    fn gravity(&self) -> f32 {
        GRAVITY * self.size / PERSON
    }

    fn substep(&mut self, area: &mut dyn Region, dt: f32, climb_speed: f32, holding: bool) -> Result<()> {
        let h = self.size;
        let was_on = self.on.is_some();
        if !was_on {
            // Holding on, it slides down no faster than it walks.
            let fastest = if holding { self.walk_speed() } else { FASTEST_FALL * h };
            self.velocity[1] = (self.velocity[1] - self.gravity() * dt).most(-fastest);
        }
        for a in 0..3 {
            self.feet[a] += (self.velocity[a] * dt) as f64;
        }
        let wall_mat = self.resolve(area)?;
        if climb_speed > 0.0
            && let Some(mat) = wall_mat
        {
            // Character with climbing grip pressed forward into a vertical surface climbs it.
            self.feet[1] += (climb_speed * dt) as f64;
            self.velocity[1] = 0.0;
            let wall_after = self.resolve(area)?;
            self.on = Some(wall_after.unwrap_or(mat));
            return Ok(());
        }
        let snap = if was_on && self.velocity[1] <= 0.0 { 0.1 * h } else { 0.0 };
        match self.ground(area, snap)? {
            Some((y, m)) if self.velocity[1] <= 0.0 || y > self.feet[1] => {
                self.feet[1] = y;
                self.velocity[1] = 0.0;
                self.on = Some(m);
            }
            _ => self.on = None,
        }
        Ok(())
    }

    /// The middles of the spheres along the body's axis above its step, standing at `feet` (capsule path).
    pub(crate) fn spheres_at(&self, feet: [f64; 3]) -> [[f64; 3]; 4] {
        let h = self.size;
        let r = self.radius().least((1.0 - STEP) * 0.5 * h);
        let (low, high) = (STEP * h + r, h - r);
        [0.0, 1.0, 2.0, 3.0].map(|k| [feet[0], feet[1] + (low + (high - low) * k / 3.0) as f64, feet[2]])
    }

    /// Collision spheres `(center, radius)` for the body at `feet` and `self.yaw`, honoring
    /// `BodyShape::Balls` (e.g. quadrupeds) while keeping every sphere clear of the step zone.
    fn collision_spheres_at(&self, feet: [f64; 3]) -> Vec<([f64; 3], f64)> {
        let h = self.size;
        let max_r = (1.0 - STEP) * 0.5 * h;
        if let Some(profile) = &self.profile
            && let BodyShape::Balls(balls) = &profile.shape
        {
            let (s, c) = (math::sin(self.yaw), math::cos(self.yaw));
            return balls
                .iter()
                .map(|b| {
                    let eff_r = b.radius.least(max_r).most(1e-4);
                    let lo = STEP * h + eff_r;
                    let hi = (h - eff_r).most(lo);
                    let wx = b.center[0] * c + b.center[2] * s;
                    let wz = -b.center[0] * s + b.center[2] * c;
                    let wy = b.center[1].clamp(lo, hi);
                    ([feet[0] + wx as f64, feet[1] + wy as f64, feet[2] + wz as f64], eff_r as f64)
                })
                .collect();
        }
        let r = self.radius().least(max_r) as f64;
        self.spheres_at(feet).into_iter().map(|m| (m, r)).collect()
    }

    /// The distance to a solid an answer says, for this body: none for water it does not float on,
    /// nor for cloud (phase N), which holds up no one.
    fn solid(&self, a: &Answer) -> Option<f32> {
        (a.material.is_solid() || (a.material == Material::Water && self.floats())).then_some(a.distance)
    }

    /// For each of `middles`, how far the nearest surface within `reach` is and which way, if one
    /// is: rays out in 26 directions, each from as far as the middle's distance says is clear.
    pub(crate) fn touching(&self, area: &mut dyn Region, middles: &[[f64; 3]], reach: f64) -> Result<Vec<Option<Touch>>> {
        let spheres: Vec<([f64; 3], f64)> = middles.iter().map(|&m| (m, reach)).collect();
        self.touching_spheres(area, &spheres, 1.0)
    }

    /// Generalized `touching` with per-sphere radii scaled by `reach_scale` (all rays cast in one batch).
    fn touching_spheres(&self, area: &mut dyn Region, spheres: &[([f64; 3], f64)], reach_scale: f64) -> Result<Vec<Option<Touch>>> {
        let mut out = Vec::new();
        let points: Vec<[f32; 3]> = spheres.iter().map(|(p, _)| p.map(|c| c as f32)).collect();
        chunk::sample(area, &points, self.size, &mut out)?;
        let clear: Vec<Option<f64>> = out.iter().map(|a| self.solid(a).map(|d| d as f64)).collect();
        let ways = around();
        let mut rays = Vec::new();
        let mut whose = Vec::new();
        for (k, &(m, r)) in spheres.iter().enumerate() {
            let reach = r * reach_scale;
            let start = clear[k].unwrap_or(0.0).most(0.0);
            if start >= reach {
                continue;
            }
            for w in &ways {
                rays.push(Ray { from: [0, 1, 2].map(|a| m[a] + w[a] * start), along: *w, length: reach - start });
                whose.push((k, start, reach));
            }
        }
        let hits = self.cast(area, &rays)?;
        let mut found: Vec<Option<Touch>> = vec![None; spheres.len()];
        let mut weights = vec![([0.0f64; 3], 0.0f64); spheres.len()];
        for ((ray, &(k, start, reach)), hit) in rays.iter().zip(&whose).zip(&hits) {
            let (t, mat) = match *hit {
                Hit::At(t, m) => (start + t, m),
                Hit::Inside(m) => (start, m),
                Hit::Miss => continue,
            };
            // The way out of it: away from the directions it was met in, the nearest most.
            let w = reach - t;
            for a in 0..3 {
                weights[k].0[a] -= ray.along[a] * w;
            }
            weights[k].1 = weights[k].1.most(w);
            if found[k].is_none_or(|(near, _, _)| t < near) {
                found[k] = Some((t, [0.0; 3], mat));
            }
        }
        for (k, f) in found.iter_mut().enumerate() {
            if let Some((t, way, _)) = f {
                let reach = spheres[k].1 * reach_scale;
                let l = weights[k].0.iter().map(|c| c * c).sum::<f64>().sqrt();
                *way = if l > 1e-6 * reach { weights[k].0.map(|c| c / l) } else { UP };
                *t = (*t).least(reach);
            }
        }
        Ok(found)
    }

    /// Pushes the spheres above the step out of what they touch, across the ground or down, never
    /// up: the ground under the feet holds the body up. Returns the material of any lateral wall
    /// pushed off.
    fn resolve(&mut self, area: &mut dyn Region) -> Result<Option<Material>> {
        let r_ref = self.radius() as f64;
        let mut hit_wall: Option<Material> = None;
        for _ in 0..3 {
            let spheres = self.collision_spheres_at(self.feet);
            let touching = self.touching_spheres(area, &spheres, 1.0)?;
            if touching.iter().all(Option::is_none) {
                break;
            }
            let (mut most, mut least) = ([0f64; 3], [0f64; 3]);
            let mut lateral_mat: Option<(f64, Material)> = None;
            for ((_, r), hit) in spheres.iter().zip(touching) {
                let Some((t, way, mat)) = hit else { continue };
                let mut push = way.map(|c| c * (*r - t));
                push[1] = push[1].least(0.0);
                let lat = push[0] * push[0] + push[2] * push[2];
                if lat > 0.0 && lateral_mat.is_none_or(|(best, _)| lat > best) {
                    lateral_mat = Some((lat, mat));
                }
                for a in 0..3 {
                    most[a] = most[a].most(push[a]);
                    least[a] = least[a].least(push[a]);
                }
            }
            let dx = most[0] + least[0];
            let dz = most[2] + least[2];
            if dx * dx + dz * dz > (1e-5 * r_ref) * (1e-5 * r_ref)
                && let Some((_, mat)) = lateral_mat
            {
                hit_wall = Some(mat);
            }
            for a in 0..3 {
                self.feet[a] += most[a] + least[a];
            }
            if least[1] < 0.0 && self.velocity[1] > 0.0 {
                self.velocity[1] = 0.0;
            }
        }
        Ok(hit_wall)
    }

    /// The ground under the feet: the highest surface found by five rays down (the middle of the
    /// foot and four about its edge), from a step above the feet to `below` under them, less what
    /// the body sinks into it. If every ray starts inside a solid, the body is lifted by its step.
    fn ground(&self, area: &mut dyn Region, below: f32) -> Result<Option<(f64, Material)>> {
        let (h, r) = (self.size as f64, self.radius() as f64 * 0.6);
        let [x, y, z] = self.feet;
        let top = y + STEP as f64 * h;
        let rays: Vec<Ray> = [[0.0, 0.0], [r, 0.0], [-r, 0.0], [0.0, r], [0.0, -r]]
            .map(|[dx, dz]| Ray { from: [x + dx, top, z + dz], along: DOWN, length: top - y + below as f64 })
            .to_vec();
        let found = self.cast(area, &rays)?;
        let mut best: Option<(f64, Material)> = None;
        for hit in &found {
            if let Hit::At(t, m) = *hit {
                let at = top - t - sinks(m, self.size) as f64;
                if best.is_none_or(|(b, _)| at > b) {
                    best = Some((at, m));
                }
            }
        }
        if best.is_none()
            && let Some(m) = found.iter().map(|h| if let Hit::Inside(m) = h { Some(*m) } else { None }).collect::<Option<Vec<_>>>()
        {
            return Ok(Some((top, m[0])));
        }
        Ok(best)
    }

    /// Heights of nearby footholds relative to the feet, in body heights. Use the same
    /// batched casts, water rules and material sink as walking. Ignore walls and drops.
    pub(crate) fn footholds<const N: usize>(&self, area: &mut dyn Region, offsets: [[f32; 2]; N]) -> Result<[Option<f32>; N]> {
        let h = self.size as f64;
        let [x, y, z] = self.feet;
        let top = STEP as f64 * h;
        let rays = offsets.map(|[dx, dz]| Ray {
            from: [x + dx as f64 * h, y + top, z + dz as f64 * h],
            along: DOWN,
            length: 2.0 * top,
        });
        let hits = self.cast(area, &rays)?;
        Ok(std::array::from_fn(|i| match hits[i] {
            Hit::At(t, m) => Some(((top - t) as f32 - sinks(m, self.size)) / self.size),
            _ => None,
        }))
    }

    /// How far below each of `under` (body heights from `seat`, in the frame turned as `turned`) there
    /// is something to stand on, in body heights, looking no further than `far`: what is under the
    /// feet of one who sits. Something at the seat's own height already is 0 below it.
    pub(crate) fn floors<const N: usize>(&self, area: &mut dyn Region, seat: [f64; 3], turned: [f32; 4], under: [[f32; 3]; N], far: f32) -> Result<[Option<f32>; N]> {
        const OVER: f32 = 0.02;
        let h = self.size as f64;
        let turn = |v: [f32; 3]| crate::compose::quat_rotate(turned, v).map(f64::from);
        let along = turn([0.0, -1.0, 0.0]);
        let rays = under.map(|[x, y, z]| {
            let from = turn([x, y + OVER, z]);
            Ray { from: [0, 1, 2].map(|a| seat[a] + from[a] * h), along, length: (far + OVER) as f64 * h }
        });
        let hits = self.cast(area, &rays)?;
        Ok(std::array::from_fn(|i| match hits[i] {
            Hit::At(t, m) => Some((t as f32 + sinks(m, self.size)) / self.size - OVER),
            Hit::Inside(_) => Some(0.0),
            Hit::Miss => None,
        }))
    }

    /// The rays, together: each stepped as far as the area says is clear (through water it does
    /// not float on, a twentieth of the body at a time, since there the answers say nothing of the
    /// floor), and brought back to the surface by halving if it stepped into a solid.
    fn cast(&self, area: &mut dyn Region, rays: &[Ray]) -> Result<Vec<Hit>> {
        self.cast_with(area, rays, true)
    }

    /// `cast`, the surface brought near by halving only if `refine_hits`: whether a ray hits, and
    /// whether it starts inside, is known without.
    fn cast_with(&self, area: &mut dyn Region, rays: &[Ray], refine_hits: bool) -> Result<Vec<Hit>> {
        let h = self.size as f64;
        let close = 0.002 * h;
        let mut t = vec![0.0f64; rays.len()];
        let mut outside: Vec<Option<f64>> = vec![None; rays.len()];
        let mut found = vec![Hit::Miss; rays.len()];
        let mut active: Vec<usize> = (0..rays.len()).collect();
        // Rays that went into a solid: (ray, last clear, first inside, material).
        let mut refine = Vec::new();
        let mut out = Vec::new();
        for _ in 0..256 {
            if active.is_empty() {
                break;
            }
            let points: Vec<[f32; 3]> = active.iter().map(|&k| rays[k].at(t[k])).collect();
            chunk::sample(area, &points, self.size, &mut out)?;
            let mut still = Vec::with_capacity(active.len());
            for (j, &k) in active.iter().enumerate() {
                let a = out[j];
                let step = match self.solid(&a) {
                    Some(d) if (d as f64) <= close => {
                        match outside[k] {
                            None if (d as f64) < -close => found[k] = Hit::Inside(a.material),
                            None => found[k] = Hit::At(t[k], a.material),
                            Some(_) if d >= 0.0 => found[k] = Hit::At(t[k], a.material),
                            Some(clear) => refine.push((k, clear, t[k], a.material)),
                        }
                        continue;
                    }
                    Some(d) => d as f64,
                    None => (a.distance.abs() as f64).clamp(close, h / 20.0),
                };
                outside[k] = Some(t[k]);
                if t[k] < rays[k].length {
                    t[k] = (t[k] + step).least(rays[k].length);
                    still.push(k);
                }
            }
            active = still;
        }
        if refine_hits {
            for _ in 0..10 {
                if refine.is_empty() {
                    break;
                }
                let points: Vec<[f32; 3]> = refine.iter().map(|&(k, o, i, _)| rays[k].at((o + i) * 0.5)).collect();
                chunk::sample(area, &points, self.size, &mut out)?;
                for (j, r) in refine.iter_mut().enumerate() {
                    let mid = (r.1 + r.2) * 0.5;
                    match self.solid(&out[j]) {
                        Some(d) if d < 0.0 => (r.2, r.3) = (mid, out[j].material),
                        _ => r.1 = mid,
                    }
                }
            }
        }
        for (k, clear, _, m) in refine {
            found[k] = Hit::At(clear, m);
        }
        Ok(found)
    }

    /// Whether any point at `heights` above the feet lies inside a solid.
    pub(crate) fn inside_at(&self, area: &mut dyn Region, heights: &[f32]) -> Result<bool> {
        let close = 0.002 * self.size as f64;
        let points: Vec<[f32; 3]> = heights.iter().map(|&h| [self.feet[0] as f32, (self.feet[1] + h as f64) as f32, self.feet[2] as f32]).collect();
        let mut out = Vec::new();
        chunk::sample(area, &points, self.size, &mut out)?;
        Ok(out.iter().any(|a| self.solid(a).is_some_and(|d| (d as f64) < -close)))
    }

    /// Whether a point at any of `heights` above the feet, taken straight to as high above `to`, meets
    /// nothing solid; and whether one of them is inside something where it starts.
    pub(crate) fn way_clear(&self, area: &mut dyn Region, to: [f64; 3], heights: &[f32]) -> Result<(bool, bool)> {
        let by = [0, 1, 2].map(|a| to[a] - self.feet[a]);
        let length = by.iter().map(|c| c * c).sum::<f64>().sqrt();
        if length <= 0.0 {
            return Ok((false, true));
        }
        let rays: Vec<Ray> = heights.iter().map(|&h| Ray { from: [self.feet[0], self.feet[1] + h as f64, self.feet[2]], along: by.map(|c| c / length), length }).collect();
        let hits = self.cast_with(area, &rays, false)?;
        Ok((hits.iter().any(|h| matches!(h, Hit::Inside(_))), hits.iter().any(|h| matches!(h, Hit::Miss))))
    }

    /// Whether the spheres above the step are clear of anything solid within most of their radius.
    fn room(&self, area: &mut dyn Region) -> Result<bool> {
        self.clear_within(area, 0.7)
    }

    /// Whether they are within `share` of their radius.
    fn clear_within(&self, area: &mut dyn Region, share: f64) -> Result<bool> {
        let spheres = self.collision_spheres_at(self.feet);
        Ok(self.touching_spheres(area, &spheres, share)?.iter().all(Option::is_none))
    }

    /// Public check that the body is clear of solids at its current feet and dimensions.
    pub fn is_clear(&self, area: &mut dyn Region) -> Result<bool> {
        self.room(area)
    }

    /// Checks whether a body of `(height, radius)` has room to stand at `feet` without entering solids.
    pub fn fits_dimensions(area: &mut dyn Region, feet: [f64; 3], height: f32, radius: f32) -> Result<bool> {
        let mut probe = Body::of_size(height.clamp(SMALLEST, LARGEST));
        probe.feet = feet;
        probe.profile = Some(BodyProfile { shape: BodyShape::Capsule(radius), radius, ..BodyProfile::for_size(probe.size) });
        probe.room(area)
    }

    /// Checks whether a character `spec` has room to stand at `(feet, yaw)` without entering solids.
    pub fn fits_spec(area: &mut dyn Region, feet: [f64; 3], yaw: f32, spec: &CharacterSpec) -> Result<bool> {
        let mut probe = Body::of_size(spec.body.height.clamp(SMALLEST, LARGEST));
        probe.feet = feet;
        probe.yaw = yaw;
        probe.apply_character(spec);
        probe.room(area)
    }

    /// If the body is embedded inside solid geometry (for example after raising terrain where the
    /// player stands), lifts `feet[1]` straight up to the first clear surface above `(feet[0],
    /// feet[2])` within `max_lift`, zeroing velocity so the player rises smoothly onto the new
    /// surface instead of being pushed sideways or catapulted.
    pub fn surface_from_solid(&mut self, area: &mut dyn Region, max_lift: f64) -> Result<bool> {
        let spheres = self.collision_spheres_at(self.feet);
        if self.touching_spheres(area, &spheres, 1.0)?.iter().all(Option::is_none) {
            return Ok(false);
        }
        let h = self.size as f64;
        let step = (0.15 * h).most(1e-4);
        let limit = max_lift.most(h);
        let orig_y = self.feet[1];
        let mut y = orig_y + step;
        while y <= orig_y + limit {
            let candidate = [self.feet[0], y, self.feet[2]];
            let cand_spheres = self.collision_spheres_at(candidate);
            let clear = self.touching_spheres(area, &cand_spheres, 1.0)?.iter().all(Option::is_none);
            if clear {
                let probe_from = [candidate[0], y + STEP as f64 * h, candidate[2]];
                if let Hit::At(t, m) = self.cast(area, &[Ray { from: probe_from, along: DOWN, length: (y - orig_y) + STEP as f64 * h }])?[0] {
                    self.feet[1] = probe_from[1] - t - sinks(m, self.size) as f64;
                    self.on = Some(m);
                } else {
                    self.feet[1] = y;
                    self.on = None;
                }
                self.velocity = [0.0; 3];
                self.seat = None;
                return Ok(true);
            }
            y += step;
        }
        Ok(false)
    }

    /// A change of size carried on: growing or shrinking evenly in proportion, eased in and out. A
    /// body that grows is asked at each step whether it still has the room it is to have (it walks,
    /// others move), and looks for it again if not; where there is none any more, it is again as
    /// tall as it was. Whether it is carried this step, and so neither walks nor falls: on its way
    /// to that room, or where a size on the way has none.
    fn change_size(&mut self, area: &mut dyn Region, dt: f32) -> Result<bool> {
        let Some(mut change) = self.change else { return Ok(false) };
        let eased = |done: f32| done * done * (3.0 - 2.0 * done);
        let was = eased(change.done);
        change.done = (change.done + dt / CHANGE_SECONDS).least(1.0);
        let t = eased(change.done);
        let next = if change.done >= 1.0 { change.to } else { change.from * math::pow(change.to / change.from, t) };
        let mut carried = false;
        if change.to > change.from {
            let then = Body { feet: change.way.from(self.feet), ..Body::of_size(change.to) };
            if !then.room(area)? {
                // Asked as the size it had whole: at one on the way it may be in something.
                let whole = Body { size: change.back, ..self.clone() };
                match whole.room_for(area, &then)? {
                    Some(way) => change.way = way,
                    None => {
                        self.size = change.back;
                        self.change = None;
                        self.blocked = true;
                        return Ok(false);
                    }
                }
            }
            self.size = next;
            carried = change.way != Way::default() || !self.room(area)?;
            if carried {
                let share = if change.done >= 1.0 { 1.0 } else { ((t - was) / (1.0 - was)) as f64 };
                let by = change.way.go(share);
                self.feet = [0, 1, 2].map(|a| self.feet[a] + by[a]);
                self.velocity = [0.0; 3];
            }
        }
        self.size = next;
        self.change = (change.done < 1.0).then_some(change);
        Ok(carried && self.change.is_some())
    }

    /// Sits on the nearest seat within reach, if there is one: a surface at about knee height, with
    /// room above it. Whether it sat. A pebble is a seat to the tiny and nothing to a person.
    pub fn sit(&mut self, area: &mut dyn Region) -> Result<bool> {
        if self.on.is_none() || self.seat.is_some() {
            return Ok(false);
        }
        let h = self.size as f64;
        let [x, y, z] = self.feet;
        let (top, k) = (y + SEAT_HIGHEST as f64 * h, SEAT_REACH as f64 / 6.0 * h);
        let mut rays = Vec::new();
        for i in -6i32..=6 {
            for j in -6i32..=6 {
                if i * i + j * j <= 36 {
                    rays.push(Ray { from: [x + i as f64 * k, top, z + j as f64 * k], along: DOWN, length: (SEAT_HIGHEST - SEAT_LOWEST) as f64 * h });
                }
            }
        }
        let found = self.cast(area, &rays)?;
        let seats: Vec<([f64; 3], Material)> = rays
            .iter()
            .zip(&found)
            .filter_map(|(r, hit)| if let Hit::At(t, m) = *hit { Some(([r.from[0], top - t, r.from[2]], m)) } else { None })
            .collect();
        // Room to sit: nothing above the seat for half the body's height.
        let up: Vec<Ray> = seats.iter().map(|(at, _)| Ray { from: [at[0], at[1] + 0.02 * h, at[2]], along: UP, length: 0.5 * h }).collect();
        let clear = self.cast(area, &up)?;
        let far = |at: &[f64; 3]| (at[0] - x).powi(2) + (at[2] - z).powi(2);
        let best = seats.iter().zip(&clear).filter(|(_, c)| matches!(c, Hit::Miss)).map(|(s, _)| *s).min_by(|a, b| far(&a.0).total_cmp(&far(&b.0)));
        let Some((at, m)) = best else { return Ok(false) };
        self.seat = Some(Seat { at, stood: self.feet, ..Seat::default() });
        self.velocity = [0.0; 3];
        self.on = Some(m);
        self.change = None;
        Ok(true)
    }
}

/// Where a ray from `from` along `dir` (of length one) first meets a surface, as a viewer `size`
/// tall sees it, within `far` metres: the point a viewer is looking at.
pub fn look(area: &mut dyn Region, from: [f64; 3], dir: [f32; 3], size: f32, far: f32) -> Result<Option<[f64; 3]>> {
    let mut out = Vec::new();
    look_with(from, dir, size, far, false, &mut |p| {
        chunk::sample(area, &[p], size, &mut out)?;
        Ok(out[0])
    })
}

/// `look`, through water (and cloud and mist) to what is solid behind it: the pond's floor, where one
/// looks at the pond.
pub fn look_through(area: &mut dyn Region, from: [f64; 3], dir: [f32; 3], size: f32, far: f32) -> Result<Option<[f64; 3]>> {
    let mut out = Vec::new();
    look_with(from, dir, size, far, true, &mut |p| {
        chunk::sample(area, &[p], size, &mut out)?;
        Ok(out[0])
    })
}

/// `look`, or `look_through`, in what answers `at`.
pub(crate) fn look_with(from: [f64; 3], dir: [f32; 3], size: f32, far: f32, through: bool, at: &mut dyn FnMut([f32; 3]) -> Result<Answer>) -> Result<Option<[f64; 3]>> {
    let mut t = 0.0f32;
    for _ in 0..300 {
        let a = at([0, 1, 2].map(|a| (from[a] + (dir[a] * t) as f64) as f32))?;
        // In the water, too, it is no nearer to anything than it says.
        let passes = through && !a.material.is_solid();
        if !passes && a.distance < 0.001 * size + 0.001 * t {
            return Ok(Some([0, 1, 2].map(|a| from[a] + (dir[a] * t) as f64)));
        }
        t += if passes { a.distance.abs().most(0.002 * size) } else { a.distance.most(0.0005 * size) };
        if t > far {
            break;
        }
    }
    Ok(None)
}

/// How far a ball `radius` metres across (its half-width) goes from `from` along `dir` (of length
/// one), up to `far` metres, before it comes within `radius` of a surface as a viewer `size` tall
/// sees it: nought if it starts that near one. Where a camera may stand and not cut into what it
/// looks past: a ray (`look`) grazing a low arch's underside meets nothing, and the camera it
/// placed showed the stone from inside.
pub fn clear_along(area: &mut dyn Region, from: [f64; 3], dir: [f32; 3], size: f32, far: f32, radius: f32) -> Result<f32> {
    let mut t = 0.0f32;
    let mut out = Vec::new();
    for _ in 0..300 {
        let p = [0, 1, 2].map(|a| (from[a] + (dir[a] * t) as f64) as f32);
        chunk::sample(area, &[p], size, &mut out)?;
        let gap = out[0].distance - radius;
        if gap < 0.001 * size {
            return Ok(t);
        }
        t += gap.most(0.0005 * size);
        if t >= far {
            return Ok(far);
        }
    }
    Ok(t)
}

/// Whether `at` is inside something solid, as a viewer `size` tall sees it (water is not).
pub fn inside_solid(area: &mut dyn Region, at: [f64; 3], size: f32) -> Result<bool> {
    let mut out = Vec::new();
    chunk::sample(area, &[at.map(|c| c as f32)], size, &mut out)?;
    Ok(out[0].distance < 0.0 && out[0].material.is_solid())
}

/// How far from `from`, inside something, along `dir` (of length one), up to `far` metres, the
/// first point is that lies `radius` clear of every surface, as a viewer `size` tall sees it; none
/// within `far`. Where a camera goes whose eye is in stone (a rider's head through a low arch): back
/// out of it, to see it from outside.
pub fn way_out(area: &mut dyn Region, from: [f64; 3], dir: [f32; 3], size: f32, far: f32, radius: f32) -> Result<Option<f32>> {
    let mut t = 0.0f32;
    let mut out = Vec::new();
    for _ in 0..300 {
        let p = [0, 1, 2].map(|a| (from[a] + (dir[a] * t) as f64) as f32);
        chunk::sample(area, &[p], size, &mut out)?;
        let d = out[0].distance;
        if d >= radius {
            return Ok(Some(t));
        }
        // A surface is at least |d| away: step to where it could first be `radius` clear.
        t += (radius - d).most(0.002 * size);
        if t > far {
            break;
        }
    }
    Ok(None)
}

/// From the nearest point of the segment `p2`–`q2` to the nearest of `p1`–`q1` (closest points, Ericson's
/// "Real-Time Collision Detection", 5.1.9).
fn segments_gap(p1: [f32; 3], q1: [f32; 3], p2: [f32; 3], q2: [f32; 3]) -> [f32; 3] {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |v: f32| v.most(0.0).least(1.0);
    let (d1, d2, r) = (sub(q1, p1), sub(q2, p2), sub(p1, p2));
    let (a, e, f) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    const TINY: f32 = 1e-12;
    let (s, t) = if a <= TINY && e <= TINY {
        (0.0, 0.0)
    } else if a <= TINY {
        (0.0, unit(f / e))
    } else {
        let c = dot(d1, r);
        if e <= TINY {
            (unit(-c / a), 0.0)
        } else {
            let b = dot(d1, d2);
            let denom = a * e - b * b;
            let s = if denom > TINY { unit((b * f - c * e) / denom) } else { 0.0 };
            let t = (b * s + f) / e;
            if t < 0.0 {
                (unit(-c / a), 0.0)
            } else if t > 1.0 {
                (unit((b - c) / a), 1.0)
            } else {
                (s, t)
            }
        }
    };
    sub([p1[0] + d1[0] * s, p1[1] + d1[1] * s, p1[2] + d1[2] * s], [p2[0] + d2[0] * t, p2[1] + d2[1] * t, p2[2] + d2[2] * t])
}
