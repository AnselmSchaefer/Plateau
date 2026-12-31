//! Where a thing newly placed goes (docs/HAND_FINDINGS.md, G11, G91, G92): what stands by itself on its
//! feet, turned as the ground under them slopes where that is gentle, so that none is in the ground nor in
//! the air; and nowhere where it would not stay so. And its solid has room there (`setting`). Asked by
//! whoever places it, before they do, so the ghost shows it, or is red and says why not: a `Place` lays a
//! thing exactly where it says, if there is room for it.

use super::World;
use crate::vehicle::Medium;
use super::relations::{skin_points, solid_faces};
use super::setting::Shape;
use crate::{Region, Result};
use crate::compose::{CompiledElement, PlacementTransform, quat_mul, quat_normalize, quat_rotate};
use crate::math::{Exact, cross3, dot3};

/// The steepest ground a thing is turned to stand on: how much it rises for each metre across.
const GENTLE: f32 = 0.5;
/// How often the ground is asked again, under the feet as they are now.
const ROUNDS: usize = 4;
/// Into how many squares each way what it stands on is parted, its lowest points taken of each.
const SQUARES: usize = 12;

/// What stands by itself does so on ground that slopes as much, whichever way: less, and it is a stick.
const STEADY: f32 = 0.08;
/// How often round a thing is tried to stand another way, where it does not stand as it is turned.
const TURNS: usize = 12;

/// A thing about to be placed: what it stands on, if it stands by itself, and its solid, if it has one.
#[derive(Clone, Debug, Default)]
pub struct New {
    name: String,
    pub feet: Option<Feet>,
    solid: Option<Shape>,
}

impl New {
    /// `el`, made with `seed` and `params`.
    pub fn of(el: &CompiledElement, seed: u64, params: &[f32]) -> Result<New> {
        Ok(New { name: el.name.clone(), feet: Feet::of(el, seed, params)?, solid: Shape::of(el, seed, params)? })
    }
}

/// Why a thing does not stand where it is asked to.
enum Falls {
    /// It would tip over there, turned as it is, or the ground is steeper than it is turned to. Upright on its
    /// highest foot it would be there, if the ground was found under it.
    Over(Option<PlacementTransform>),
    /// Nothing is under it.
    Nothing,
    /// Something upright is where its feet would be.
    InTheWay,
}

/// What an element may touch the ground with, in its own frame, and the middle of its mass.
#[derive(Clone, Debug)]
pub struct Feet {
    at: Vec<[f32; 3]>,
    middle: [f32; 3],
    span: f32,
    /// It stands by itself on nearly level ground, however that slopes. Else it hangs, rolls, or is stuck in
    /// something: where it does not stand it is put upright.
    steady: bool,
}

impl Feet {
    /// Those of `el`, made with `seed` and `params`: none if it is ground itself, grows, is rooted, moves
    /// itself, or is mounted on a body.
    pub fn of(el: &CompiledElement, seed: u64, params: &[f32]) -> Result<Option<Feet>> {
        if el.is_sdf() || el.grows() || el.rooted || el.kinds.iter().any(|k| k.mounts_at_anchor()) {
            return Ok(None);
        }
        let mut made = el.compiled.instantiate_with(seed, params)?;
        if !made.parts()?.parts.is_empty() {
            return Ok(None);
        }
        let scene = made.scene()?;
        let (mut points, _) = solid_faces(&scene, PlacementTransform::IDENTITY);
        let lo = points.iter().fold([f32::INFINITY; 3], |m, p| [0, 1, 2].map(|a| m[a].least(p[a])));
        let hi = points.iter().fold([f32::NEG_INFINITY; 3], |m, p| [0, 1, 2].map(|a| m[a].most(p[a])));
        if points.is_empty() || lo[1] < -0.15 {
            return Ok(None);
        }
        // And between its corners: a log has them at its ends alone, and lay with its middle in a rise.
        let long = (0..3).map(|a| hi[a] - lo[a]).fold(1e-3, f32::most);
        points.extend(skin_points(&scene, 0.04 * long, 4096).into_iter().filter(|p| p[1] <= lo[1] + 0.1 * long));
        // Nothing higher than this meets the ground, turned as far as it ever is.
        let across = ((hi[0] - lo[0]) * (hi[0] - lo[0]) + (hi[2] - lo[2]) * (hi[2] - lo[2])).sqrt();
        let reach = lo[1] + GENTLE * across + 1e-4;
        // Of each square its lowest points, as it is turned each way.
        let square = |p: &[f32; 3], a: usize| (((p[a] - lo[a]) / (hi[a] - lo[a]).most(1e-6) * SQUARES as f32) as usize).min(SQUARES - 1);
        let mut lowest: std::collections::BTreeMap<(usize, usize, usize), (f32, [f32; 3])> = Default::default();
        for p in points.iter().filter(|p| p[1] <= reach) {
            for (way, (sx, sz)) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].into_iter().enumerate() {
                let down = p[1] + 0.5 * GENTLE * (sx * p[0] + sz * p[2]);
                let kept = lowest.entry((square(p, 0), square(p, 2), way)).or_insert((down, *p));
                if down < kept.0 {
                    *kept = (down, *p);
                }
            }
        }
        let mut at: Vec<[f32; 3]> = Vec::new();
        for (_, p) in lowest.into_values() {
            if !at.contains(&p) {
                at.push(p);
            }
        }
        let mid = [0, 1, 2].map(|a| 0.5 * (lo[a] + hi[a]));
        let middle = middle_of(&scene, mid).filter(|m| (0..3).all(|k| (lo[k]..=hi[k]).contains(&m[k]))).unwrap_or(mid);
        // On ground that slopes a little, whichever way: turned with that, and hardly more.
        let steady = [(STEADY, 0.0), (-STEADY, 0.0), (0.0, STEADY), (0.0, -STEADY)].into_iter().all(|(x, z)| {
            let needs: Vec<([f32; 2], f32)> = at.iter().map(|p| ([p[0], p[2]], x * p[0] + z * p[2] - p[1])).collect();
            // Turned with it, its middle comes to be over a place farther down.
            let high = middle[1] - lo[1];
            tilt(&needs, [middle[0] - x * high, middle[2] - z * high]).iter().all(|t| t.abs() < 0.5 * GENTLE)
        });
        Ok(Some(Feet { at, middle, span: long, steady }))
    }
}

