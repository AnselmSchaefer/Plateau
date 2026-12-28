//! A growing placement's room (ISLAND_PLAN.md, bounding autonomous changes): the box, in world
//! metres from where it was planted, that every form of its whole shape must stay inside, solid
//! or not. It is fixed at planting as the tightest of what its author asks for (the definition's
//! mature size, turned and scaled as placed), the engine's limit and the world's `growth-room`.
//! Growing a centimetre at a time never moves it, and a rule changed later moves no room.
use crate::Scene;
use crate::compose::{CompiledElement, PlacedElement, PlacementTransform, quat_rotate};
use crate::math::Exact;

/// Offsets in world metres from the placement's position: `[lo, hi]`.
pub type Room = [[f32; 3]; 2];

/// How far a growing placement may ever reach from where it was planted, along each axis.
pub const MOST_ROOM: f32 = 4.0;

/// How long what is solid of it may be, from end to end.
pub const MOST_SPAN: f32 = 4.0;

/// A body that would leave its room. Refused at planting; at a wake, its autonomous work parks.
#[derive(Debug)]
pub struct OutOfRoom(pub String);

impl std::fmt::Display for OutOfRoom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for OutOfRoom {}

fn grow(room: &mut Room, p: [f32; 3]) {
    for a in 0..3 {
        room[0][a] = room[0][a].least(p[a]);
        room[1][a] = room[1][a].most(p[a]);
    }
}

const EMPTY: Room = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]];

fn corner(lo: [f32; 3], hi: [f32; 3], k: usize) -> [f32; 3] {
    [0, 1, 2].map(|a| if (k >> a) & 1 == 0 { lo[a] } else { hi[a] })
}

/// The box `tf`'s turn and scale make of the local box `lo`..`hi`, as offsets from its position.
fn turned(tf: PlacementTransform, (lo, hi): ([f32; 3], [f32; 3])) -> Room {
    let mut out = EMPTY;
    for k in 0..8 {
        grow(&mut out, tf.local_to_world_dir(corner(lo, hi, k).map(|v| v * tf.scale)));
    }
    out
}

/// What `scene`, as `pl`'s own shape, reaches from its position: every instance, solid or not,
/// by the corners of its mesh's box. `None` for a scene with nothing in it, or a bad mesh index.
pub(crate) fn reach(pl: &PlacedElement, scene: &Scene) -> Option<Room> {
    reach_at(pl.transform(), scene)
}

fn reach_at(tf: PlacementTransform, scene: &Scene) -> Option<Room> {
    let mut local = EMPTY;
    for inst in &scene.instances {
        let mesh = scene.meshes.get(inst.mesh as usize)?;
        let mut own = EMPTY;
        for v in &mesh.vertices {
            grow(&mut own, v.pos);
        }
        if mesh.vertices.is_empty() {
            continue;
        }
        for k in 0..8 {
            let c = corner(own[0], own[1], k);
            let r = quat_rotate(inst.rot, [0, 1, 2].map(|a| c[a] * inst.scale[a]));
            grow(&mut local, [0, 1, 2].map(|a| r[a] + inst.pos[a]));
        }
    }
    (local[0][0] <= local[1][0]).then(|| turned(tf, (local[0], local[1])))
}

/// The room `pl` is planted with: its author's `mature` size, no further than the engine's
/// limit and the world's `growth-room` (in centimetres) along any axis.
pub(crate) fn planted(pl: &PlacedElement, mature: ([f32; 3], [f32; 3]), world_cm: Option<u32>) -> Room {
    planted_at(pl.transform(), mature, world_cm)
}

fn planted_at(tf: PlacementTransform, mature: ([f32; 3], [f32; 3]), world_cm: Option<u32>) -> Room {
    let most = world_cm.map_or(MOST_ROOM, |cm| (cm as f32 / 100.0).least(MOST_ROOM));
    let [lo, hi] = turned(tf, mature);
    [lo.map(|v| v.most(-most)), hi.map(|v| v.least(most))]
}

/// The largest scale at which `scene`, turned by `yaw`, is within the room it would be planted with
/// (`planted`, `fits`). `None`: none is, for it is larger than its author's own `mature` size.
pub(crate) fn most_scale(scene: &Scene, yaw: f32, mature: ([f32; 3], [f32; 3]), world_cm: Option<u32>) -> Option<f32> {
    let one = PlacementTransform::new([0.0; 3], yaw, 1.0);
    let ([lo, hi], [least, most]) = (reach_at(one, scene)?, turned(one, mature));
    if (0..3).any(|a| lo[a] < least[a] || hi[a] > most[a]) {
        return None;
    }
    let far = lo.iter().chain(&hi).fold(0.0f32, |far, v| far.most(v.abs()));
    // A hair less, so rounding does not take it over.
    let room = world_cm.map_or(MOST_ROOM, |cm| (cm as f32 / 100.0).least(MOST_ROOM));
    (far > 0.0).then(|| 0.999 * room / far)
}

/// What a side of a room was cut to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    /// The size its author gave it.
    Own,
    /// The world's `growth-room`, as it is now.
    World,
    /// `MOST_ROOM`.
    Engine,
    /// What it was planted with: a rule changed since, or an earlier version's size.
    Planted,
}

