//! What of an element is fastened to what (hand test, R1; `region.wit`'s `fastening`).
//!
//! A `Scene` element is a bag of meshes, some solid. Cut, carved, felled and carried, it comes apart,
//! and only the element knows what of it hangs on what. So it says: each part that is not its **body**
//! (the solids that do not move) is fastened at a point inside a solid, stiffly, hanging or moving
//! (`Fixing`). The engine does the rest, for every element alike:
//!
//! - A part goes, whole, with the piece that keeps its point (`keep_parts`, asked by `cut::clip_scene`
//!   of the cut's planes): no strand of leaves is cut in two, and none stays in the air.
//! - Its point carved away, it is gone (`carve_parts`, `carve_moving`).
//! - What is fastened to a moving part goes where that goes.
//! - What hangs points down however its element lies (`hang`).
//! - What moves is a solid of its own, not of the body (`Scene::is_body`), carved in its own frame
//!   (`PartEdit`, `carve_moving`).

use std::collections::BTreeSet;
use std::ops::Range;

use wasmtime::bail;

use crate::carved::{Carver, Carving};
use crate::compose::{PartEdit, PlacementTransform};
use crate::edit::Edit;
use crate::math::Exact;
use crate::mesh_sdf::MeshSdf;
use crate::scene::instance_local_to_world;
use crate::{Answer, Fastening, Fixing, Instance, MeshData, Result, Scene};

impl MeshData {
    /// Whether it is a part its element's script moves, whole.
    pub fn moves(&self) -> bool {
        self.fastened.first().is_some_and(|f| f.how == Fixing::Moving)
    }

    /// Its parts, each with which of its indices it is.
    pub fn parts(&self) -> impl Iterator<Item = (&Fastening, Range<usize>)> {
        let ends = self.fastened.iter().skip(1).map(|f| f.first as usize).chain([self.indices.len()]);
        self.fastened.iter().zip(ends).map(|(f, end)| (f, f.first as usize..end))
    }

    /// The mesh with only its parts `kept` (in order), and only their vertices.
    pub(crate) fn with_parts(&self, kept: &[bool]) -> MeshData {
        let mut out = MeshData::default();
        let mut at = vec![u32::MAX; self.vertices.len()];
        for ((f, range), _) in self.parts().zip(kept).filter(|(_, k)| **k) {
            out.fastened.push(Fastening { first: out.indices.len() as u32, ..*f });
            for &i in &self.indices[range] {
                let new = &mut at[i as usize];
                if *new == u32::MAX {
                    *new = out.vertices.len() as u32;
                    out.vertices.push(self.vertices[i as usize]);
                }
                out.indices.push(*new);
            }
        }
        out
    }
}

impl Scene {
    /// Whether `inst` is a part the script moves.
    pub fn moves(&self, inst: &Instance) -> bool {
        self.meshes.get(inst.mesh as usize).is_some_and(MeshData::moves)
    }

    /// Whether `inst` is of the element's body: solid, and not moved by its script.
    pub fn is_body(&self, inst: &Instance) -> bool {
        inst.solid && !self.moves(inst)
    }

