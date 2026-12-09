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
use plateau_engine::compose::{Composed, ComposedLog};
use plateau_engine::live::Invalidation;
use plateau_engine::picture::colour;
use plateau_engine::scatter::{Kind, Placed, Scatters};
use plateau_engine::spent::Spent;
use plateau_engine::{MeshData, Wasm, rings};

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

/// Chunk mesh built off-thread and ready to upload into Bevy `Assets<Mesh>` on the main thread.
struct BuiltChunk {
    mesh: Option<(Mesh, usize)>,
    spent: Spent,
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
    todo: Vec<Key>,
    making: HashMap<Key, u64>,
    composed: Arc<ComposedLog>,
    /// The finest level of the viewer the chunks are shaded and scattered for
    /// (`chunk::make_scattered`).
    shade: i32,
    stop: bool,
}

struct Queue {
    jobs: Mutex<Jobs>,
    more: Condvar,
}

struct Done {
    key: Key,
    revision: u64,
    shade: i32,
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
}

#[derive(Resource)]
pub struct Chunks {
    queue: Arc<Queue>,
    done: Mutex<Receiver<Done>>,
    known: HashMap<Key, Known>,
    /// Cached chunks invalidated by SDF edits/elements that need rebuilding to at least `min_revision`.
    /// Their old mesh stays visible until the rebuilt mesh arrives, preventing flicker.
    stale: HashMap<Key, u64>,
    /// Completed rebuilds for invalidated chunks held until every visible chunk of the same
    /// edit/undo is ready, so `Shown -> Empty` despawns and `Empty -> Shown` spawns commit
    /// atomically in the same frame (preventing 1-frame rectangular sky holes).
    pending_stale: HashMap<Key, Done>,
    stale_wait_frames: u32,
    composed_rev: u64,
    rings: rings::Rings,
    /// The finest level of the viewer every chunk is shaded for: when it changes (the viewer grew
    /// or shrank), the chunks are made again for it, each shown as it was until then.
    shade: i32,
    wanted_order: Vec<Key>,
    wanted: HashSet<Key>,
    later: HashSet<Key>,
    shown: HashSet<Key>,
    /// Keys currently marked `Visibility::Visible` on the GPU, so `place()` is O(visible) instead
    /// of scanning all `MOST_KEPT` cached chunks every frame.
    active_shown: HashSet<Key>,
    /// Keys whose material was non-opaque last frame so they get reset to `opaque` once done fading.
    non_opaque: HashSet<Key>,
    fading_in: HashMap<Key, f32>,
    fading_out: HashMap<Key, f32>,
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
            jobs: Mutex::new(Jobs { todo: Vec::new(), making: HashMap::new(), composed: drawn(&composed), shade: rings::COARSEST, stop: false }),
            more: Condvar::new(),
        });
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
        let in_flight: Vec<Key> = {
            let mut jobs = self.queue.jobs.lock().unwrap();
            jobs.composed = drawn(&composed);
            jobs.making
                .iter()
                .filter(|&(&k, &r)| r < rev && inv.affects(k))
                .map(|(&k, _)| k)
                .collect()
        };
        for (&key, known) in &self.known {
            if known.revision() < rev && inv.affects(key) {
                self.stale.insert(key, rev);
            }
        }
        for key in in_flight {
            self.stale.insert(key, rev);
        }
        self.pending_stale.retain(|&key, done| {
            if done.revision < rev && inv.affects(key) {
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
            self.shade = shade;
            self.queue.jobs.lock().unwrap().shade = shade;
            for &key in self.known.keys() {
                self.stale.insert(key, self.composed_rev);
            }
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
        let middles_before = self.rings.middles().clone();
        let look_dot = look[0] * self.last_look[0] + look[1] * self.last_look[1] + look[2] * self.last_look[2];
        let need_reprioritize = (self.counts.waiting > 0 || self.counts.ahead > 0) && look_dot < 0.96;
        let maybe_rings_changed = self.choose_dirty || shade != self.last_finest || open != self.last_open || ahead_sig != self.last_ahead || need_reprioritize || {
            let middle_of_body = [eye[0], eye[1] - 0.45 * size as f64, eye[2]];
            (shade..=rings::COARSEST).any(|level| {
                let Some(&m) = middles_before.get(&level) else { return true };
                let between = 2.0 * 2f64.powi(level) * chunk::CELLS as f64;
                let ideal = [middle_of_body[0] / between - 1.5, middle_of_body[1] / between, middle_of_body[2] / between - 1.5];
                (0..3).any(|a| (ideal[a] - m[a] as f64).abs() > 0.5 + rings::LAG)
            })
        };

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
            let mut wanted = self.rings.wanted_open(eye, size, open);
            order(&mut wanted, eye);
            let middles_changed = *self.rings.middles() != middles_before || shade != self.last_finest || open != self.last_open || self.choose_dirty;
            if middles_changed {
                self.wanted = wanted.iter().copied().collect();
                wanted_changed = true;
            }
            self.wanted_order = wanted;

            let mut later_vec = Vec::new();
            for &(e, s, o) in ahead {
                let mut keys: Vec<Key> = self.rings.clone().wanted_open(e, s, o).into_iter().filter(|k| !self.wanted.contains(k)).collect();
                order(&mut keys, e);
                later_vec.extend(keys);
            }
            self.later = later_vec.iter().copied().collect();

            {
                let mut jobs = self.queue.jobs.lock().unwrap();
                let making = &jobs.making;
                let mut seen = HashSet::new();
                let needs = |k: &Key| -> bool {
                    if let Some(&need_rev) = self.stale.get(k) {
                        making.get(k).is_none_or(|&r| r < need_rev)
                    } else if self.pending_stale.contains_key(k) {
                        false
                    } else {
                        !self.known.contains_key(k) && !making.contains_key(k)
                    }
                };
                let mut todo: Vec<Key> = Vec::new();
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
        let mut spawned_this_frame: Vec<(Key, Entity)> = Vec::new();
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
            if done.shade != self.shade {
                self.stale.insert(done.key, self.composed_rev);
                self.choose_dirty = true;
                if !self.known.contains_key(&done.key) {
                    ready_to_apply.push(done);
                }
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
            // Chunks whose ring inner radius lies past the directional shadow cascade range
            // (`level >= 2` at person scale ≈ 192 m, or `shade + 8` at tiny scale ≈ 6 m) skip
            // shadow casting to save hundreds of thousands of shadow-pass vertices per frame.
            let far_no_shadow = done.key.level >= (self.shade + 8).min(2);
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
                        *cur_tris = triangles;
                        *wanted = self.frame;
                        *revision = done.revision;
                    } else {
                        let o = done.key.origin();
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
                    }
                }
                Err(why) => {
                    error!("chunk {:?} could not be made: {why}", done.key);
                    if let Some(Known::Shown { entity: old_entity, triangles: old_tris, .. }) = self.known.insert(done.key, Known::Empty { wanted: self.frame, revision: done.revision }) {
                        self.kept_triangles = self.kept_triangles.saturating_sub(old_tris);
                        commands.entity(old_entity).despawn();
                        self.active_shown.remove(&done.key);
                    }
                }
            }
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
                let (shown, h) = self.rings.shown(&self.wanted_order, &|k| self.known.contains_key(&k) && !fresh.contains(&k));
                holes = h;
                self.shown = shown.into_iter().collect();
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
                            if matches!(self.known.get(&k), Some(Known::Shown { .. })) {
                                self.fading_out.insert(k, 0.0);
                            }
                        }
                    }
                    if any_replaced {
                        for &k in &self.shown {
                            if !prev_shown.contains(&k) && matches!(self.known.get(&k), Some(Known::Shown { .. })) {
                                self.fading_in.insert(k, 0.0);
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
                let mut old_shown: Vec<(u64, Key)> = self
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
                let mut old: Vec<(u64, Key)> = self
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
            let mut counts = Counts { made: c.made, slowest: c.slowest, total: c.total, longest: c.longest, spent: c.spent, holes, ..Counts::default() };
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

    pub fn clear_made(&mut self) {
        (self.counts.made, self.counts.slowest, self.counts.total, self.counts.longest) = (0, Duration::ZERO, Duration::ZERO, Duration::ZERO);
        self.counts.spent = Spent::default();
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
        let mut to_hide: Vec<Key> = Vec::new();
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
        let mut next_non_opaque: HashSet<Key> = HashSet::with_capacity(self.fading_in.len() + self.fading_out.len());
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
                    let o = key.origin();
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
        let (key, log, shade) = {
            let mut jobs = queue.jobs.lock().unwrap();
            loop {
                if jobs.stop {
                    return;
                }
                if let Some(key) = jobs.todo.pop() {
                    let log = jobs.composed.clone();
                    jobs.making.insert(key, log.revision());
                    break (key, log, jobs.shade);
                }
                jobs = queue.more.wait(jobs).unwrap();
            }
        };
        let revision = log.revision();
        let started = Instant::now();
        let voxel = key.voxel() as f32;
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
            chunk::make_scattered(c, key, shade, scatters, Some(&log))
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
        if tell.send(Done { key, revision, shade, made: made.map_err(|e| format!("{e:#}")), took: started.elapsed() }).is_err() {
            return;
        }
    }
}

/// What the chunks draw of `composed`: all but promoted elements, which draw themselves carved
/// (`plateau_engine::carved`), so a sculpted tree looks as it did before it was sculpted.
fn drawn(composed: &Arc<ComposedLog>) -> Arc<ComposedLog> {
    if composed.sdf_elements.iter().any(|e| e.placed.is_promoted()) { Arc::new(composed.without_promoted()) } else { composed.clone() }
}

/// Classifies each triangle of a `MeshData` as `(winding_flipped, is_open_ribbon)`:
/// - `winding_flipped`: true when geometric normal opposes declared outward vertex normal (e.g.
///   clockwise `MeshBuilder::ellipsoid`).
/// - `is_open_ribbon`: true when the triangle borders an open boundary edge (1-sided blade/petal)
///   and needs a back-face twin under backface culling.
pub(crate) fn classify_mesh_tris(m: &MeshData) -> Vec<(bool, bool)> {
    let tris = m.indices.as_chunks::<3>().0;
    let mut edge_counts: HashMap<(u32, u32), u32> = HashMap::with_capacity(tris.len() * 2);
    for tri in tris {
        for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            *edge_counts.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    tris.iter()
        .map(|tri| {
            let v0 = &m.vertices[tri[0] as usize];
            let v1 = &m.vertices[tri[1] as usize];
            let v2 = &m.vertices[tri[2] as usize];
            let e1 = [v1.pos[0] - v0.pos[0], v1.pos[1] - v0.pos[1], v1.pos[2] - v0.pos[2]];
            let e2 = [v2.pos[0] - v0.pos[0], v2.pos[1] - v0.pos[1], v2.pos[2] - v0.pos[2]];
            let gn = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
            let an = [v0.normal[0] + v1.normal[0] + v2.normal[0], v0.normal[1] + v1.normal[1] + v2.normal[1], v0.normal[2] + v1.normal[2] + v2.normal[2]];
            let flip = gn[0] * an[0] + gn[1] * an[1] + gn[2] * an[2] < 0.0;
            let has_open_edge = [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])]
                .iter()
                .any(|&(a, b)| edge_counts.get(&(a.min(b), a.max(b))).copied().unwrap_or(0) == 1);
            // Only true flat thin ribbons (grass blades, leaves, petals — all 3 vertex normals
            // nearly parallel) need back-face twins; uncapped cylinders/stems (`sweep_tube`) have
            // radial normals around the ring and stay single-sided.
            let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let n0 = Vec3::from_array(v0.normal).normalize_or(Vec3::Y).to_array();
            let n1 = Vec3::from_array(v1.normal).normalize_or(Vec3::Y).to_array();
            let n2 = Vec3::from_array(v2.normal).normalize_or(Vec3::Y).to_array();
            let flat_ribbon = has_open_edge && dot(n0, n1) > 0.85 && dot(n0, n2) > 0.85;
            (flip, flat_ribbon)
        })
        .collect()
}

fn to_bevy_with_scatter(mesh: chunk::Mesh, placed: &[Placed], kinds: &[Kind], voxel: f32) -> (Mesh, usize) {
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

    if !placed.is_empty() {
        let meta: Vec<(Vec<(bool, bool)>, Vec<u32>, Vec<bool>)> = kinds
            .iter()
            .map(|k| {
                let m = &k.scatter.mesh;
                let mut flags = classify_mesh_tris(m);
                let mut open_vert = vec![false; m.vertices.len()];
                for (tri, (_, open)) in m.indices.as_chunks::<3>().0.iter().zip(flags.iter_mut()) {
                    if *open {
                        // At person scale (`voxel >= 0.0625`), flat upward-facing petals (e.g.
                        // 7 cm daisies viewed from 1.7 m eye height) are never seen from below;
                        // skipping their back-face twins saves ~30-40% of scatter triangles while
                        // tiny-world chunks (`voxel < 0.0625`) keep full two-sided petals.
                        if voxel >= 0.0625 {
                            let n0 = m.vertices[tri[0] as usize].normal;
                            let n1 = m.vertices[tri[1] as usize].normal;
                            let n2 = m.vertices[tri[2] as usize].normal;
                            let ny = n0[1] + n1[1] + n2[1];
                            let nx = n0[0] + n1[0] + n2[0];
                            let nz = n0[2] + n1[2] + n2[2];
                            let len = (nx * nx + ny * ny + nz * nz).sqrt();
                            if len > 1e-6 && ny > 0.75 * len {
                                *open = false;
                                continue;
                            }
                        }
                        open_vert[tri[0] as usize] = true;
                        open_vert[tri[1] as usize] = true;
                        open_vert[tri[2] as usize] = true;
                    }
                }
                let mut back_map = vec![u32::MAX; m.vertices.len()];
                let mut next = 0u32;
                for (i, &is_open) in open_vert.iter().enumerate() {
                    if is_open {
                        back_map[i] = next;
                        next += 1;
                    }
                }
                (flags, back_map, open_vert)
            })
            .collect();
        let foliage_voxel = -(voxel.max(1e-4));
        let rotate = |q: [f32; 4], v: [f32; 3]| -> [f32; 3] {
            let [x, y, z, w] = q;
            let t = [2.0 * (y * v[2] - z * v[1]), 2.0 * (z * v[0] - x * v[2]), 2.0 * (x * v[1] - y * v[0])];
            [v[0] + w * t[0] + (y * t[2] - z * t[1]), v[1] + w * t[1] + (z * t[0] - x * t[2]), v[2] + w * t[2] + (x * t[1] - y * t[0])]
        };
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
            let (flags, back_map, open_vert) = &meta[p.kind as usize];
            let front_base = positions.len() as u32;
            for (i, v) in m.vertices.iter().enumerate() {
                let r = rotate(p.rot, v.pos.map(|c| c * p.scale));
                positions.push([p.pos[0] + r[0], p.pos[1] + r[1], p.pos[2] + r[2]]);
                normals.push(rotate(p.rot, v.normal));
                let [cr, cg, cb] = colour(v.material);
                let t = v.tint.map(|c| c as f32 / 255.0);
                colours.push([cr * p.open * t[0], cg * p.open * t[1], cb * p.open * t[2], 1.0]);
                uvs.push(properties(v.material));
                which.push([v.material as u8 as f32, if open_vert[i] { foliage_voxel } else { voxel }]);
            }
            let back_base = positions.len() as u32;
            for (i, &is_open) in open_vert.iter().enumerate() {
                if !is_open {
                    continue;
                }
                let src = front_base as usize + i;
                positions.push(positions[src]);
                let n = normals[src];
                normals.push([-n[0], -n[1], -n[2]]);
                colours.push(colours[src]);
                uvs.push(uvs[src]);
                which.push([which[src][0], foliage_voxel]);
            }
            for (tri, &(flip, open)) in m.indices.as_chunks::<3>().0.iter().zip(flags) {
                let (a, b, c) = if flip { (tri[0], tri[2], tri[1]) } else { (tri[0], tri[1], tri[2]) };
                indices.extend_from_slice(&[front_base + a, front_base + b, front_base + c]);
                if open {
                    indices.extend_from_slice(&[
                        back_base + back_map[a as usize],
                        back_base + back_map[c as usize],
                        back_base + back_map[b as usize],
                    ]);
                }
            }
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
