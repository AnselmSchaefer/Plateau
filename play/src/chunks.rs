//! The area's surface about the player, made off the frame (POC_PLAN.md, steps 2, 7, and 8):
//! `6×4×6` rings about the body (where one looks changes none of them), frustum-prioritized chunk
//! streaming, complementary 4×4 Bayer dithered LOD cross-fades, and live targeted chunk
//! invalidation for scale-stamped SDF edits & placed SDF `.wasm` elements with zero-flicker
//! in-place mesh swaps.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use bevy::asset::RenderAssetUsages;
use bevy::log::info_span;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use plateau_engine::atlas::{Atlas, CompiledAtlas};
use plateau_engine::chunk::{self, Key};
use plateau_engine::compose::{Composed, ComposedLog, quat_rotate};
use plateau_engine::live::Invalidation;
use plateau_engine::lost::Finer;
use plateau_engine::picture::colour;
use plateau_engine::scatter::{Kind, Placed, Scatters};
use plateau_engine::spent::Spent;
use plateau_engine::{Material, Wasm, rings};

use crate::sides::Sides;
use crate::surface::{FADE_SECONDS, Materials, SurfaceMaterial, properties};

const MOST_KEPT: usize = 12_000;
/// Cap total triangles kept alive in GPU mesh slabs across cached (off-screen) chunks so exploring
/// vast landscapes or multi-tile worlds never exhausts VRAM or triggers giant slab-resize stalls.
const MOST_KEPT_TRIANGLES: usize = 6_000_000;
/// Maximum *meshed* (`Shown`) chunk uploads applied to Bevy `Assets<Mesh>` per frame. `Empty`
/// chunks require zero GPU work and drain freely (up to `MOST_DRAIN_A_FRAME`) so bursty tiny-world
/// walking never starves real terrain chunks behind empty air chunks.
const MOST_A_FRAME: usize = 48;
const MOST_DRAIN_A_FRAME: usize = 512;
/// How often a chunk that could not be made is tried before it is let be.
const MOST_TRIES: u32 = 3;

/// Chunk mesh built off-thread and ready to upload into Bevy `Assets<Mesh>` on the main thread.
struct BuiltChunk {
    mesh: Option<(Mesh, usize)>,
    spent: Spent,
}

/// A chunk as made for one viewer: where it is, and the finest level of the viewer it is shaded
/// for (`chunk::make_scattered`). The two sizes a size change goes between keep their own, so the
/// chunks of the size gone to are made beside those shown, and shown at once (phase W).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Slot {
    key: Key,
    shade: i32,
}

enum Known {
    Empty {
        wanted: u64,
        revision: u64,
    },
    Shown {
        entity: Entity,
        triangles: usize,
        wanted: u64,
        revision: u64,
    },
}

impl Known {
    fn revision(&self) -> u64 {
        match *self {
            Known::Empty { revision, .. } | Known::Shown { revision, .. } => revision,
        }
    }

    fn wanted(&self) -> u64 {
        match *self {
            Known::Empty { wanted, .. } | Known::Shown { wanted, .. } => wanted,
        }
    }
}

struct Jobs {
    todo: Vec<Slot>,
    making: HashMap<Slot, u64>,
    composed: Arc<ComposedLog>,
    stop: bool,
}

struct Queue {
    jobs: Mutex<Jobs>,
    more: Condvar,
    /// What chunks made of finer ones are made of (`plateau_engine::lost`).
    finer: Finer,
}

struct Done {
    key: Slot,
    revision: u64,
    made: Result<BuiltChunk, String>,
    took: Duration,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub shown: usize,
    pub empty: usize,
    pub waiting: usize,
    pub holes: usize,
    pub ahead: usize,
    pub triangles: usize,
    pub longest: Duration,
    pub made: usize,
    pub slowest: Duration,
    pub total: Duration,
    /// Where the chunks made spent their time (`plateau_engine::spent`).
    pub spent: Spent,
    /// Chunks that came to be drawn in another's place, or whose mesh was made again while drawn,
    /// since the counts were cleared (`Chunks::clear_made`): what a size change is to keep to
    /// one swap of the whole (phase W).
    pub swapped: usize,
}

#[derive(Resource)]
pub struct Chunks {
    queue: Arc<Queue>,
    done: Mutex<Receiver<Done>>,
    known: HashMap<Slot, Known>,
    /// Cached chunks invalidated by SDF edits/elements that need rebuilding to at least `min_revision`.
    /// Their old mesh stays visible until the rebuilt mesh arrives, preventing flicker.
    stale: HashMap<Slot, u64>,
    /// Completed rebuilds for invalidated chunks held until every visible chunk of the same
    /// edit/undo is ready, so `Shown -> Empty` despawns and `Empty -> Shown` spawns commit
    /// atomically in the same frame (preventing 1-frame rectangular sky holes).
    pending_stale: HashMap<Slot, Done>,
    stale_wait_frames: u32,
    /// How often each chunk that could not be made has been tried (`MOST_TRIES`).
    failed: HashMap<Slot, u32>,
    composed_rev: u64,
    rings: rings::Rings,
    /// The finest level of the viewer the chunks shown are shaded for. When it changes (the viewer
    /// grew or shrank) those of the new viewer are shown in place of the others, which are kept
    /// (made for that viewer ahead, `update`'s `ahead`, they are all there at once: phase W).
    shade: i32,
    wanted_order: Vec<Slot>,
    wanted: HashSet<Slot>,
    later: HashSet<Slot>,
    shown: HashSet<Slot>,
    /// Keys currently marked `Visibility::Visible` on the GPU, so `place()` is O(visible) instead
    /// of scanning all `MOST_KEPT` cached chunks every frame.
    active_shown: HashSet<Slot>,
    /// Keys whose material was non-opaque last frame so they get reset to `opaque` once done fading.
    non_opaque: HashSet<Slot>,
    fading_in: HashMap<Slot, f32>,
    fading_out: HashMap<Slot, f32>,
    /// Cached state for skipping redundant `chunks_choose` / `chunks_show` / `chunks_place` work.
    last_open: i32,
    last_finest: i32,
    last_look: [f64; 3],
    last_ahead: Vec<([i64; 3], i32, i32)>,
    choose_dirty: bool,
    show_dirty: bool,
    place_dirty: bool,
    /// Cached camera origin & scale from last `place()` call to skip redundant transform writes.
    last_origin: [f64; 3],
    last_scale: f64,
    /// Total triangles currently kept alive across all `Known::Shown` chunks in GPU mesh slabs.
    kept_triangles: usize,
    frame: u64,
    pub materials: Materials,
    pub counts: Counts,
    /// Whether the world lies on a landscape, drawn far off past the chunks (`far`).
    pub far: bool,
}

