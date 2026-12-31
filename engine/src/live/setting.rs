//! Where a thing set down goes (docs/HAND_FINDINGS.md, R3): as near as can be to where it is asked
//! for, whole, in nothing solid, and the way there free. Or nowhere, and why. Asked before anything
//! changes: of what a player sets down (`Action::Drop`), of what they can no longer carry as another
//! character, and of what they leave behind; and by the window, of the ghost in the hand.
//!
//! A ghost is held at the point aimed at, so a thing is often a little in what is there: a log's foot
//! in a rise of the lawn, its end some centimetres in a wall (played by hand, 2026-11-28). It is
//! pushed out of that as a body is out of what it walks into: where it is deepest, by as much as it is
//! in, up if that is ground it lies on, aside if a wall; and again, until it is in nothing. Or it is
//! raised onto what it is in (a pile of logs), if that is nearer or the only way. Never
//! down: what is over it leaves it no room. And the way there is free: most of what of it is in the
//! open goes there straight and meets nothing, so it comes out on the side it was asked for on, and
//! never through a ceiling into the room above.
//!
//! What is newly placed is asked the same (`World::room_for_new`), but is never moved: it goes where it is
//! asked for, or nowhere.

use super::World;
use super::falls::{STOP, bounds};
use super::moves::Except;
use super::relations::{skin_points, solid_faces};
use crate::compose::{CompiledElement, PlacementTransform};
use crate::graph::Node;
use crate::laws::length;
use crate::math::Exact;
use crate::{LARGEST, Region, Result, SMALLEST};

/// How often a thing is pushed out of what it is in.
const PUSHES: usize = 24;
/// How much of what is clear of it, asked where it is, has to have a free way to where it goes.
const FREE: f32 = 0.5;
/// How far a thing may be raised, and moved aside, in its own spans.
const RAISED: f32 = 1.0;
const ASIDE: f32 = 0.5;
/// A face at least this level holds up what is on it, and turned as far down is over what is under it.
const LEVEL: f32 = 0.5;

/// How far apart the points all over a thing not yet placed are that are asked whether they are in something,
/// as a share of its size, and the most of them.
const SKIN_GAP: f32 = 0.025;
const MOST_SKIN: usize = 1024;
/// What of a thing may be in the ground it stands on: what is no higher over its foot than ground so steep comes
/// up there, and a share of how tall it is; and, but for what is rooted (a trunk on a slope, a bridge's ends in its
/// banks), no deeper than such a share. Or than a share of how tall who puts it there is, for what is small to them.
const SLOPE: f32 = 1.2;
const FOOT: f32 = 0.06;
const DEEP: f32 = 0.2;
const BUMPS: f32 = 0.012;

/// The solid of a thing not yet placed, in its own frame.
#[derive(Clone, Debug)]
pub struct Shape {
    skin: Vec<[f32; 3]>,
    span: f32,
    tall: f32,
    rooted: bool,
}

impl Shape {
    /// That of `el`, made with `seed` and `params`, but what of it is meant to be in the ground: the roots of what
    /// is rooted, all below where it stands. `None` if it is ground itself, or none of it is solid.
    pub fn of(el: &CompiledElement, seed: u64, params: &[f32]) -> crate::Result<Option<Shape>> {
        if el.is_sdf() {
            return Ok(None);
        }
        let scene = el.compiled.instantiate_with(seed, params)?.scene()?;
        if !scene.instances.iter().any(|i| i.solid) {
            return Ok(None);
        }
        let (lo, hi) = bounds(&solid_faces(&scene, PlacementTransform::IDENTITY).0);
        let span = (0..3).map(|a| hi[a] - lo[a]).fold(1e-4, f32::most);
        let mut skin = skin_points(&scene, SKIN_GAP * span, MOST_SKIN);
        if el.rooted {
            skin.retain(|p| p[1] > 0.02 * span);
        }
        Ok(Some(Shape { skin, span, tall: hi[1] - lo[1], rooted: el.rooted }))
    }
}