    /// Where the part nearest to `p` is fastened (to the body), as what is pointed at by a leaf.
    pub fn fastened_nearest(&self, p: [f32; 3]) -> Option<[f32; 3]> {
        let mut best: Option<(f32, [f32; 3])> = None;
        for inst in self.instances.iter().filter(|i| !i.solid) {
            let Some(mesh) = self.meshes.get(inst.mesh as usize) else { continue };
            for (f, range) in mesh.parts().filter(|(f, _)| f.to == 0) {
                for &i in &mesh.indices[range] {
                    let v = instance_local_to_world(mesh.vertices[i as usize].pos, inst);
                    let d = (0..3).map(|a| (v[a] - p[a]) * (v[a] - p[a])).sum::<f32>();
                    if best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, instance_local_to_world(f.at, inst)));
                    }
                }
            }
        }
        best.map(|(_, at)| at)
    }

    /// Whether `inst` is a solid part the script moves.
    pub fn is_moving_solid(&self, inst: &Instance) -> bool {
        inst.solid && self.moves(inst)
    }

    /// Where all there is of its parts is fastened: the same for two scenes of one element only if they
    /// have the same parts.
    pub(crate) fn fastenings(&self) -> Vec<(u32, [f32; 3])> {
        self.instances.iter().filter_map(|i| self.meshes.get(i.mesh as usize)).flat_map(|m| m.fastened.iter().map(|f| (f.to, f.at))).collect()
    }

    /// Whether an element may be this: it says of all that is not its body where it is fastened, to what
    /// it has. (Whether those points are in its solids is a law: `laws::fastened`.)
    pub fn check_fastened(&self) -> Result<()> {
        let mut moving = BTreeSet::new();
        for (k, inst) in self.instances.iter().enumerate() {
            let Some(mesh) = self.meshes.get(inst.mesh as usize).filter(|m| !m.indices.is_empty()) else { continue };
            if !inst.solid && mesh.fastened.is_empty() {
                bail!("instance {k} is not solid and does not say where it is fastened: begin each part of its mesh with `stiff`, `hanging` or `moving`");
            }
            if inst.solid && !mesh.fastened.is_empty() && !(mesh.fastened.len() == 1 && mesh.moves() && inst.id > 0) {
                bail!("instance {k} is solid and fastened: only one that moves is, once, with an id above 0; what else is solid is the element's body");
            }
            for f in &mesh.fastened {
                if f.to != 0 && !moving.contains(&f.to) {
                    bail!("a part of instance {k} is fastened to instance {}, which is no moving solid placed before it", f.to);
                }
            }
            if self.is_moving_solid(inst) {
                moving.insert(inst.id);
                if self.instances.iter().filter(|i| i.mesh == inst.mesh).count() > 1 {
                    bail!("instance {k} is solid and moves, and shares its mesh with another: give it one of its own, so that it can be carved alone");
                }
            }
        }
        Ok(())
    }

    /// The scene with only those of its parts whose point `keeps` (told the instance's number, the point
    /// in the scene's frame, and the instance it is fastened to). What is fastened to a moving part that
    /// is gone is gone. Its body, and what does not say, stay.
    pub fn keep_parts(&self, keeps: &dyn Fn(usize, [f32; 3], u32) -> bool) -> Scene {
        let (meshes, instances) = self.parts_kept(keeps);
        Scene { meshes, instances: instances.into_iter().flatten().collect(), lights: self.lights.clone() }
    }

    /// The meshes and instances of `keep_parts`, one for each instance of the scene (`None`: gone).
    pub(crate) fn parts_kept(&self, keeps: &dyn Fn(usize, [f32; 3], u32) -> bool) -> (Vec<MeshData>, Vec<Option<Instance>>) {
        let mut meshes = self.meshes.clone();
        let mut instances = Vec::with_capacity(self.instances.len());
        let mut moving = BTreeSet::new();
        // What each mesh was first kept as: another instance that keeps other parts has its own.
        let mut shown: Vec<Option<Vec<bool>>> = vec![None; self.meshes.len()];
        for (k, inst) in self.instances.iter().enumerate() {
            let Some(mesh) = self.meshes.get(inst.mesh as usize).filter(|m| !m.fastened.is_empty()) else {
                instances.push(Some(*inst));
                continue;
            };
            let kept: Vec<bool> = mesh.fastened.iter().map(|f| (f.to == 0 || moving.contains(&f.to)) && keeps(k, instance_local_to_world(f.at, inst), f.to)).collect();
            if !kept.contains(&true) {
                instances.push(None);
                continue;
            }
            if self.is_moving_solid(inst) {
                moving.insert(inst.id);
            }
            let slot = &mut shown[inst.mesh as usize];
            let mesh_index = match slot {
                Some(as_kept) if *as_kept == kept => inst.mesh,
                Some(_) => {
                    meshes.push(mesh.with_parts(&kept));
                    (meshes.len() - 1) as u32
                }
                None => {
                    if kept.contains(&false) {
                        meshes[inst.mesh as usize] = mesh.with_parts(&kept);
                    }
                    *slot = Some(kept);
                    inst.mesh
                }
            };
            instances.push(Some(Instance { mesh: mesh_index, ..*inst }));
        }
        (meshes, instances)
    }
}