impl Chunks {
    /// The space the chunks last wanted fill (`rings::Rings::reach`).
    pub fn reach(&self) -> Option<([f64; 3], [f64; 3])> {
        self.rings.reach()
    }
}

impl Chunks {
    pub fn new(atlas: Arc<CompiledAtlas>, composed: Arc<ComposedLog>, materials: Materials, scatters: Arc<Scatters>) -> Chunks {
        let queue = Arc::new(Queue {
            jobs: Mutex::new(Jobs { todo: Vec::new(), making: HashMap::new(), composed: drawn(&composed), stop: false }),
            more: Condvar::new(),
            finer: Finer::default(),
        });
        queue.finer.changed(composed.revision(), &|_, _| true);
        let (tell, done) = channel();
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).saturating_sub(2).max(1);
        for k in 0..threads {
            let (queue, tell, atlas, scatters) = (queue.clone(), tell.clone(), atlas.clone(), scatters.clone());
            std::thread::Builder::new().name(format!("chunks {k}")).spawn(move || work(&queue, &tell, &atlas, &scatters)).expect("a thread to make chunks");
        }
        // On a landscape every tile of it is drawn: those made, and the wilderness (phase T).
        let far = atlas.land().is_some();
        let mut tiles = atlas.tile_coords();
        if let Some(land) = atlas.land() {
            let r = land.landscape.spec.reach;
            tiles.extend((-r..r).flat_map(|gz| (-r..r).map(move |gx| [gx, gz])));
        }
        tiles.sort_unstable();
        tiles.dedup();
        Chunks {
            queue,
            done: Mutex::new(done),
            known: HashMap::new(),
            stale: HashMap::new(),
            pending_stale: HashMap::new(),
            stale_wait_frames: 0,
            failed: HashMap::new(),
            composed_rev: 0,
            rings: rings::Rings::with_tiles(tiles),
            shade: rings::COARSEST,
            wanted_order: Vec::new(),
            wanted: HashSet::new(),
            later: HashSet::new(),
            shown: HashSet::new(),
            active_shown: HashSet::new(),
            non_opaque: HashSet::new(),
            fading_in: HashMap::new(),
            fading_out: HashMap::new(),
            last_open: i32::MIN,
            last_finest: i32::MIN,
            last_look: [0.0; 3],
            last_ahead: Vec::new(),
            choose_dirty: true,
            show_dirty: true,
            place_dirty: true,
            last_origin: [f64::NAN; 3],
            last_scale: f64::NAN,
            kept_triangles: 0,
            frame: 0,
            materials,
            counts: Counts::default(),
            far,
        }
    }

    /// Publishes an updated `ComposedLog` snapshot to worker threads and invalidates affected chunks
    /// (both cached in `known` and currently in-flight in `jobs.making` so stale builds never
    /// overwrite or leave permanent holes).
    pub fn set_composed(&mut self, composed: Arc<ComposedLog>, inv: &Invalidation) {
        let rev = composed.revision();
        self.composed_rev = rev;
        let in_flight: Vec<Slot> = {
            let mut jobs = self.queue.jobs.lock().unwrap();
            self.queue.finer.changed(rev, &|key, shade| inv.affects(key, shade));
            jobs.composed = drawn(&composed);
            jobs.making
                .iter()
                .filter(|&(&k, &r)| r < rev && inv.affects(k.key, k.shade))
                .map(|(&k, _)| k)
                .collect()
        };
        for (&key, known) in &self.known {
            if known.revision() < rev && inv.affects(key.key, key.shade) {
                self.stale.insert(key, rev);
            }
        }
        for key in in_flight {
            self.stale.insert(key, rev);
        }
        self.pending_stale.retain(|&key, done| {
            if done.revision < rev && inv.affects(key.key, key.shade) {
                self.stale.insert(key, rev);
                false
            } else {
                true
            }
        });
        self.stale_wait_frames = 0;
        self.choose_dirty = true;
        self.show_dirty = true;
        self.place_dirty = true;
        self.queue.more.notify_all();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        eye: [f64; 3],
        origin: [f64; 3],
        look: [f64; 3],
        size: f32,
        scale: f64,
        open: i32,
        ahead: &[([f64; 3], f32, i32)],
        dt: f32,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
    ) {
        self.frame += 1;
        let shade = rings::finest(size);
        if shade != self.shade {
            // The chunks of the new viewer are shown in place of the others, all at once where
            // they were made ahead; the others are kept, to be shown again when it changes back.
            self.shade = shade;
            self.choose_dirty = true;
            self.show_dirty = true;
            self.place_dirty = true;
        }

        // Quantize `ahead` targets to half-finest-chunk cells so sub-millimetre jitter doesn't
        // re-run `chunks_choose` every frame.
        let ahead_sig: Vec<([i64; 3], i32, i32)> = ahead
            .iter()
            .map(|&(e, s, o)| {
                let f = rings::finest(s);
                let step = 2f64.powi(f) * chunk::CELLS as f64 * 0.5;
                ([0, 1, 2].map(|a| (e[a] / step).floor() as i64), f, o)
            })
            .collect();

        // Check whether the lagged ring blocks would change before allocating `wanted`.
        let blocks_before = self.rings.blocks().clone();
        let look_dot = look[0] * self.last_look[0] + look[1] * self.last_look[1] + look[2] * self.last_look[2];
        let need_reprioritize = (self.counts.waiting > 0 || self.counts.ahead > 0) && look_dot < 0.96;
        let maybe_rings_changed = self.choose_dirty
            || shade != self.last_finest
            || open != self.last_open
            || ahead_sig != self.last_ahead
            || need_reprioritize
            || self.rings.would_change(eye, size);

        let mut wanted_changed = false;
        if maybe_rings_changed {
            let choosing = info_span!("chunks_choose").entered();
            let order = |keys: &mut Vec<Key>, eye: [f64; 3]| {
                let score = |k: &Key| -> (u8, i32, f64) {
                    let m = k.middle();
                    let (dx, dy, dz) = (m[0] - eye[0], m[1] - eye[1], m[2] - eye[2]);
                    let len = (dx * dx + dy * dy + dz * dz).sqrt();
                    let dist = len / k.side();
                    let cos = if len > 1e-6 { (dx * look[0] + dy * look[1] + dz * look[2]) / len } else { 1.0 };
                    let bucket = if dist < 1.3 || cos > 0.25 {
                        0
                    } else if cos > -0.2 {
                        1
                    } else {
                        2
                    };
                    (bucket, k.level, dist)
                };
                let mut scored: Vec<((u8, i32, f64), Key)> = keys.iter().map(|k| (score(k), *k)).collect();
                scored.sort_unstable_by(|(a, ka), (b, kb)| {
                    a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2)).then(ka.at.cmp(&kb.at)).then(ka.asked.cmp(&kb.asked))
                });
                keys.clear();
                keys.extend(scored.into_iter().map(|(_, k)| k));
            };
            let mut keys = self.rings.wanted_open(eye, size, open);
            order(&mut keys, eye);
            let wanted: Vec<Slot> = keys.into_iter().map(|key| Slot { key, shade }).collect();
            let blocks_changed = *self.rings.blocks() != blocks_before || shade != self.last_finest || open != self.last_open || self.choose_dirty;
            if blocks_changed {
                self.wanted = wanted.iter().copied().collect();
                wanted_changed = true;
            }
            self.wanted_order = wanted;

            let mut later_vec = Vec::new();
            for &(e, s, o) in ahead {
                let shade = rings::finest(s);
                let mut keys: Vec<Key> = self.rings.clone().wanted_open(e, s, o).into_iter().filter(|&key| !self.wanted.contains(&Slot { key, shade })).collect();
                order(&mut keys, e);
                later_vec.extend(keys.into_iter().map(|key| Slot { key, shade }));
            }
            self.later = later_vec.iter().copied().collect();

            {
                let mut jobs = self.queue.jobs.lock().unwrap();
                let making = &jobs.making;
                let mut seen = HashSet::new();
                let needs = |k: &Slot| -> bool {
                    if let Some(&need_rev) = self.stale.get(k) {
                        making.get(k).is_none_or(|&r| r < need_rev)
                    } else if self.pending_stale.contains_key(k) {
                        false
                    } else {
                        !self.known.contains_key(k) && !making.contains_key(k)
                    }
                };
                let mut todo: Vec<Slot> = Vec::new();
                for k in &self.wanted_order {
                    if self.stale.contains_key(k) && needs(k) && seen.insert(*k) {
                        todo.push(*k);
                    }
                }
                for k in self.wanted_order.iter().chain(&later_vec) {
                    if needs(k) && seen.insert(*k) {
                        todo.push(*k);
                    }
                }
                jobs.todo = todo.into_iter().rev().collect();
                if !jobs.todo.is_empty() {
                    self.queue.more.notify_all();
                }
            }
            self.last_open = open;
            self.last_finest = shade;
            self.last_look = look;
            self.last_ahead = ahead_sig;
            self.choose_dirty = false;
            drop(choosing);
        }

        let taking = info_span!("chunks_take").entered();
        let mut fresh = HashSet::new();
        let mut spawned_this_frame: Vec<(Slot, Entity)> = Vec::new();
        let mut made: Vec<Done> = Vec::new();
        {
            let rx = self.done.lock().unwrap();
            let mut meshed_taken = 0usize;
            while made.len() < MOST_DRAIN_A_FRAME && meshed_taken < MOST_A_FRAME {
                let Ok(done) = rx.try_recv() else { break };
                if matches!(done.made, Ok(BuiltChunk { mesh: Some(_), .. })) {
                    meshed_taken += 1;
                }
                made.push(done);
            }
        }
        let any_made = !made.is_empty();
        let mut ready_to_apply: Vec<Done> = Vec::with_capacity(made.len());
        if any_made {
            let mut jobs = self.queue.jobs.lock().unwrap();
            for done in &made {
                if jobs.making.get(&done.key).is_some_and(|&r| r <= done.revision) {
                    jobs.making.remove(&done.key);
                }
            }
            drop(jobs);
        }
        for done in made {
            self.counts.made += 1;
            self.counts.slowest = self.counts.slowest.max(done.took);
            self.counts.total += done.took;
            if let Ok(m) = &done.made {
                self.counts.spent += m.spent;
            }

            if self.known.get(&done.key).is_some_and(|k| k.revision() > done.revision) {
                continue;
            }
            let was_stale = if let Some(&need) = self.stale.get(&done.key) {
                if done.revision >= need {
                    self.stale.remove(&done.key);
                    true
                } else if self.known.contains_key(&done.key) {
                    continue;
                } else {
                    false
                }
            } else {
                false
            };

            if was_stale && self.known.contains_key(&done.key) {
                self.pending_stale.insert(done.key, done);
            } else {
                ready_to_apply.push(done);
            }
        }

        if !self.pending_stale.is_empty() {
            let any_wanted_stale = self.wanted.iter().any(|k| self.stale.contains_key(k));
            if !any_wanted_stale || self.stale_wait_frames >= 8 {
                ready_to_apply.extend(self.pending_stale.drain().map(|(_, d)| d));
                self.stale_wait_frames = 0;
            } else {
                self.stale_wait_frames += 1;
            }
        }

        let any_applied = !ready_to_apply.is_empty();
        for done in ready_to_apply {
            let was_known = self.known.contains_key(&done.key);
            let far_no_shadow = !casts_shadow(done.key.key.level, done.key.shade);
            let drawn_now = self.shown.contains(&done.key);
            match done.made {
                Ok(BuiltChunk { mesh: Some((bevy_mesh, triangles)), .. }) => {
                    let handle = meshes.add(bevy_mesh);
                    if let Some(Known::Shown { entity, triangles: cur_tris, wanted, revision }) = self.known.get_mut(&done.key) {
                        let mut ec = commands.entity(*entity);
                        ec.insert(Mesh3d(handle));
                        if far_no_shadow {
                            ec.insert(bevy::light::NotShadowCaster);
                        } else {
                            ec.remove::<bevy::light::NotShadowCaster>();
                        }
                        self.kept_triangles = self.kept_triangles.saturating_sub(*cur_tris) + triangles;
                        self.counts.swapped += drawn_now as usize;
                        *cur_tris = triangles;
                        *wanted = self.frame;
                        *revision = done.revision;
                    } else {
                        let o = done.key.key.origin();
                        let tf = Transform {
                            translation: Vec3::new(
                                ((o[0] - origin[0]) * scale) as f32,
                                ((o[1] - origin[1]) * scale) as f32,
                                ((o[2] - origin[2]) * scale) as f32,
                            ),
                            scale: Vec3::splat(scale as f32),
                            ..default()
                        };
                        let mut ec = commands.spawn((Mesh3d(handle), MeshMaterial3d(self.materials.opaque.clone()), tf, Visibility::Hidden));
                        if far_no_shadow {
                            ec.insert(bevy::light::NotShadowCaster);
                        }
                        let entity = ec.id();
                        if !was_known {
                            fresh.insert(done.key);
                        } else {
                            self.counts.swapped += drawn_now as usize;
                            spawned_this_frame.push((done.key, entity));
                        }
                        self.kept_triangles += triangles;
                        self.known.insert(done.key, Known::Shown { entity, triangles, wanted: self.frame, revision: done.revision });
                    }
                }
                Ok(BuiltChunk { mesh: None, .. }) => {
                    if let Some(Known::Shown { entity: old_entity, triangles: old_tris, .. }) = self.known.insert(done.key, Known::Empty { wanted: self.frame, revision: done.revision }) {
                        self.kept_triangles = self.kept_triangles.saturating_sub(old_tris);
                        commands.entity(old_entity).despawn();
                        self.active_shown.remove(&done.key);
                        self.counts.swapped += drawn_now as usize;
                    }
                }
                Err(why) => {
                    // Tried again a few times, for what it lacked may have passed; meanwhile what
                    // was shown there stays. Then let be, or the world would never be whole.
                    let tries = self.failed.entry(done.key).or_insert(0);
                    *tries += 1;
                    error!("chunk {:?} could not be made ({tries} of {MOST_TRIES}): {why}", done.key);
                    if *tries < MOST_TRIES {
                        if was_known {
                            self.stale.insert(done.key, self.composed_rev);
                        }
                        self.choose_dirty = true;
                        continue;
                    }
                    self.failed.remove(&done.key);
                    match self.known.get_mut(&done.key) {
                        Some(Known::Empty { revision, .. } | Known::Shown { revision, .. }) => *revision = done.revision,
                        None => {
                            self.known.insert(done.key, Known::Empty { wanted: self.frame, revision: done.revision });
                        }
                    }
                    continue;
                }
            }
            self.failed.remove(&done.key);
            if was_known {
                self.fading_in.remove(&done.key);
                self.fading_out.remove(&done.key);
            }
        }
        drop(taking);

        let need_show = wanted_changed || any_applied || self.show_dirty || !fresh.is_empty();
        let has_fades = !self.fading_in.is_empty() || !self.fading_out.is_empty();
        let mut holes = self.counts.holes;
        if need_show || has_fades {
            self.place_dirty = true;
            let showing = info_span!("chunks_show").entered();
            if need_show {
                let prev_shown = std::mem::take(&mut self.shown);
                let keys: Vec<Key> = self.wanted_order.iter().map(|s| s.key).collect();
                let (shown, h) = self.rings.shown(&keys, &|key| {
                    let slot = Slot { key, shade };
                    self.known.contains_key(&slot) && !fresh.contains(&slot)
                });
                holes = h;
                self.shown = shown.into_iter().map(|key| Slot { key, shade }).collect();
                for (key, entity) in spawned_this_frame {
                    if self.shown.contains(&key) {
                        commands.entity(entity).insert(Visibility::Visible);
                        self.active_shown.insert(key);
                    }
                }
                if !prev_shown.is_empty() {
                    let mut any_replaced = false;
                    for &k in &prev_shown {
                        if !self.shown.contains(&k) {
                            any_replaced = true;
                            if let Some(&Known::Shown { entity, .. }) = self.known.get(&k) {
                                self.fading_in.remove(&k);
                                self.fading_out.insert(k, 0.0);
                                // Exclude outgoing fading chunks from the shadow pass on CPU
                                // (Bevy skips fragment shaders in opaque shadow passes when
                                // `MAY_DISCARD` is unset), so outgoing terrain can never cast
                                // solid shadows onto incoming chunks during a cross-fade.
                                commands.entity(entity).insert(bevy::light::NotShadowCaster);
                            }
                        }
                    }
                    for &k in &self.shown {
                        if !prev_shown.contains(&k)
                            && let Some(&Known::Shown { entity, .. }) = self.known.get(&k)
                        {
                            if casts_shadow(k.key.level, k.shade) {
                                commands.entity(entity).remove::<bevy::light::NotShadowCaster>();
                            }
                            if any_replaced {
                                self.fading_out.remove(&k);
                                self.fading_in.insert(k, 0.0);
                                self.counts.swapped += 1;
                            }
                        }
                    }
                }
                // `fresh` chunks were excluded this frame so their first spawn becomes visible next frame.
                self.show_dirty = !fresh.is_empty();
            }

            let step = if FADE_SECONDS > 0.0 { dt / FADE_SECONDS } else { 1.0 };
            self.fading_in.retain(|k, t| {
                *t += step;
                *t < 1.0 && self.shown.contains(k)
            });
            self.fading_out.retain(|k, t| {
                *t += step;
                *t < 1.0 && !self.shown.contains(k)
            });
            drop(showing);
        }

        if wanted_changed || any_applied || any_made || need_show || self.known.len() > MOST_KEPT || self.kept_triangles > MOST_KEPT_TRIANGLES {
            let _evicting = info_span!("chunks_evict", known = self.known.len(), kept_tris = self.kept_triangles).entered();
            // First free GPU triangle slabs by evicting only off-screen `Shown` chunks (oldest first),
            // leaving zero-GPU-cost `Empty` air/solid cache entries untouched.
            if self.kept_triangles > MOST_KEPT_TRIANGLES {
                let mut old_shown: Vec<(u64, Slot)> = self
                    .known
                    .iter()
                    .filter_map(|(k, known)| {
                        if let Known::Shown { wanted, .. } = known
                            && !self.wanted.contains(k)
                            && !self.shown.contains(k)
                            && !self.fading_out.contains_key(k)
                            && !self.later.contains(k)
                        {
                            Some((*wanted, *k))
                        } else {
                            None
                        }
                    })
                    .collect();
                old_shown.sort_unstable();
                let target_tris = MOST_KEPT_TRIANGLES * 2 / 3;
                for (_, key) in old_shown {
                    if self.kept_triangles <= target_tris {
                        break;
                    }
                    self.stale.remove(&key);
                    self.pending_stale.remove(&key);
                    self.active_shown.remove(&key);
                    self.non_opaque.remove(&key);
                    if let Some(Known::Shown { entity, triangles, .. }) = self.known.remove(&key) {
                        self.kept_triangles = self.kept_triangles.saturating_sub(triangles);
                        commands.entity(entity).despawn();
                    }
                }
            }
            if self.known.len() > MOST_KEPT {
                let mut old: Vec<(u64, Slot)> = self
                    .known
                    .iter()
                    .filter(|(k, _)| !self.wanted.contains(k) && !self.shown.contains(k) && !self.fading_out.contains_key(k) && !self.later.contains(k))
                    .map(|(k, known)| (known.wanted(), *k))
                    .collect();
                old.sort_unstable();
                let target_known = MOST_KEPT * 2 / 3;
                for (_, key) in old {
                    if self.known.len() <= target_known {
                        break;
                    }
                    self.stale.remove(&key);
                    self.pending_stale.remove(&key);
                    self.active_shown.remove(&key);
                    self.non_opaque.remove(&key);
                    if let Some(Known::Shown { entity, triangles, .. }) = self.known.remove(&key) {
                        self.kept_triangles = self.kept_triangles.saturating_sub(triangles);
                        commands.entity(entity).despawn();
                    }
                }
            }
            let c = self.counts;
            let mut counts =
                Counts { made: c.made, slowest: c.slowest, total: c.total, longest: c.longest, spent: c.spent, swapped: c.swapped, holes, ..Counts::default() };
            for key in &self.wanted {
                match self.known.get_mut(key) {
                    Some(Known::Shown { wanted, .. }) if !self.stale.contains_key(key) => {
                        *wanted = self.frame;
                        counts.shown += 1;
                    }
                    Some(Known::Empty { wanted, .. }) if !self.stale.contains_key(key) => {
                        *wanted = self.frame;
                        counts.empty += 1;
                    }
                    _ => counts.waiting += 1,
                }
            }
            counts.ahead = self.later.iter().filter(|k| !self.known.contains_key(k) || self.stale.contains_key(k)).count();
            for key in self.shown.iter().chain(&self.later) {
                match self.known.get_mut(key) {
                    Some(Known::Shown { triangles, wanted, .. }) => {
                        *wanted = self.frame;
                        if self.shown.contains(key) {
                            counts.triangles += *triangles;
                        }
                    }
                    Some(Known::Empty { wanted, .. }) => {
                        *wanted = self.frame;
                    }
                    None => {}
                }
            }
            self.counts = counts;
        }
    }

    /// Whether every chunk asked for ahead (`update`'s `ahead`) is made as it now is: before a size
    /// change begins, those of the size it goes to (phase W).
    pub fn gathered(&self) -> bool {
        self.later.iter().all(|k| self.known.contains_key(k) && !self.stale.contains_key(k))
    }

    pub fn clear_made(&mut self) {
        (self.counts.made, self.counts.slowest, self.counts.total, self.counts.longest) = (0, Duration::ZERO, Duration::ZERO, Duration::ZERO);
        self.counts.spent = Spent::default();
        self.counts.swapped = 0;
    }

    pub fn place<F: bevy::ecs::query::QueryFilter>(
        &mut self,
        eye: [f64; 3],
        scale: f64,
        transforms: &mut Query<(&mut Transform, &mut Visibility, Option<&mut MeshMaterial3d<SurfaceMaterial>>), F>,
    ) {
        let moved = eye != self.last_origin || scale != self.last_scale;
        if !moved && !self.place_dirty && self.non_opaque.is_empty() {
            return;
        }
        self.last_origin = eye;
        self.last_scale = scale;
        self.place_dirty = !self.fading_in.is_empty() || !self.fading_out.is_empty();

        // Hide any chunk that was visible last frame and is no longer in `shown` or `fading_out`.
        let mut to_hide: Vec<Slot> = Vec::new();
        for &key in &self.active_shown {
            if !self.shown.contains(&key) && !self.fading_out.contains_key(&key) {
                to_hide.push(key);
            }
        }
        for key in to_hide {
            self.active_shown.remove(&key);
            self.non_opaque.remove(&key);
            if let Some(&Known::Shown { entity, .. }) = self.known.get(&key)
                && let Ok((_, mut vis, _)) = transforms.get_mut(entity)
            {
                vis.set_if_neq(Visibility::Hidden);
            }
        }

        let s32 = Vec3::splat(scale as f32);
        let mut next_non_opaque: HashSet<Slot> = HashSet::with_capacity(self.fading_in.len() + self.fading_out.len());
        for &key in self.shown.iter().chain(self.fading_out.keys()) {
            let Some(&Known::Shown { entity, .. }) = self.known.get(&key) else { continue };
            let newly_visible = self.active_shown.insert(key);
            let in_t = self.fading_in.get(&key).copied();
            let out_t = self.fading_out.get(&key).copied();
            let fading = in_t.is_some() || out_t.is_some();
            if fading {
                next_non_opaque.insert(key);
            }
            let was_non_opaque = self.non_opaque.contains(&key);
            if moved || newly_visible || fading || was_non_opaque {
                let Ok((mut transform, mut visibility, material)) = transforms.get_mut(entity) else { continue };
                visibility.set_if_neq(Visibility::Visible);
                if moved || newly_visible {
                    let o = key.key.origin();
                    transform.translation = Vec3::new(((o[0] - eye[0]) * scale) as f32, ((o[1] - eye[1]) * scale) as f32, ((o[2] - eye[2]) * scale) as f32);
                    transform.scale = s32;
                }
                if let Some(mut mat) = material {
                    let target = if let Some(t) = out_t {
                        self.materials.outgoing(t)
                    } else if let Some(t) = in_t {
                        self.materials.incoming(t)
                    } else {
                        &self.materials.opaque
                    };
                    if mat.0 != *target {
                        mat.0 = target.clone();
                    }
                }
            }
        }
        self.non_opaque = next_non_opaque;
    }
}