/// A thing's solid where it is asked: balls, and how large it is.
struct Solid {
    pts: Vec<[f32; 3]>,
    radii: Vec<f32>,
    span: f32,
    /// The size the world is asked at, if larger than its own.
    seen: f32,
    /// What is asked nothing of: the thing itself, and what is as if it were not there.
    but: Except,
}

impl Solid {
    fn stop(&self) -> f32 {
        (STOP * self.span).most(1e-4)
    }

    fn size(&self) -> f32 {
        self.span.most(self.seen).clamp(SMALLEST, LARGEST)
    }

    fn moved(&self, by: [f32; 3]) -> Vec<[f32; 3]> {
        self.pts.iter().map(|p| [0, 1, 2].map(|a| p[a] + by[a])).collect()
    }
}

/// How deep a thing is in something, where that is deepest, and what it is in there.
struct Deepest {
    into: f32,
    at: [f32; 3],
    what: Node,
}

impl World {
    /// Where the element `id` comes to stand, set down at `tf`: there, or as little raised or moved
    /// aside as gets it out of what it would be in. `Err`: there is no room for it, in words.
    pub fn place_to_set_down(&mut self, id: u32, tf: PlacementTransform) -> Result<PlacementTransform, String> {
        self.place_among(id, tf, &[])
    }

    /// `place_to_set_down`, as if the elements `gone` were not there.
    pub(super) fn place_among(&mut self, id: u32, tf: PlacementTransform, gone: &[u32]) -> Result<PlacementTransform, String> {
        let _span = tracing::info_span!("place_to_set_down").entered();
        let (Some(phys), Some((local, radii))) = (self.physics_of(id), self.balls_of(id)) else { return Ok(tf) };
        let mut but = Except::one(id);
        but.elements.extend(gone);
        let mut pts: Vec<[f32; 3]> = local.iter().map(|&p| tf.local_to_world_point(p)).collect();
        let mut radii = radii;
        // What is fastened to it comes there with it.
        if let Some(from) = self.find(id).map(|pl| pl.transform()) {
            for e in self.goes_along(id) {
                let (Some(at), Some((local, r))) = (self.find(e).map(|pl| super::hands::along(pl.transform(), from, tf)), self.balls_of(e)) else { continue };
                pts.extend(local.iter().map(|&p| at.local_to_world_point(p)));
                radii.extend(r);
                but.elements.push(e);
            }
        }
        let it = Solid { pts, radii, span: phys.world_span.most(1e-4), seen: 0.0, but };
        let stop = it.stop();
        let (depth, deepest) = self.depths_of(&it, [0.0; 3]);
        let Some(first) = deepest.filter(|d| d.into > stop) else { return Ok(tf) };
        let far = |by: [f32; 3]| (by[0] * by[0] + by[1] * by[1] + by[2] * by[2]).sqrt();
        // The nearest way out; and straight up, onto what it is in, if that is nearer or the only one.
        let mut out = self.pushed_out(&it, &depth, &first, false);
        if out.is_none_or(|by| by[0] != 0.0 || by[2] != 0.0) {
            let up = self.pushed_out(&it, &depth, &first, true);
            out = match (out, up) {
                (Some(out), Some(up)) => Some(if far(up) <= far(out) { up } else { out }),
                (out, up) => out.or(up),
            };
        }
        match out {
            Some(by) => Ok(PlacementTransform { pos: [0, 1, 2].map(|a| tf.pos[a] + by[a]), ..tf }),
            None => {
                let name = self.element_name(id);
                Err(self.no_room(&name, &it, first))
            }
        }
    }