impl Limit {
    pub fn told(self) -> &'static str {
        match self {
            Limit::Own => "the size its author gave it",
            Limit::World => "as far as this world lets a thing grow",
            Limit::Engine => "as far as anything may grow",
            Limit::Planted => "the room it was planted with",
        }
    }
}

/// How far a growing placement may ever reach, and what limits each side (`Room`'s order).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub room: Room,
    pub by: [[Limit; 3]; 2],
}

impl Bounds {
    /// `room`, of a thing placed at `tf` whose author asks for `mature`, in a world whose
    /// `growth-room` is `world_cm`.
    pub(crate) fn of(tf: PlacementTransform, mature: ([f32; 3], [f32; 3]), room: Room, world_cm: Option<u32>) -> Bounds {
        let asked = turned(tf, mature);
        let world = world_cm.map(|cm| cm as f32 / 100.0);
        let by = [0, 1].map(|s| {
            [0, 1, 2].map(|a| match room[s][a].abs() {
                v if v == asked[s][a].abs() => Limit::Own,
                v if Some(v) == world => Limit::World,
                MOST_ROOM => Limit::Engine,
                _ => Limit::Planted,
            })
        });
        Bounds { room, by }
    }

    /// What `el` would be planted with at `tf`, in a world whose `growth-room` is `world_cm`. `None`:
    /// it does not grow.
    pub fn if_planted(el: &CompiledElement, tf: PlacementTransform, world_cm: Option<u32>) -> Option<Bounds> {
        let mature = el.definition.mature?;
        Some(Bounds::of(tf, mature, planted_at(tf, mature, world_cm), world_cm))
    }

    /// In words: how tall, how far out and how deep it may grow, each with what limits it.
    pub fn told(&self) -> String {
        let [lo, hi] = self.room;
        // The side that reaches farthest out.
        let sides = [(-lo[0], self.by[0][0]), (hi[0], self.by[1][0]), (-lo[2], self.by[0][2]), (hi[2], self.by[1][2])];
        let out = sides.into_iter().fold(sides[0], |a, b| if b.0 > a.0 { b } else { a });
        let (tall, deep) = ((hi[1], self.by[1][1]), (-lo[1], self.by[0][1]));
        let span = if (0..3).any(|a| hi[a] - lo[a] > MOST_SPAN) { format!("; what is solid of it, to {} m from end to end", metres(MOST_SPAN)) } else { String::new() };
        if tall.1 == out.1 && out.1 == deep.1 {
            return format!("may grow to {} m tall, {} m out and {} m deep, {}{span}", metres(tall.0), metres(out.0), metres(deep.0), tall.1.told());
        }
        let each = |(v, by): (f32, Limit), what: &str| format!("{} m {what} ({})", metres(v), by.told());
        format!("may grow to {}, {} and {}{span}", each(tall, "tall"), each(out, "out"), each(deep, "deep"))
    }
}

/// A room the engine could have fixed: finite, not empty, within its limit.
pub(crate) fn valid(room: &Room) -> bool {
    (0..3).all(|a| room[0][a].is_finite() && room[1][a].is_finite() && -MOST_ROOM <= room[0][a] && room[0][a] <= room[1][a] && room[1][a] <= MOST_ROOM)
}

/// Metres as a player reads them: `3`, `3.01`, `0.255`.
fn metres(v: f32) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Whether what is solid of a body, `span` from end to end, is no longer than it may be, else why
/// not, for `name`.
pub(crate) fn spans(name: &str, span: f32) -> Result<(), OutOfRoom> {
    if span <= MOST_SPAN {
        return Ok(());
    }
    Err(OutOfRoom(format!("{name} would be {} m from end to end. {} m is {}.", metres(span), metres(MOST_SPAN), Limit::Engine.told())))
}

/// Whether a body reaching `reach` stays in the room of `bounds`, else why not and by what limit,
/// for `name`.
pub(crate) fn fits(name: &str, bounds: &Bounds, reach: &Room) -> Result<(), OutOfRoom> {
    let [lo, hi] = bounds.room;
    let [rlo, rhi] = *reach;
    let room = |v: f32, by: Limit| format!("Its room here is {} m, {}.", metres(v), by.told());
    let why = if !rlo.iter().chain(&rhi).all(|v| v.is_finite()) {
        format!("{name} has a shape that cannot be measured.")
    } else if rhi[1] > hi[1] {
        format!("{name} would grow to {} m. {}", metres(rhi[1]), room(hi[1], bounds.by[1][1]))
    } else if rlo[1] < lo[1] {
        format!("{name} would root {} m deep. {}", metres(-rlo[1]), room(-lo[1], bounds.by[0][1]))
    } else if let Some(a) = [0, 2].into_iter().find(|&a| rlo[a] < lo[a] || rhi[a] > hi[a]) {
        let (out, allowed, by) = if rhi[a] > hi[a] { (rhi[a], hi[a], bounds.by[1][a]) } else { (-rlo[a], -lo[a], bounds.by[0][a]) };
        format!("{name} would spread {} m from where it was planted. {}", metres(out), room(allowed, by))
    } else {
        return Ok(());
    };
    Err(OutOfRoom(why))
}