impl Drop for Chunks {
    fn drop(&mut self) {
        self.queue.jobs.lock().unwrap().stop = true;
        self.queue.more.notify_all();
    }
}

/// How much less a chunk thread is given than the frame (Linux's niceness, 0 to 19). With as many
/// chunk threads as cores less two, besides Bevy's own, a frame's work waited its turn while they
/// made chunks: a tiny running had frames whose chunk work took 10 ms that took 0.5 ms otherwise,
/// in whichever part of it was running (traced, 2026-11-29). Lower, they take every core the frame
/// leaves, and yield it when the frame wants it.
const CHUNK_NICENESS: i32 = 10;

/// A chunk thread's own priority, lowered (`CHUNK_NICENESS`). On Linux `setpriority` with
/// `PRIO_PROCESS` and 0 is the calling thread's alone.
fn lower_priority() {
    #[cfg(target_os = "linux")]
    // SAFETY: changes this thread's scheduling niceness only; no memory is touched.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, CHUNK_NICENESS);
    }
}

fn work(queue: &Queue, tell: &Sender<Done>, atlas: &CompiledAtlas, scatters: &Scatters) {
    lower_priority();
    let mut composed: Option<Composed<Atlas<Wasm>, Arc<ComposedLog>>> = None;
    loop {
        let (key, log) = {
            let mut jobs = queue.jobs.lock().unwrap();
            loop {
                if jobs.stop {
                    return;
                }
                if let Some(key) = jobs.todo.pop() {
                    let log = jobs.composed.clone();
                    jobs.making.insert(key, log.revision());
                    break (key, log);
                }
                jobs = queue.more.wait(jobs).unwrap();
            }
        };
        let revision = log.revision();
        let started = Instant::now();
        let voxel = key.key.voxel() as f32;
        let made = match composed.as_mut() {
            Some(c) => {
                if c.log.revision() != revision {
                    c.log = log;
                    c.prune_instances();
                }
                Ok(c)
            }
            None => atlas.instantiate().map(|a| composed.insert(Composed::new(a, log))),
        }
        .and_then(|c| {
            let log = c.log.clone();
            chunk::make_scattered(c, key.key, key.shade, scatters, Some(&log), Some(&queue.finer))
        })
        .map(|made| {
            // Build a single backface-culled Bevy mesh off-thread: solid terrain stays single-sided,
            // while thin open-edge scattered ribbons (grass blades, petals) emit explicit back-to-back
            // triangles with flipped normals and negative `uv_b.y` for backlit sun translucency.
            let mesh = made.mesh.map(|m| to_bevy_with_scatter(m, &made.scattered, &made.scatter_kinds, voxel));
            BuiltChunk { mesh, spent: made.spent }
        });
        if made.is_err() {
            composed = None;
        }
        if tell.send(Done { key, revision, made: made.map_err(|e| format!("{e:#}")), took: started.elapsed() }).is_err() {
            return;
        }
    }
}