    /// Whether the thing called `name`, its solid `shape`, has room at `tf`, where it is not yet: none of it is in
    /// anything, but a foot in the ground it stands on. Asked of the ground as one `size` tall has it, who puts it
    /// there: finer, the lawn's bumps are in all that is small. `Err`: why not, as of what is set down.
    pub fn room_for_new(&mut self, name: &str, shape: &Shape, tf: PlacementTransform, size: f32) -> Result<(), String> {
        let _span = tracing::info_span!("room_for_new").entered();
        let it = Solid { pts: shape.skin.iter().map(|&p| tf.local_to_world_point(p)).collect(), radii: vec![0.0; shape.skin.len()], span: shape.span * tf.scale, seen: size, but: Except::default() };
        let stop = it.stop();
        let (field, who) = self.solid_distances(&it.pts, it.size(), it.span + 4.0 * stop, &it.but, &[]);
        let mut deep: Vec<usize> = (0..field.len()).filter(|&k| -field[k] > stop).collect();
        deep.sort_by(|&a, &b| field[a].total_cmp(&field[b]).then(a.cmp(&b)));
        let tall = shape.tall * tf.scale;
        let low = if shape.rooted { tf.pos[1] } else { it.pts.iter().map(|p| p[1]).fold(f32::INFINITY, f32::least) };
        let foot = (FOOT * tall).most(BUMPS * size);
        let deepest = if shape.rooted { f32::INFINITY } else { (DEEP * tall).most(BUMPS * size) };
        for k in deep {
            let ground = match &who[k] {
                Node::Element(e) => self.find(*e).is_some_and(|pl| self.is_sdf_element(pl)),
                what => *what == Node::Terrain,
            };
            let [x, y, z] = [0, 1, 2].map(|a| it.pts[k][a] - tf.pos[a]);
            if ground && -field[k] <= deepest && y + tf.pos[1] - low <= SLOPE * (x * x + z * z).sqrt() + foot {
                continue;
            }
            return Err(self.no_room(name, &it, Deepest { into: -field[k], at: it.pts[k], what: who[k].clone() }));
        }
        Ok(())
    }

    /// How far `it`, as deep in things as `depth` and `first` say, is to be moved to be in nothing: pushed
    /// out of each the nearest way, or straight `up`. `None`: it does not come out, or something is in the
    /// way.
    fn pushed_out(&mut self, it: &Solid, depth: &[f32], first: &Deepest, up: bool) -> Option<[f32; 3]> {
        let mut by = [0.0f32; 3];
        let (mut into, mut at) = (first.into, first.at);
        for _ in 0..PUSHES {
            let along = if up {
                [0.0, 1.0, 0.0]
            } else {
                let out = self.way_out_of(it, at);
                let level = (out[0] * out[0] + out[2] * out[2]).sqrt();
                if out[1] >= LEVEL {
                    [0.0, 1.0, 0.0]
                } else if out[1] > -LEVEL && level > 0.0 {
                    [out[0] / level, 0.0, out[2] / level]
                } else {
                    return None;
                }
            };
            let push = into + it.stop();
            by = [0, 1, 2].map(|a| by[a] + along[a] * push);
            if by[1] > RAISED * it.span || (by[0] * by[0] + by[2] * by[2]).sqrt() > ASIDE * it.span {
                return None;
            }
            let deepest = self.depths_of(it, by).1?;
            if deepest.into <= it.stop() {
                return self.goes_free(it, by, depth, first.into).then_some(by);
            }
            (into, at) = (deepest.into, deepest.at);
        }
        None
    }

    /// How deep each ball of `it`, moved `by`, is in something solid (less than nought: how far it is
    /// from it), and where that is deepest.
    fn depths_of(&mut self, it: &Solid, by: [f32; 3]) -> (Vec<f32>, Option<Deepest>) {
        let pts = it.moved(by);
        // Signed: the fields, every placed element's exact solid and the areas' objects (a scene
        // element's meshes alone say how far, not whether it is in them).
        let (field, who) = self.solid_distances(&pts, it.size(), it.span + 4.0 * it.stop(), &it.but, &[]);
        let depth: Vec<f32> = field.iter().zip(&it.radii).map(|(d, r)| r - d).collect();
        let k = (0..depth.len()).fold(None, |best: Option<usize>, k| if best.is_none_or(|b| depth[k] > depth[b]) { Some(k) } else { best });
        let deepest = k.map(|k| Deepest { into: depth[k], at: pts[k], what: who[k].clone() });
        (depth, deepest)
    }

