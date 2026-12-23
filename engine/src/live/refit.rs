//! Fitting again (`WORLD_PLAN.md`, phase I): an element that fills an opening (`fills`, with where
//! the opening was measured) is held to it again when a change reaches it. The opening is measured
//! anew; an element placed with its site's params is given the new site's, where the new site is,
//! and made again, its carving kept where it was made (undone with the change); then it is held to
//! the opening (`fit::cavity_fit`) and, if it no longer fits, the triggering edit is refused.

use crate::cut::{local_edit_to_world, world_edit_to_local};
use crate::edit::Edit;
use crate::Region;
use crate::fit::cavity_fit;
use crate::graph::{Data, Kind, Node, Opening};
use crate::scene::{Combined, SceneWorld};
use crate::site::{SiteContext, SiteProbe};

use super::World;
use super::history::WorldAction;

/// How far beyond an element a change may be and still reach the opening it fills, in heights of
/// whoever measured it.
const REACH: f32 = 0.5;

impl World {
    /// Each element filling an opening `edit` reached, fitted to it again: an error refuses the entire edit.
    pub(super) fn refit_openings(&mut self, edit: &Edit) -> Result<(), String> {
        let (lo, hi) = edit.influence_bounds();
        let fills: Vec<(u32, Opening)> = self
            .graph
            .of_kind(Kind::Fills)
            .filter_map(|r| match (r.from, r.data) {
                (Node::Element(id), Data::Opening(o)) => Some((id, o)),
                _ => None,
            })
            .collect();
        for (id, o) in fills {
            let (blo, bhi) = self.world_box(id).ok_or_else(|| format!("cannot locate fitted element #{id}"))?;
            let pad = REACH * o.size;
            if !(0..3).all(|a| hi[a] >= blo[a] - pad && lo[a] <= bhi[a] + pad) {
                continue;
            }
            let before = self.find(id).cloned().ok_or_else(|| format!("missing fitted element #{id}"))?;
            let element = self.catalog.get_or_load(&before.module).map_err(|e| format!("cannot refit #{id}: {e:#}"))?;
            let name = self.element_name(id);
            let strokes = self.edits.len();
            let after = self.without(&[id], |region, without| {
                let probe = SiteProbe { target: o.target, normal: o.normal, from: None, size: o.size };
                let site = match SiteContext::measure(&mut Combined { region: &mut *region, world: without }, &probe) {
                    Ok(site) if site.cavity.is_some() => site,
                    Ok(_) => return Err(format!("{name} fills no opening now: there is none where it was")),
                    Err(e) => return Err(format!("{name}: its opening could not be measured again: {e:#}")),
                };
                // Made for its site's params, it is made again for the site as it is now, where it is
                // now. What was carved into it stays where it was made (I2: a hole through the door is
                // still a hole): each of its strokes, in its new frame, after the stroke that changed
                // the opening, so that stroke does not cut it too. A stroke that cannot be carried so
                // leaves it as it was.
                let mut after = before.clone();
                if element.definition.forms.is_empty() && !before.params.is_empty() && before.clips.is_empty() {
                    after.params = site.params();
                    after.set_transform(site.frame);
                    let (old, new) = (before.transform(), after.transform());
                    let carried: Option<Vec<Edit>> = before
                        .local_edits
                        .iter()
                        .map(|e| {
                            let moved = world_edit_to_local(&local_edit_to_world(e, old), new);
                            moved.validate().ok().map(|()| moved)
                        })
                        .collect();
                    let edits = carried.ok_or_else(|| format!("{name} cannot carry its carving into the new opening"))?;
                    after.promoted = (!edits.is_empty()).then_some(strokes);
                    after.local_edits = edits;
                }
                match cavity_fit(region, without, &site, &element, after.seed, &after.params, after.transform()) {
                    Ok(Ok(_)) => Ok(after),
                    Ok(Err(why)) => Err(format!("{name} no longer fits its opening: {why}")),
                    Err(e) => Err(format!("{name}: it could not be held to its opening: {e:#}")),
                }
            })?;
            if after != before {
                self.restore_placed(after.clone());
                if self.find(id) != Some(&after) {
                    return Err(format!("could not rebuild {name}"));
                }
                self.history.push(WorldAction::Refit { before, after });
            }
        }
        Ok(())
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