/// The middle of what the solids of `scene` hold, each face a wedge to `mid`, turned the way its
/// normals say, as things are weighed (`ObjectPhysics::compute`): a face may be wound either way. (Taken
/// as wound, a box counted a third, and a saw bench was put down by a middle 14 cm off its own: it
/// toppled at once.) `None`: they hold nothing.
fn middle_of(scene: &crate::Scene, mid: [f32; 3]) -> Option<[f32; 3]> {
    let has_solid = scene.instances.iter().any(|i| i.solid);
    let (mut volume, mut sum) = (0.0f32, [0.0f32; 3]);
    for inst in scene.instances.iter().filter(|i| i.solid || !has_solid) {
        let Some(mesh) = scene.meshes.get(inst.mesh as usize) else { continue };
        for t in mesh.indices.as_chunks::<3>().0 {
            let [Some(a), Some(b), Some(c)] = t.map(|k| mesh.vertices.get(k as usize)) else { continue };
            let at = [a, b, c].map(|v| { let p = crate::scene::instance_local_to_world(v.pos, inst); [0, 1, 2].map(|k| p[k] - mid[k]) });
            // Its outward way, scaled as a normal is.
            let n = [0, 1, 2].map(|k| (a.normal[k] + b.normal[k] + c.normal[k]) / if inst.scale[k].abs() > 1e-5 { inst.scale[k] } else { 1.0 });
            let out = quat_rotate(inst.rot, n);
            let (e, f) = ([0, 1, 2].map(|k| at[1][k] - at[0][k]), [0, 1, 2].map(|k| at[2][k] - at[0][k]));
            let v = dot3(at[0], cross3(at[1], at[2]));
            let v = if dot3(cross3(e, f), out) < 0.0 { -v } else { v };
            volume += v;
            sum = [0, 1, 2].map(|k| sum[k] + v * 0.25 * (at[0][k] + at[1][k] + at[2][k]));
        }
    }
    (volume > 0.0).then(|| [0, 1, 2].map(|k| mid[k] + sum[k] / volume))
}

impl World {
    /// Where the thing `new`, turned by `yaw` and `scale` times its size, comes to be when one `size` tall puts it
    /// down at `at`: standing on its feet there, or as it is aimed if it has none. `Err`: it
    /// would not stay there, or has no room, in words.
    pub fn place_for(&mut self, new: &New, at: [f32; 3], yaw: f32, scale: f32, size: f32) -> Result<PlacementTransform, String> {
        let tf = match &new.feet {
            Some(feet) => self.stand(feet, at, yaw, scale, size)?,
            None => PlacementTransform::new(at, yaw, scale),
        };
        if let Some(solid) = &new.solid {
            self.room_for_new(&new.name, solid, tf, size)?;
        }
        Ok(tf)
    }

    /// Where a thing with these `feet`, turned by `yaw` and `scale` times its size, stands when put down
    /// at `at` by one `size` tall: on its feet, turned as far as the ground slopes under them, over `at`; on
    /// water as it is aimed, for the water bears it. `Err`: it would fall over there, or nothing is under it.
    pub fn stand(&mut self, feet: &Feet, at: [f32; 3], yaw: f32, scale: f32, size: f32) -> Result<PlacementTransform, String> {
        if self.medium_at([at[0], at[1] - 0.02 * size, at[2]], size) == Medium::Water {
            return Ok(PlacementTransform::new(at, yaw, scale));
        }
        match self.stands_turned(feet, at, yaw, scale, size) {
            Ok(tf) => Ok(tf),
            Err(Falls::Nothing) => Err("nothing is under it there".into()),
            Err(Falls::InTheWay) => Err("no room for it there: something is in its way".into()),
            Err(Falls::Over(Some(upright))) if !feet.steady => Ok(upright),
            Err(Falls::Over(_)) => {
                let turned = |k: usize| yaw + k as f32 * (2.0 * std::f32::consts::PI / TURNS as f32);
                let another = (1..TURNS).any(|k| self.stands_turned(feet, at, turned(k), scale, size).is_ok());
                Err(if another { "it would fall over here: turn it (R)" } else { "too steep here" }.into())
            }
        }
    }

