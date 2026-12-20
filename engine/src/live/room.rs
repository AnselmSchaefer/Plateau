//! A growing placement's room (ISLAND_PLAN.md, bounding autonomous changes): the box, in world
//! metres from where it was planted, that every form of its whole shape must stay inside, solid
//! or not. It is fixed at planting as the tightest of what its author asks for (the definition's
//! mature size, turned and scaled as placed), the engine's limit and the world's `growth-room`.
//! Growing a centimetre at a time never moves it, and a rule changed later moves no room.
use crate::Scene;
use crate::compose::{PlacedElement, quat_rotate};
use crate::math::Exact;

/// Offsets in world metres from the placement's position: `[lo, hi]`.
pub type Room = [[f32; 3]; 2];

/// How far a growing placement may ever reach from where it was planted, along each axis.
pub const MOST_ROOM: f32 = 4.0;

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

/// The box `pl`'s turn and scale make of the local box `lo`..`hi`, as offsets from its position.
fn turned(pl: &PlacedElement, (lo, hi): ([f32; 3], [f32; 3])) -> Room {
    let tf = pl.transform();
    let mut out = EMPTY;
    for k in 0..8 {
        grow(&mut out, tf.local_to_world_dir(corner(lo, hi, k).map(|v| v * tf.scale)));
    }
    out
}

/// What `scene`, as `pl`'s own shape, reaches from its position: every instance, solid or not,
/// by the corners of its mesh's box. `None` for a scene with nothing in it, or a bad mesh index.
pub(crate) fn reach(pl: &PlacedElement, scene: &Scene) -> Option<Room> {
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
    (local[0][0] <= local[1][0]).then(|| turned(pl, (local[0], local[1])))
}

/// The room `pl` is planted with: its author's `mature` size, no further than the engine's
/// limit and the world's `growth-room` (in centimetres) along any axis.
pub(crate) fn planted(pl: &PlacedElement, mature: ([f32; 3], [f32; 3]), world_cm: Option<u32>) -> Room {
    let most = world_cm.map_or(MOST_ROOM, |cm| (cm as f32 / 100.0).least(MOST_ROOM));
    let [lo, hi] = turned(pl, mature);
    [lo.map(|v| v.most(-most)), hi.map(|v| v.least(most))]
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

/// Whether a body reaching `reach` stays in `room`, else why not, for `name`.
pub(crate) fn fits(name: &str, room: &Room, reach: &Room) -> Result<(), OutOfRoom> {
    let [lo, hi] = *room;
    let [rlo, rhi] = *reach;
    let why = if !rlo.iter().chain(&rhi).all(|v| v.is_finite()) {
        format!("{name} has a shape that cannot be measured.")
    } else if rhi[1] > hi[1] {
        format!("{name} would grow to {} m. Its room here is {} m.", metres(rhi[1]), metres(hi[1]))
    } else if rlo[1] < lo[1] {
        format!("{name} would root {} m deep. Its room here is {} m.", metres(-rlo[1]), metres(-lo[1]))
    } else if let Some(a) = [0, 2].into_iter().find(|&a| rlo[a] < lo[a] || rhi[a] > hi[a]) {
        let (out, allowed) = if rhi[a] > hi[a] { (rhi[a], hi[a]) } else { (-rlo[a], -lo[a]) };
        format!("{name} would spread {} m from where it was planted. Its room here is {} m.", metres(out), metres(allowed))
    } else {
        return Ok(());
    };
    Err(OutOfRoom(why))
}
