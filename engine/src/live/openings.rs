//! The world without some of its elements: what is under one that hangs, what an opening is measured by, and what is to fill it
//! judged by. (What fills an opening is made for it once, when it is placed, and keeps its shape: the
//! opening made wider leaves it a door in a wider opening, `docs/FIX_PLAN.md`, G40.)

use crate::Region;
use crate::compose::PlacementTransform;
use crate::hanging::Ground;
use crate::math::Exact;
use crate::scene::SceneWorld;

use super::World;

impl World {
    /// How high the ground is where what hangs of the element `id` may lie, its element standing as
    /// each of `at` (where it falls from, and where to): what the terrain's layer has there, without
    /// the element itself (`hang::Ground`; only for how it is shown).
    pub fn ground_under(&mut self, id: u32, hung: &[crate::hanging::Hung], at: &[PlacementTransform]) -> Option<Ground> {
        let boxes: Vec<_> = at.iter().filter_map(|tf| crate::hanging::reach(hung, *tf)).collect();
        let lo = [0, 1, 2].map(|a| boxes.iter().map(|b| b.0[a]).fold(f32::INFINITY, f32::least));
        let hi = [0, 1, 2].map(|a| boxes.iter().map(|b| b.1[a]).fold(f32::NEG_INFINITY, f32::most));
        if boxes.is_empty() {
            return None;
        }
        let size = self.viewer_size;
        let bare = self.composed_without(&[id]);
        let kept = std::mem::replace(&mut self.region.log, bare);
        let ground = Ground::under(&mut self.region, lo, hi, size);
        self.region.log = kept;
        ground.ok()
    }

    /// What `look` says of the world as if the elements `ids` were not there, in the scene nor, if a
    /// stroke promoted one, in the SDF: what an opening is measured by, and what fills it judged by.
    pub(crate) fn without<T>(&mut self, ids: &[u32], look: impl FnOnce(&mut dyn Region, &SceneWorld) -> T) -> T {
        if ids.is_empty() {
            return look(&mut self.region, &self.scene);
        }
        let mut scene = self.scene.clone();
        ids.iter().for_each(|&id| scene.remove_layer(id));
        let bare = self.composed_without(ids);
        let kept = std::mem::replace(&mut self.region.log, bare);
        let seen = look(&mut self.region, &scene);
        self.region.log = kept;
        seen
    }
}