    fn stands_turned(&mut self, feet: &Feet, at: [f32; 3], yaw: f32, scale: f32, size: f32) -> Result<PlacementTransform, Falls> {
        let mut tf = PlacementTransform::new([at[0], 0.0, at[2]], yaw, scale);
        let mut upright = None;
        // The ground as it is to what stands on it, as a fall asks it (`World::fall`): to someone larger its
        // small bumps are not there, and a pail put down by them tipped as soon as it was asked again.
        let fine = (feet.span * scale).clamp(crate::SMALLEST, crate::LARGEST);
        for round in 0..=ROUNDS {
            let points: Vec<[f32; 3]> = feet.at.iter().map(|&p| tf.local_to_world_point(p)).collect();
            let mut needs = Vec::with_capacity(points.len());
            for p in &points {
                // How much higher or lower than aimed at the ground may be there.
                let across = ((p[0] - at[0]) * (p[0] - at[0]) + (p[2] - at[2]) * (p[2] - at[2])).sqrt();
                let from = GENTLE * across + 0.05 * size;
                let start = [p[0] as f64, (at[1] + from) as f64, p[2] as f64];
                if let Some(hit) = crate::body::look_through(&mut self.combined(), start, [0.0, -1.0, 0.0], fine, 2.0 * from).ok().flatten() {
                    if start[1] - hit[1] < 0.001 * size as f64 {
                        // In something already: a hillside steeper than it is turned to, or a wall.
                        let out = crate::edit::surface_normal(&mut self.combined(), start, fine).unwrap_or([0.0, 1.0, 0.0]);
                        return Err(if out[1] >= super::relations::LEVEL { Falls::Over(upright) } else { Falls::InTheWay });
                    }
                    needs.push(([p[0] - at[0], p[2] - at[2]], hit[1] as f32 - p[1]));
                }
            }
            let up = needs.iter().map(|n| n.1).reduce(|a, b| a.most(b)).ok_or(Falls::Nothing)?;
            upright.get_or_insert(PlacementTransform { pos: [at[0], up, at[2]], ..tf });
            let middle = tf.local_to_world_point(feet.middle);
            let [a, b] = tilt(&needs, [middle[0] - at[0], middle[2] - at[2]]);
            let slope = a.abs().most(b.abs());
            if slope < 5e-4 || round == ROUNDS {
                tf.pos[1] = up;
                // Its weight is over what it touches: what is round lies along the ground and rolls down it.
                let close = super::falls::STAND_TOLERANCE * feet.span * scale;
                let on: Vec<[f32; 2]> = needs.iter().filter(|n| up - n.1 <= close).map(|n| n.0).collect();
                if crate::support::overhang(&on, [middle[0] - at[0], middle[2] - at[2]], -0.05).is_some() {
                    return Err(Falls::Over(upright));
                }
                return Ok(tf);
            }
            // Turned by what takes the upright to the way out of that slope.
            let n = (1.0 + a * a + b * b).sqrt();
            tf.rot = quat_normalize(quat_mul(quat_normalize([-b / n, 0.0, a / n, 1.0 + 1.0 / n]), tf.rot));
            if slope > 0.99 * GENTLE || quat_rotate(tf.rot, [0.0, 1.0, 0.0])[1] < 1.0 / (1.0 + GENTLE * GENTLE).sqrt() {
                return Err(Falls::Over(upright));
            }
        }
        Err(Falls::Over(upright))
    }
}

/// How much what stands on `needs` (each a point, from the one it turns about, and how much it has to
/// rise there) with its weight over `middle` leans: the slope each way of the lowest plane over them all
/// at `middle`, within `GENTLE`.
fn tilt(needs: &[([f32; 2], f32)], middle: [f32; 2]) -> [f32; 2] {
    // How high the middle is on the points, turned so: convex, so halved in on. Level, if as low.
    let height = |a: f32, b: f32| {
        needs.iter().map(|(p, up)| up - a * (p[0] - middle[0]) - b * (p[1] - middle[1])).fold(f32::NEG_INFINITY, |m, h| m.most(h)) + 1e-4 * (a.abs() + b.abs())
    };
    let least = |f: &dyn Fn(f32) -> f32| {
        let (mut lo, mut hi) = (-GENTLE, GENTLE);
        for _ in 0..24 {
            let third = (hi - lo) / 3.0;
            if f(lo + third) <= f(hi - third) { hi -= third } else { lo += third }
        }
        0.5 * (lo + hi)
    };
    let along = |a: f32| least(&|b| height(a, b));
    let a = least(&|a| height(a, along(a)));
    [a, along(a)]
}