/// Whether a chunk of `level` can lie within the sun's shadow maps, for a viewer whose finest level
/// is `shade`; those that cannot are left out of them, which saves hundreds of thousands of vertices
/// a frame. A level begins one of its own chunks from the viewer at the nearest
/// (`rings::Rings::wanted_open`): level 3 at 256 m, beyond a person's shadows (to 240 m, `draw`),
/// and for the tiny, whose shadows reach 32 m, level `shade + 11` just there.
fn casts_shadow(level: i32, shade: i32) -> bool {
    level < (shade + 11).min(rings::COARSEST)
}

/// What the chunks draw of `composed`: all but promoted elements, which draw themselves carved
/// (`plateau_engine::carved`), so a sculpted tree looks as it did before it was sculpted.
fn drawn(composed: &Arc<ComposedLog>) -> Arc<ComposedLog> {
    if composed.sdf_elements.iter().any(|e| e.placed.is_promoted()) { Arc::new(composed.without_promoted()) } else { composed.clone() }
}

fn to_bevy_with_scatter(mesh: chunk::Mesh, placed: &[Placed], kinds: &[Kind], voxel: f32) -> (Mesh, usize) {
    let orig_verts = mesh.positions.len();
    let mut positions = mesh.positions;
    let mut normals = mesh.normals;
    let mut colours: Vec<[f32; 4]> = mesh
        .materials
        .iter()
        .zip(&mesh.open)
        .map(|(&m, &open)| {
            let [r, g, b] = colour(m);
            [r * open, g * open, b * open, 1.0]
        })
        .collect();
    let mut uvs: Vec<[f32; 2]> = mesh.materials.iter().map(|&m| properties(m)).collect();
    let mut which: Vec<[f32; 2]> = mesh.materials.iter().map(|&m| [m as u8 as f32, voxel]).collect();
    let mut indices = mesh.indices;

    // Auto-smooth sharp cross-material & hard geometric creases (wall-ground feet, pebble bases,
    // wood-grass junctions, sharp 90° edges/corners like gate jambs and bench edges): first flag
    // vertices shared by two faces meeting at > 70° (`dot < 0.35`, true geometric corners, leaving
    // smooth curves and single-face coping fascia bevels untouched), then split a crease vertex to
    // the triangle's face normal when (a) it sits on a cross-material crease, (b) the face diverges
    // sharply from the vertex normal (`dot < 0.58`), or (c) it sits on a flagged sharp geometric
    // crease and diverges by > 16° (`dot < 0.96`). Eliminates voxel-wide 45° shading smears along
    // 90° edges across coarse LOD levels.
    let mut first_fnorm: Vec<Option<[f32; 3]>> = vec![None; orig_verts];
    let mut sharp_edge = vec![false; orig_verts];
    for tri in indices.as_chunks::<3>().0 {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let [pa, pb, pc] = [positions[a], positions[b], positions[c]];
        let u = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
        let w = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
        let cx = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let len = (cx[0] * cx[0] + cx[1] * cx[1] + cx[2] * cx[2]).sqrt();
        if len <= 1e-12 {
            continue;
        }
        let fn_ = [cx[0] / len, cx[1] / len, cx[2] / len];
        // Ignore inward-facing chunk skirts whose geometric normal is perpendicular to their
        // surface vertex normals (`dot <= 0.25`); otherwise every chunk-boundary vertex would be
        // flagged as a hard 90° crease and notch smooth bevels (such as wall copings) at seams.
        if [a, b, c].iter().any(|&vi| fn_[0] * normals[vi][0] + fn_[1] * normals[vi][1] + fn_[2] * normals[vi][2] <= 0.25) {
            continue;
        }
        for vi in [a, b, c] {
            if let Some(f0) = first_fnorm[vi] {
                if f0[0] * fn_[0] + f0[1] * fn_[1] + f0[2] * fn_[2] < 0.35 {
                    sharp_edge[vi] = true;
                }
            } else {
                first_fnorm[vi] = Some(fn_);
            }
        }
    }

    let mut split_cache: HashMap<(u32, [i8; 3], u8), u32> = HashMap::new();
    for tri in indices.as_chunks_mut::<3>().0 {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let [pa, pb, pc] = [positions[a], positions[b], positions[c]];
        let u = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
        let w = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
        let cx = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let len = (cx[0] * cx[0] + cx[1] * cx[1] + cx[2] * cx[2]).sqrt();
        if len <= 1e-12 {
            continue;
        }
        let fnorm = [cx[0] / len, cx[1] / len, cx[2] / len];
        let dots = [a, b, c].map(|vi| {
            let n = normals[vi];
            fnorm[0] * n[0] + fnorm[1] * n[1] + fnorm[2] * n[2]
        });
        let maybe_crease = [0, 1, 2].map(|k| {
            let vi = [a, b, c][k];
            let hi = if vi < orig_verts && sharp_edge[vi] { 0.96 } else { 0.78 };
            dots[k] > 0.25 && dots[k] < hi
        });
        if !maybe_crease[0] && !maybe_crease[1] && !maybe_crease[2] {
            continue;
        }
        // Determine face material from non-crease vertices if they agree on one solid material.
        let mut face_mat: Option<Material> = None;
        let mut mixed = false;
        for (k, &vi) in [a, b, c].iter().enumerate() {
            if !maybe_crease[k] && vi < orig_verts {
                let m = mesh.materials[vi];
                if !m.is_solid() {
                    mixed = true;
                    break;
                }
                match face_mat {
                    None => face_mat = Some(m),
                    Some(prev) if prev != m => {
                        mixed = true;
                        break;
                    }
                    _ => {}
                }
            }
        }
        let face_mat = if mixed { None } else { face_mat };
        let qn = fnorm.map(|x| (x * 16.0).round().clamp(-16.0, 16.0) as i8);
        for (k, &vi) in [a, b, c].iter().enumerate() {
            if !maybe_crease[k] || vi >= orig_verts {
                continue;
            }
            let orig_mat = mesh.materials[vi];
            let cross_mat = face_mat.is_some_and(|fm| fm != orig_mat);
            let hard_angle = dots[k] < 0.58 || (sharp_edge[vi] && dots[k] < 0.96);
            if !cross_mat && !hard_angle {
                continue;
            }
            let mat = face_mat.unwrap_or(orig_mat);
            let key = (vi as u32, qn, mat as u8);
            let nv = *split_cache.entry(key).or_insert_with(|| {
                let id = positions.len() as u32;
                let open = mesh.open[vi];
                let [r, g, b] = colour(mat);
                positions.push(positions[vi]);
                normals.push(fnorm);
                colours.push([r * open, g * open, b * open, 1.0]);
                uvs.push(properties(mat));
                which.push([mat as u8 as f32, voxel]);
                id
            });
            tri[k] = nv;
        }
    }

    // The water's surface is seen from below too, by a diver.
    let water: Vec<u32> = indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|tri| tri.iter().any(|&i| (i as usize) < orig_verts && mesh.materials[i as usize] == Material::Water))
        .flatten()
        .copied()
        .collect();
    let mut under: HashMap<u32, u32> = HashMap::new();
    for tri in water.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(|i| {
            *under.entry(i).or_insert_with(|| {
                let i = i as usize;
                positions.push(positions[i]);
                normals.push(normals[i].map(|n| -n));
                colours.push(colours[i]);
                uvs.push(uvs[i]);
                which.push(which[i]);
                positions.len() as u32 - 1
            })
        });
        indices.extend([a, c, b]);
    }

    if !placed.is_empty() {
        let sides: Vec<Sides> = kinds
            .iter()
            .map(|k| {
                // At person scale (`voxel >= 0.0625`), flat upward-facing petals (e.g. 7 cm daisies
                // viewed from 1.7 m eye height) are never seen from below; skipping their back twins
                // saves ~30-40% of scatter triangles while tiny-world chunks (`voxel < 0.0625`) keep
                // full two-sided petals.
                Sides::seen(&k.scatter.mesh, |[nx, ny, nz]| {
                    let len = (nx * nx + ny * ny + nz * nz).sqrt();
                    voxel < 0.0625 || len <= 1e-6 || ny <= 0.75 * len
                })
            })
            .collect();
        let twinned: Vec<Vec<usize>> = sides.iter().map(Sides::twinned).collect();
        let foliage_voxel = -(voxel.max(1e-4));
        for p in placed {
            let Some(kind) = kinds.get(p.kind as usize) else { continue };
            // Skip near-sub-pixel scattered items in distant coarse rings: at ring inner radius
            // ~48×voxel, an item shorter than 0.20×voxel spans < ~2.5 px tall (and its flower head
            // < 0.6 px wide at 1080p). Keeps 7 cm daisies visible out to 24 m, 4 cm tiny grass
            // blades out to 24 m (1,400 tiny heights), 35 cm tussocks to 96 m, and reeds to 384 m.
            if kind.height < 0.20 * voxel {
                continue;
            }
            let m = &kind.scatter.mesh;
            let sides = &sides[p.kind as usize];
            let front_base = positions.len() as u32;
            for (i, v) in m.vertices.iter().enumerate() {
                let r = quat_rotate(p.rot, v.pos.map(|c| c * p.scale));
                positions.push([p.pos[0] + r[0], p.pos[1] + r[1], p.pos[2] + r[2]]);
                normals.push(quat_rotate(p.rot, v.normal));
                let [cr, cg, cb] = colour(v.material);
                let t = v.tint.map(|c| c as f32 / 255.0);
                // Its height above its foot, below nought, for a body near it to bow it by
                // (`surface.wesl`, `bent`); the ground's vertices have 1.
                colours.push([cr * p.open * t[0], cg * p.open * t[1], cb * p.open * t[2], -r[1].max(0.0)]);
                uvs.push(properties(v.material));
                which.push([v.material as u8 as f32, if sides.leaf[i] { foliage_voxel } else { voxel }]);
            }
            let back_base = positions.len() as u32;
            for &i in &twinned[p.kind as usize] {
                let src = front_base as usize + i;
                positions.push(positions[src]);
                normals.push(normals[src].map(|n| -n));
                colours.push(colours[src]);
                uvs.push(uvs[src]);
                which.push(which[src]);
            }
            sides.indices(m, front_base, back_base, false, &mut indices);
        }
    }

    let tris = indices.len() / 3;
    let mut out = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    out.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    out.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    out.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    out.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    // Which material, for its pattern, and the voxel (negative for thin foliage ribbons).
    out.insert_attribute(Mesh::ATTRIBUTE_UV_1, which);
    out.insert_indices(Indices::U32(indices));
    (out, tris)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    #[test]
    fn sharp_ninety_degree_edge_splits_normals_while_smooth_bevel_stays_smooth() {
        // Two perpendicular faces meeting along a shared 90° corner edge (v0, v1) whose vertex
        // normal is tilted 30° from +Z (`[-0.51, 0, 0.86]`, like a coarse gate jamb).
        let corner_n = [-0.51_f32, 0.0, 0.8602];
        let sharp_mesh = chunk::Mesh {
            positions: vec![
                [0.0, 0.0, 0.0], // v0 corner bottom
                [0.0, 1.0, 0.0], // v1 corner top
                [1.0, 0.0, 0.0], // v2 +Z face
                [1.0, 1.0, 0.0], // v3 +Z face
                [0.0, 0.0, -1.0], // v4 -X face
                [0.0, 1.0, -1.0], // v5 -X face
            ],
            normals: vec![corner_n, corner_n, [0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]],
            materials: vec![Material::Stone; 6],
            open: vec![1.0; 6],
            indices: vec![
                0, 2, 3, 0, 3, 1, // +Z face
                0, 1, 5, 0, 5, 4, // -X face
            ],
        };
        let (bevy_sharp, _) = to_bevy_with_scatter(sharp_mesh, &[], &[], 0.25);
        let Some(VertexAttributeValues::Float32x3(norms)) = bevy_sharp.attribute(Mesh::ATTRIBUTE_NORMAL) else {
            panic!("normals missing");
        };
        let Some(Indices::U32(idx)) = bevy_sharp.indices() else { panic!("indices missing") };
        // Every vertex of the +Z triangles must now have +Z normal (no 30° corner smear).
        for &i in &idx[0..6] {
            assert!(norms[i as usize][2] > 0.99, "+Z face vertex still smeared: {:?}", norms[i as usize]);
        }
        // Every vertex of the -X triangles must now have -X normal.
        for &i in &idx[6..12] {
            assert!(norms[i as usize][0] < -0.99, "-X face vertex still smeared: {:?}", norms[i as usize]);
        }

        // Single-face vertical coping fascia with intentional 45° bottom bevel normal (`v_hi`)
        // PLUS a perpendicular inward-facing chunk skirt sharing its boundary vertices must NOT
        // be split: skirts must never flag chunk-boundary vertices as sharp creases.
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let bevel_n = [0.0, -s, s];
        let top_n = [0.0, s, s];
        let fascia_mesh = chunk::Mesh {
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.2, 0.0],
                [0.0, 0.2, 0.0],
                [1.0, 0.0, -0.2], // skirt lowered along -Z from v1
                [1.0, 0.2, -0.2], // skirt lowered along -Z from v2
            ],
            normals: vec![bevel_n, bevel_n, top_n, top_n, bevel_n, top_n],
            materials: vec![Material::Stone; 6],
            open: vec![1.0; 6],
            indices: vec![
                0, 1, 2, 0, 2, 3, // smooth beveled surface quad
                1, 4, 5, 1, 5, 2, // 90° inward chunk skirt at x = 1
            ],
        };
        let (bevy_fascia, _) = to_bevy_with_scatter(fascia_mesh, &[], &[], 0.25);
        let Some(VertexAttributeValues::Float32x3(fnorms)) = bevy_fascia.attribute(Mesh::ATTRIBUTE_NORMAL) else {
            panic!("normals missing");
        };
        assert_eq!(fnorms.len(), 6, "smooth single-face coping fascia with skirt must not be split");
    }
}