/// Whether the point `at` of the solid `sdf` is left once `edits` have carved it.
fn left(sdf: &MeshSdf, edits: &[Edit], at: [f32; 3]) -> bool {
    let Some(a) = sdf.sample(at, f32::INFINITY) else { return true };
    // It is in the solid, by the law, but for a rounding.
    let within = Answer { distance: a.distance.least(-1e-4), ..a };
    edits.iter().fold(within, |a, e| e.apply(at, a)).distance <= 0.0
}

/// The frame a moving part's edits are kept in (`PartEdit`): where the instance `inst` is and how it is
/// turned, not its scale (which need not be the same each way).
pub fn part_frame(inst: &Instance) -> PlacementTransform {
    PlacementTransform::with_rot(inst.pos, inst.rot, 1.0)
}

/// The solid of the moving part `inst` of `scene`, alone in its own frame (`part_frame`), as a scene of
/// one body. `None` if it has no triangles.
pub fn part_alone(scene: &Scene, inst: &Instance) -> Option<(Scene, MeshSdf)> {
    let mut mesh = scene.meshes.get(inst.mesh as usize)?.clone();
    mesh.fastened.clear();
    for v in &mut mesh.vertices {
        v.pos = [0, 1, 2].map(|a| v.pos[a] * inst.scale[a]);
    }
    let alone = Instance { id: 0, mesh: 0, pos: [0.0; 3], rot: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], solid: true };
    let scene = Scene { meshes: vec![mesh], instances: vec![alone], lights: Vec::new() };
    let sdf = MeshSdf::from_solid_scene(&scene)?;
    Some((scene, sdf))
}

/// `scene` with its moving solids carved by `edits`, each in its own frame, and without what was
/// fastened where they are carved away: its mesh made again under the same number, so its script goes
/// on moving it. Carved away whole, it is gone. `None` if none of `edits` is on a part it has.
///
/// What this makes is walked into, not only seen: it hangs on `scene` and `edits` alone (a `Carver` of
/// its own, at its finest, for no eye).
pub fn carve_moving(scene: &Scene, edits: &[PartEdit]) -> Option<Scene> {
    let mut out = scene.clone();
    let mut carved = Vec::new();
    for inst in scene.instances.iter().filter(|i| scene.is_moving_solid(i)) {
        let own: Vec<Edit> = edits.iter().filter(|e| e.part == inst.id).map(|e| e.edit).collect();
        if own.is_empty() {
            continue;
        }
        let Some((alone, sdf)) = part_alone(scene, inst) else { continue };
        let sdf = std::sync::Arc::new(sdf);
        let carving = Carving { source: 0, sdf: sdf.clone(), clips: Vec::new(), edits: own };
        let made = Carver::new().carve(&alone, &carving);
        let mut mesh = made.instances.iter().find(|i| i.solid).map_or_else(MeshData::default, |i| made.meshes[i.mesh as usize].clone());
        for v in &mut mesh.vertices {
            v.pos = [0, 1, 2].map(|a| if inst.scale[a] == 0.0 { v.pos[a] } else { v.pos[a] / inst.scale[a] });
        }
        mesh.fastened.clone_from(&scene.meshes[inst.mesh as usize].fastened);
        let gone = mesh.indices.is_empty();
        out.meshes[inst.mesh as usize] = mesh;
        carved.push((*inst, sdf, carving.edits, gone));
    }
    if carved.is_empty() {
        return None;
    }
    let it = |id: u32| carved.iter().find(|(i, ..)| i.id == id);
    out = out.keep_parts(&|k, at, to| {
        let inst = &scene.instances[k];
        if scene.is_moving_solid(inst) {
            return it(inst.id).is_none_or(|(.., gone)| !gone);
        }
        it(to).is_none_or(|(part, sdf, edits, _)| left(sdf, edits, part_frame(part).world_to_local_point(at)))
    });
    Some(out)
}

/// `scene` without the parts whose points `edits` carved away of its body, whose solid is `sdf`; `None`
/// if none are.
pub fn carve_parts(scene: &Scene, sdf: &MeshSdf, edits: &[Edit]) -> Option<Scene> {
    if edits.is_empty() || scene.meshes.iter().all(|m| m.fastened.is_empty()) {
        return None;
    }
    let gone = std::cell::Cell::new(false);
    let out = scene.keep_parts(&|_, at, to| {
        let stays = to != 0 || left(sdf, edits, at);
        gone.set(gone.get() || !stays);
        stays
    });
    gone.get().then_some(out)
}