    /// The way out of what is solid at `at`, of length one: where its distances grow the most.
    fn way_out_of(&mut self, it: &Solid, at: [f32; 3]) -> [f32; 3] {
        let (size, eps) = (it.size(), it.stop());
        let probes: Vec<[f32; 3]> = (0..6)
            .map(|k| {
                let mut p = at;
                p[k / 2] += if k % 2 == 0 { eps } else { -eps };
                p
            })
            .collect();
        let (d, _) = self.solid_distances(&probes, size, 8.0 * eps, &it.but, &[]);
        let g = [d[0] - d[1], d[2] - d[3], d[4] - d[5]];
        let l = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
        if l > 1e-3 * eps { g.map(|c| c / l) } else { [0.0, 1.0, 0.0] }
    }

    /// Whether most of what is clear of `it`, as deep in things as `depth` says, meets nothing on the
    /// straight way `by`, and none of it goes deeper into anything than `held`, how deep it was held in
    /// something: a little of it may graze what the rest is in, not go through a ceiling because most of
    /// it is outside.
    fn goes_free(&mut self, it: &Solid, by: [f32; 3], depth: &[f32], held: f32) -> bool {
        let stop = it.stop();
        let length = (by[0] * by[0] + by[1] * by[1] + by[2] * by[2]).sqrt();
        let along = by.map(|c| c / length.most(1e-9));
        // Each from as far as it is known to be clear: asked again there, until it is there or in something.
        let mut going: Vec<(usize, f32)> = (0..depth.len()).filter(|&k| depth[k] <= stop).map(|k| (k, (-depth[k]).most(stop))).collect();
        let all = going.len();
        let mut met = vec![false; depth.len()];
        going.retain(|(_, t)| *t < length);
        while !going.is_empty() {
            let pts: Vec<[f32; 3]> = going.iter().map(|&(k, t)| [0, 1, 2].map(|a| it.pts[k][a] + along[a] * t)).collect();
            let (field, _) = self.solid_distances(&pts, it.size(), length, &it.but, &[]);
            let mut next = Vec::with_capacity(going.len());
            for (&(k, t), d) in going.iter().zip(&field) {
                let gap = d - it.radii[k];
                if gap < -(held + stop) {
                    return false;
                }
                met[k] |= gap < -stop;
                let t = t + gap.abs().most(stop);
                if t < length {
                    next.push((k, t));
                }
            }
            going = next;
        }
        let met = met.into_iter().filter(|m| *m).count();
        (all - met) as f32 >= FREE * all as f32
    }

    /// Why there is no room for the thing called `name` as `it` is: how high the place is and how tall it is,
    /// if that is why; else what it would be in, and how deep.
    fn no_room(&mut self, name: &str, it: &Solid, deepest: Deepest) -> String {
        let (lo, hi) = bounds(&it.pts);
        let tall = hi[1] - lo[1];
        // From where it was to stand, or its middle: up to what is over it and down to what is under.
        let foot = [0.5 * (lo[0] + hi[0]), lo[1], 0.5 * (lo[2] + hi[2])];
        if let Some(high) = [0.5, 0.25, 0.1].into_iter().find_map(|k| self.headroom([foot[0], foot[1] + k * tall, foot[2]], it, tall))
            && high < tall
        {
            return format!("no room for {name} there: {} high, it needs {}", length(high), length(tall));
        }
        let what = match deepest.what {
            Node::Element(other) => self.element_name(other),
            _ => "the ground".into(),
        };
        format!("no room for {name} there: it would be {} deep in {what}", length(deepest.into))
    }

    /// How high it is at `at`, from what is under it to what is over it, if it is in the open and
    /// both are within `far`.
    fn headroom(&mut self, at: [f32; 3], it: &Solid, far: f32) -> Option<f32> {
        let least = (0.002 * it.span).most(1e-5);
        let mut to = |way: f32| -> Option<f32> {
            let mut t = 0.0;
            while t <= far {
                let (d, _) = self.solid_distances(&[[at[0], at[1] + way * t, at[2]]], it.size(), far, &it.but, &[]);
                if d[0] <= least {
                    return (t > 0.0).then_some(t);
                }
                t += d[0];
            }
            None
        };
        Some(to(1.0)? + to(-1.0)?)
    }
}
