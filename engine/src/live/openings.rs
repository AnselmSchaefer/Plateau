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

    /// What `look` says of the ground as it was before `who` built or placed anything, with all that
    /// others made; without what only stands on it.
    pub(crate) fn before<T>(&mut self, who: &str, look: impl FnOnce(&mut dyn Region) -> T) -> T {
        let log = &self.region.log;
        let theirs: Vec<bool> = self.edit_authors.iter().map(|a| a.as_deref() == Some(who)).collect();
        let is_theirs = |i: usize| theirs.get(i).copied().unwrap_or(false);
        let edits: Vec<_> = log.edits.edits().iter().enumerate().filter(|(i, _)| !is_theirs(*i)).map(|(_, e)| *e).collect();
        let elements = log.sdf_elements.iter().filter(|e| !e.placed.is_promoted() && self.owner_of(e.placed.id) != Some(who)).cloned().map(|mut e| {
            e.placed.after_edits -= (0..e.placed.after_edits).filter(|&i| is_theirs(i)).count();
            e
        }).collect();
        let Ok(edits) = crate::edit::EditLog::from_edits(edits) else { return look(&mut self.region) };
        let bare = crate::compose::ComposedLog::new_with_water(std::sync::Arc::new(edits), elements, log.water.clone(), log.revision());
        let kept = std::mem::replace(&mut self.region.log, std::sync::Arc::new(bare));
        let seen = look(&mut self.region);
        self.region.log = kept;
        seen
    }
}
