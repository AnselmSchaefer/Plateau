//! An area's module in wasmtime, with the limits the engine keeps (POC_PLAN.md, "Running areas"):
//! fuel for each batch, a memory limit, no SIMD and no threads, NaNs left as the machine makes them
//! (the law `laws::nans_unseen` stands in for making them one). The engine writes the points and
//! reads the answers and the description as the canonical ABI lays out the types of
//! `plateau:region` (`sdk/wit/region.wit`, the one version the engine gives: `check::HOST`),
//! checking every pointer, length and number the area gives back.

pub mod life;

use wasmtime::error::Context;
use wasmtime::{Caller, Config, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc, format_err};

use crate::check::{self, HOST, MOST_MEMORY};
use crate::graph::{Cardinality, Declaration, KindName, Lasting, MOST_KINDS_A_MODULE, MOST_VALUES, OnCut};
use crate::{Affordances, Error, Gear, PartInput, PartKind, PartSpec, Parts, Answer, Borders, ClimbOffer, Command, ControlOffer, Description, Edge, ElementBounds, Fastening, Fixing, Inputs, Instance, FARTHEST, Light, Material, MeshData, Place, PlayerState, Region, Result, SMALLEST, Scatter, Scene, SeatOffer, Size, Vertex};

/// How a module is run.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Fuel for each point of a batch (a batch is given this times its points, and `FUEL_PER_CALL`),
    /// or none counted.
    pub fuel_per_sample: Option<u64>,
    pub memory: usize,
    /// Every NaN made the one NaN, so no machine's own NaNs can be seen. Off in play: it makes an
    /// area over three times slower (spike/RESULTS.md). The law `nans_unseen` stands in for it.
    pub canonical_nans: bool,
}

/// Fuel for a batch besides its points', for `describe` / `scene`, and per runtime `tick` / `interact`.
pub const FUEL_PER_CALL: u64 = 1_000_000;
pub const FUEL_TO_DESCRIBE: u64 = 100_000_000;
pub const FUEL_PER_TICK: u64 = 2_000_000;
/// The fuel one player's elements may spend between them in a tick before the rest of them wait for
/// the next (`ElementRuntime::tick_all`): no one's scripts slow the world for everyone else.
pub const FUEL_PER_PLAYER_TICK: u64 = 2_000_000;
/// What running a script is counted as besides its own fuel: told of the players, read from.
pub const FUEL_TO_ASK: u64 = 2_000;
/// Security caps for procedural scenes & runtime commands emitted by an untrusted `.wasm`.
pub const MOST_MESHES: usize = 256;
pub const MOST_VERTICES: usize = 200_000;
pub const MOST_INDICES: usize = 600_000;
/// How many parts an element's meshes may say of where they are fastened, in all.
pub const MOST_FASTENED: usize = 8_192;
pub const MOST_INSTANCES: usize = 16_384;
pub const MOST_LIGHTS: usize = 64;
pub const MOST_COMMANDS: usize = 256;
/// Maximum clamped magnitude for an `ApplyImpulse` verb (m/s).
pub const MAX_IMPULSE: f32 = 25.0;
/// The fastest an element may ask to `propel` itself (metres a second at scale 1), and turn
/// (radians a second): phase M.
pub const MOST_PROPEL: f32 = 8.0;
pub const MOST_TURN_RATE: f32 = 3.0;
/// The most numbers a placement may be given (`host.params`).
pub const MOST_PARAMS: usize = 64;
/// The most points in a batch: what a chunk's corner asks at once is well within it.
pub const MOST_POINTS: usize = 1 << 16;
/// The most places an area may name, and the longest name.
pub const MOST_PLACES: usize = 64;
pub const LONGEST_NAME: usize = 200;
/// How many heights an edge has: one a metre, both corners included.
pub const EDGE_HEIGHTS: usize = 65;

impl Default for Limits {
    fn default() -> Self {
        // The walled garden takes about 10 000 a point for the tiny (spike/RESULTS.md): room for
        // twenty times that, until the law "within its budget" (step 3) sets it.
        Limits { fuel_per_sample: Some(200_000), memory: MOST_MEMORY, canonical_nans: false }
    }
}

/// An area's module checked and compiled, ready to be instantiated: once for each thread that
/// samples it.
pub struct Compiled {
    module: Module,
    limits: Limits,
    /// Whether it opens what it is placed on (`opens`, phase S), once asked.
    opens: std::sync::OnceLock<bool>,
}

impl Compiled {
    /// Checks `bytes` (`check::check`, refused with its reasons) and compiles them.
    pub fn new(bytes: &[u8], limits: Limits) -> Result<Compiled> {
        if let Err(why) = check::check(bytes) {
            return Err(format_err!("the area's module is refused: {}", why.join("; ")));
        }
        let mut config = Config::new();
        config.consume_fuel(limits.fuel_per_sample.is_some());
        // The same results on every machine: nothing whose results differ from one processor to the
        // next. Threads are refused by building wasmtime without them. NaNs are left as the
        // machine makes them, unless asked: `nans_unseen` checks that the area never looks.
        config.cranelift_nan_canonicalization(limits.canonical_nans);
        config.wasm_relaxed_simd(false);
        config.wasm_simd(false);
        let engine = Engine::new(&config)?;
        let module = Module::new(&engine, bytes)?;
        Ok(Compiled { module, limits, opens: std::sync::OnceLock::new() })
    }

    /// Whether an element of it takes away from what it is placed on (its `opens`, WORLD_PLAN.md phase S), asked once at its middle (whatever its params: the
    /// interface says it must not depend on them). A module that cannot be asked opens nothing.
    pub fn opens(&self) -> bool {
        *self.opens.get_or_init(|| {
            if self.module.get_export("opens").is_none() {
                return false;
            }
            let mut out = Vec::new();
            self.instantiate(1).and_then(|mut w| w.opens(&[[0.0; 3]], 1.7, &mut out)).unwrap_or(false)
        })
    }

    /// The area made, with its seed: `describe` and `sample` may be called from now.
    pub fn instantiate(&self, seed: u64) -> Result<Wasm> {
        self.instantiate_with(seed, &[])
    }

    /// The element made, with its seed and the params its placement gives it (`host.params`): at
    /// most `MOST_PARAMS`, each finite, or refused.
    pub fn instantiate_with(&self, seed: u64, params: &[f32]) -> Result<Wasm> {
        self.instantiate_in(seed, params, None)
    }

    /// The area made, with its seed, its params, and the part of the landscape it lies in (the
    /// host's `landscape`, WORLD_PLAN.md phase T), if it lies in one.
    pub fn instantiate_in(&self, seed: u64, params: &[f32], land: Option<std::sync::Arc<crate::landscape::Window>>) -> Result<Wasm> {
        check_params(params)?;
        Wasm::make(&self.module, self.limits, Given { seed, params: params.to_vec(), relations: Vec::new(), land })
    }
}

impl Wasm {
    /// An instance of `module` that has not run yet, given `given`.
    fn make(module: &Module, limits: Limits, given: Given) -> Result<Wasm> {
        let engine = module.engine();
        let ctx = Ctx { given, limits: StoreLimitsBuilder::new().memory_size(limits.memory).instances(1).build() };
        let mut store = Store::new(engine, ctx);
        store.limiter(|ctx| &mut ctx.limits);
        if limits.fuel_per_sample.is_some() {
            store.set_fuel(FUEL_PER_CALL)?;
        }
        let mut linker = Linker::new(engine);
        linker.func_wrap(HOST, "seed", |caller: Caller<'_, Ctx>| caller.data().given.seed as i64)?;
        linker.func_wrap(HOST, "params", give_params)?;
        linker.func_wrap(HOST, "relations", give_relations)?;
        linker.func_wrap(HOST, "landscape", give_landscape)?;
        let instance = linker.instantiate(&mut store, module)?;
        let memory = instance.get_memory(&mut store, "memory").ok_or_else(|| format_err!("the area has no memory"))?;
        let scene = match (instance.get_typed_func(&mut store, "scene"), instance.get_typed_func(&mut store, "cabi_post_scene")) {
            (Ok(f), Ok(p)) => Some((f, p)),
            _ => None,
        };
        let tick = match (instance.get_typed_func(&mut store, "tick"), instance.get_typed_func(&mut store, "cabi_post_tick")) {
            (Ok(f), Ok(p)) => Some((f, p)),
            _ => None,
        };
        let interact = match (instance.get_typed_func(&mut store, "interact"), instance.get_typed_func(&mut store, "cabi_post_interact")) {
            (Ok(f), Ok(p)) => Some((f, p)),
            _ => None,
        };
        let element_bounds = instance.get_typed_func(&mut store, "element-bounds").ok();
        let scatter = match (instance.get_typed_func(&mut store, "scatter"), instance.get_typed_func(&mut store, "cabi_post_scatter")) {
            (Ok(f), Ok(p)) => Some((f, p)),
            _ => None,
        };
        let affordances = match (instance.get_typed_func(&mut store, "affordances"), instance.get_typed_func(&mut store, "cabi_post_affordances")) {
            (Ok(f), Ok(p)) => Some((f, p)),
            _ => None,
        };
        let control = match (instance.get_typed_func(&mut store, "control"), instance.get_typed_func(&mut store, "cabi_post_control")) {
            (Ok(f), Ok(p)) => Some((f, p)),
            _ => None,
        };
        let parts = match (instance.get_typed_func(&mut store, "parts"), instance.get_typed_func(&mut store, "cabi_post_parts")) {
            (Ok(f), Ok(p)) => Some((f, p)),
            _ => None,
        };
        let gear = match (instance.get_typed_func(&mut store, "gear"), instance.get_typed_func(&mut store, "cabi_post_gear")) {
            (Ok(f), Ok(p)) => Some((f, p)),
            _ => None,
        };
        let declares = match (instance.get_typed_func(&mut store, "declares"), instance.get_typed_func(&mut store, "cabi_post_declares")) {
            (Ok(f), Ok(p)) => Some((f, p)),
            _ => None,
        };
        let opens = match (instance.get_typed_func(&mut store, "opens"), instance.get_typed_func(&mut store, "cabi_post_opens")) {
            (Ok(f), Ok(p)) => Some((f, p)),
            _ => None,
        };
        Ok(Wasm {
            instance,
            realloc: instance.get_typed_func(&mut store, "cabi_realloc").context("the area's cabi_realloc")?,
            sample: instance.get_typed_func(&mut store, "sample").context("the area's sample")?,
            post_sample: instance.get_typed_func(&mut store, "cabi_post_sample").context("the area's cabi_post_sample")?,
            describe: instance.get_typed_func(&mut store, "describe").context("the area's describe")?,
            post_describe: instance.get_typed_func(&mut store, "cabi_post_describe").context("the area's cabi_post_describe")?,
            scene,
            tick,
            interact,
            element_bounds,
            scatter,
            affordances,
            control,
            parts,
            gear,
            declares,
            opens,
            store,
            memory,
            module: module.clone(),
            limits,
            fuel_per_sample: limits.fuel_per_sample,
            stopped: false,
            spent: 0,
        })
    }
}

/// What an instance is made with, besides its module.
#[derive(Clone)]
struct Given {
    seed: u64,
    params: Vec<f32>,
    /// What `host.relations` answers: those of declared kinds it is an end of (`Wasm::see_relations`).
    relations: Vec<crate::Related>,
    /// What `host.landscape` answers: the part of the landscape the area lies in, if any.
    land: Option<std::sync::Arc<crate::landscape::Window>>,
}

struct Ctx {
    given: Given,
    limits: StoreLimits,
}

/// Whether `params` may be given to a placement: at most `MOST_PARAMS`, each finite.
pub fn check_params(params: &[f32]) -> Result<()> {
    if params.len() > MOST_PARAMS {
        return Err(format_err!("{} params given, more than the {MOST_PARAMS} a placement may have", params.len()));
    }
    if let Some(i) = params.iter().position(|p| !p.is_finite()) {
        return Err(format_err!("param {i} is {}, not a finite number", params[i]));
    }
    Ok(())
}

/// `host.params`: the list written into room the module gives (its `cabi_realloc`, as the
/// canonical ABI lowers a list it is to own), its pointer and length at `ret`.
fn give_params(mut caller: Caller<'_, Ctx>, ret: u32) -> wasmtime::Result<()> {
    let params = caller.data().given.params.clone();
    let memory = caller.get_export("memory").and_then(|e| e.into_memory()).ok_or_else(|| format_err!("the module has no memory"))?;
    let at = if params.is_empty() {
        // An empty list owns nothing: any pointer aligned for f32 will do.
        4
    } else {
        let realloc = caller
            .get_export("cabi_realloc")
            .and_then(|e| e.into_func())
            .ok_or_else(|| format_err!("the module has no cabi_realloc"))?
            .typed::<(u32, u32, u32, u32), u32>(&caller)?;
        realloc.call(&mut caller, (0, 0, 4, (params.len() * 4) as u32))?
    };
    let data = memory.data_mut(&mut caller);
    let room = data.get_mut(at as usize..at as usize + params.len() * 4).ok_or_else(|| format_err!("the module gave room for params outside its memory"))?;
    for (p, b) in params.iter().zip(room.as_chunks_mut::<4>().0) {
        *b = p.to_le_bytes();
    }
    let out = data.get_mut(ret as usize..ret as usize + 8).ok_or_else(|| format_err!("the module asked for params to be written outside its memory"))?;
    out[..4].copy_from_slice(&at.to_le_bytes());
    out[4..].copy_from_slice(&(params.len() as u32).to_le_bytes());
    Ok(())
}

/// `host.relations`: the relations it is an end of (`Ctx::relations`), each record (28 bytes: its
/// kind, whether it is the `from`, the other end, its numbers) and each string and list in room the
/// module gives (its `cabi_realloc`), the list's pointer and length at `ret`.
fn give_relations(mut caller: Caller<'_, Ctx>, ret: u32) -> wasmtime::Result<()> {
    let relations = caller.data().given.relations.clone();
    let memory = caller.get_export("memory").and_then(|e| e.into_memory()).ok_or_else(|| format_err!("the module has no memory"))?;
    let realloc = caller
        .get_export("cabi_realloc")
        .and_then(|e| e.into_func())
        .ok_or_else(|| format_err!("the module has no cabi_realloc"))?
        .typed::<(u32, u32, u32, u32), u32>(&caller)?;
    let room = |caller: &mut Caller<'_, Ctx>, align: u32, len: usize| -> wasmtime::Result<u32> {
        // An empty list owns nothing: any pointer aligned for it will do.
        if len == 0 { Ok(align) } else { realloc.call(&mut *caller, (0, 0, align, len as u32)) }
    };
    let at = room(&mut caller, 4, relations.len() * 28)?;
    let mut placed = Vec::with_capacity(relations.len());
    for r in &relations {
        let kind = room(&mut caller, 1, r.kind.len())?;
        let other = room(&mut caller, 1, r.other.len())?;
        let values = room(&mut caller, 4, r.values.len() * 4)?;
        placed.push((kind, other, values));
    }
    let data = memory.data_mut(&mut caller);
    let mut put = |at: u32, bytes: &[u8]| -> wasmtime::Result<()> {
        data.get_mut(at as usize..at as usize + bytes.len()).ok_or_else(|| format_err!("the module gave room for relations outside its memory"))?.copy_from_slice(bytes);
        Ok(())
    };
    for (k, (r, &(kind, other, values))) in relations.iter().zip(&placed).enumerate() {
        let b = at + 28 * k as u32;
        put(kind, r.kind.as_bytes())?;
        put(other, r.other.as_bytes())?;
        let nums: Vec<u8> = r.values.iter().flat_map(|v| v.to_le_bytes()).collect();
        put(values, &nums)?;
        let mut rec = [0u8; 28];
        let words = [(0, kind), (4, r.kind.len() as u32), (12, other), (16, r.other.len() as u32), (20, values), (24, r.values.len() as u32)];
        for (o, w) in words {
            rec[o..o + 4].copy_from_slice(&w.to_le_bytes());
        }
        rec[8] = r.outgoing as u8;
        put(b, &rec)?;
    }
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&at.to_le_bytes());
    out[4..].copy_from_slice(&(relations.len() as u32).to_le_bytes());
    put(ret, &out)?;
    Ok(())
}

/// `host.landscape`: `option<land>` written at `ret` (its tag, then the record from 4 on: three
/// numbers, `across`, the heights' list, the sea, the courses' list, the lakes' list and the
/// ways'), each list in room the module gives, as
/// the canonical ABI lays them out for a 32-bit module.
fn give_landscape(mut caller: Caller<'_, Ctx>, ret: u32) -> wasmtime::Result<()> {
    let land = caller.data().given.land.clone();
    let memory = caller.get_export("memory").and_then(|e| e.into_memory()).ok_or_else(|| format_err!("the module has no memory"))?;
    let Some(land) = land else {
        let data = memory.data_mut(&mut caller);
        *data.get_mut(ret as usize).ok_or_else(|| format_err!("the module asked for the landscape to be written outside its memory"))? = 0;
        return Ok(());
    };
    let realloc = caller
        .get_export("cabi_realloc")
        .and_then(|e| e.into_func())
        .ok_or_else(|| format_err!("the module has no cabi_realloc"))?
        .typed::<(u32, u32, u32, u32), u32>(&caller)?;
    let room = |caller: &mut Caller<'_, Ctx>, align: u32, len: usize| -> wasmtime::Result<u32> {
        if len == 0 { Ok(align) } else { realloc.call(&mut *caller, (0, 0, align, len as u32)) }
    };
    let heights = room(&mut caller, 4, land.heights.len() * 4)?;
    let courses = room(&mut caller, 4, land.courses.len() * 32)?;
    let mut points = Vec::with_capacity(land.courses.len());
    for c in &land.courses {
        points.push(room(&mut caller, 4, c.points.len() * 12)?);
    }
    let lakes: &[crate::landscape::Lake] = &land.lakes;
    let lake_list = room(&mut caller, 4, lakes.len() * 12)?;
    let mut cells = Vec::with_capacity(lakes.len());
    for l in lakes {
        cells.push(room(&mut caller, 4, l.cells.len() * 4)?);
    }
    let ways: &[crate::landscape::Way] = &land.ways;
    let way_list = room(&mut caller, 4, ways.len() * 16)?;
    let mut way_points = Vec::with_capacity(ways.len());
    for w in ways {
        way_points.push(room(&mut caller, 4, w.points.len() * 12)?);
    }
    let data = memory.data_mut(&mut caller);
    let mut put = |at: u32, bytes: &[u8]| -> wasmtime::Result<()> {
        data.get_mut(at as usize..at as usize + bytes.len()).ok_or_else(|| format_err!("the module gave room for the landscape outside its memory"))?.copy_from_slice(bytes);
        Ok(())
    };
    let floats = |v: &[f32]| -> Vec<u8> { v.iter().flat_map(|f| f.to_le_bytes()).collect() };
    put(heights, &floats(&land.heights))?;
    for (k, (c, &at)) in land.courses.iter().zip(&points).enumerate() {
        put(at, &floats(&c.points.iter().flatten().copied().collect::<Vec<f32>>()))?;
        let mut rec = [0u8; 32];
        rec[0] = match c.kind {
            crate::landscape::CourseKind::River => 0,
        };
        for (o, v) in [(4, c.width), (8, c.depth), (12, c.bank), (16, c.level_slope), (20, c.steepest)] {
            rec[o..o + 4].copy_from_slice(&v.to_le_bytes());
        }
        rec[24..28].copy_from_slice(&at.to_le_bytes());
        rec[28..32].copy_from_slice(&(c.points.len() as u32).to_le_bytes());
        put(courses + 32 * k as u32, &rec)?;
    }
    for (k, (l, &at)) in lakes.iter().zip(&cells).enumerate() {
        put(at, &l.cells.iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>())?;
        let mut rec = [0u8; 12];
        rec[0..4].copy_from_slice(&l.level.to_le_bytes());
        rec[4..8].copy_from_slice(&at.to_le_bytes());
        rec[8..12].copy_from_slice(&(l.cells.len() as u32).to_le_bytes());
        put(lake_list + 12 * k as u32, &rec)?;
    }
    for (k, (w, &at)) in ways.iter().zip(&way_points).enumerate() {
        put(at, &floats(&w.points.iter().flatten().copied().collect::<Vec<f32>>()))?;
        let mut rec = [0u8; 16];
        rec[0] = match w.kind {
            crate::landscape::WayKind::Path => 0,
            crate::landscape::WayKind::Road => 1,
        };
        rec[4..8].copy_from_slice(&w.width.to_le_bytes());
        rec[8..12].copy_from_slice(&at.to_le_bytes());
        rec[12..16].copy_from_slice(&(w.points.len() as u32).to_le_bytes());
        put(way_list + 16 * k as u32, &rec)?;
    }
    let mut out = [0u8; 56];
    out[0] = 1;
    for (o, v) in [(4, land.west.to_le_bytes()), (8, land.north.to_le_bytes()), (12, land.spacing.to_le_bytes()), (16, land.across.to_le_bytes())] {
        out[o..o + 4].copy_from_slice(&v);
    }
    for (o, v) in [(20, heights), (24, land.heights.len() as u32), (32, courses), (36, land.courses.len() as u32)] {
        out[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    out[28..32].copy_from_slice(&land.sea.to_le_bytes());
    out[40..44].copy_from_slice(&lake_list.to_le_bytes());
    out[44..48].copy_from_slice(&(lakes.len() as u32).to_le_bytes());
    out[48..52].copy_from_slice(&way_list.to_le_bytes());
    out[52..56].copy_from_slice(&(ways.len() as u32).to_le_bytes());
    put(ret, &out)?;
    Ok(())
}

/// `tick(dt, time, players)`, flat: the players a list given as its pointer and length.
type Tick = TypedFunc<(f32, f32, u32, u32), u32>;

/// An area's module, made and running. After an error (a trap, fuel run out, an answer the engine
/// cannot read) it is not to be asked again: its memory may be anything.
pub struct Wasm {
    /// What it was made of, to make it anew (`set_memory`).
    module: Module,
    limits: Limits,
    instance: wasmtime::Instance,
    store: Store<Ctx>,
    memory: Memory,
    realloc: TypedFunc<(u32, u32, u32, u32), u32>,
    sample: TypedFunc<(u32, u32, f32), u32>,
    post_sample: TypedFunc<u32, ()>,
    describe: TypedFunc<(), u32>,
    post_describe: TypedFunc<u32, ()>,
    scene: Option<(TypedFunc<(), u32>, TypedFunc<u32, ()>)>,
    tick: Option<(Tick, TypedFunc<u32, ()>)>,
    interact: Option<(TypedFunc<u32, u32>, TypedFunc<u32, ()>)>,
    element_bounds: Option<TypedFunc<(), u32>>,
    scatter: Option<(TypedFunc<(), u32>, TypedFunc<u32, ()>)>,
    affordances: Option<(TypedFunc<(), u32>, TypedFunc<u32, ()>)>,
    control: Option<(TypedFunc<u32, u32>, TypedFunc<u32, ()>)>,
    parts: Option<(TypedFunc<(), u32>, TypedFunc<u32, ()>)>,
    gear: Option<(TypedFunc<(), u32>, TypedFunc<u32, ()>)>,
    declares: Option<(TypedFunc<(), u32>, TypedFunc<u32, ()>)>,
    /// What it opens (`opens`): none for a module that does not give it.
    #[allow(clippy::type_complexity)]
    opens: Option<(TypedFunc<(u32, u32, f32), u32>, TypedFunc<u32, ()>)>,
    fuel_per_sample: Option<u64>,
    /// Its script (`tick`, `interact`, `control`) failed once: it is not run again (`script`).
    stopped: bool,
    /// The fuel its last script call spent (`spent`).
    spent: u64,
}

/// What a module keeps from one call to the next (`Wasm::memory`): its memory, and whether its
/// script has been stopped. Given to another instance of the same module, seed and params, that one
/// goes on as this one would (`WORLD_PLAN.md`, R3: a player joining late is given each script's).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScriptMemory {
    /// How large the memory is, in bytes.
    len: usize,
    /// The blocks of `BLOCK` bytes that are not all nought, by their place.
    #[serde(with = "blocks_b64")]
    blocks: Vec<(u32, Vec<u8>)>,
    stopped: bool,
}

/// Compact base64 serialization for `ScriptMemory::blocks` so JSON checkpoints stay small instead
/// of writing every byte as a decimal integer.
mod blocks_b64 {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    fn encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
            let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
            out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
        }
        out
    }

    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    fn decode(s: &str) -> Result<Vec<u8>, String> {
        let raw = s.as_bytes();
        if !raw.len().is_multiple_of(4) {
            return Err("invalid base64 length".into());
        }
        let mut out = Vec::with_capacity(raw.len() / 4 * 3);
        let (chunks, _) = raw.as_chunks::<4>();
        for (idx, chunk) in chunks.iter().enumerate() {
            let last = idx + 1 == chunks.len();
            let a = val(chunk[0]).ok_or_else(|| "invalid base64 byte".to_string())? as u32;
            let b = val(chunk[1]).ok_or_else(|| "invalid base64 byte".to_string())? as u32;
            let c_pad = chunk[2] == b'=';
            let d_pad = chunk[3] == b'=';
            if (c_pad && !d_pad) || ((c_pad || d_pad) && !last) {
                return Err("invalid base64 padding".into());
            }
            let c = if c_pad { 0 } else { val(chunk[2]).ok_or_else(|| "invalid base64 byte".to_string())? as u32 };
            let d = if d_pad { 0 } else { val(chunk[3]).ok_or_else(|| "invalid base64 byte".to_string())? as u32 };
            let n = (a << 18) | (b << 12) | (c << 6) | d;
            out.push(((n >> 16) & 0xff) as u8);
            if !c_pad {
                out.push(((n >> 8) & 0xff) as u8);
            }
            if !d_pad {
                out.push((n & 0xff) as u8);
            }
        }
        Ok(out)
    }

    pub fn serialize<S: Serializer>(blocks: &[(u32, Vec<u8>)], s: S) -> Result<S::Ok, S::Error> {
        let encoded: Vec<(u32, String)> = blocks.iter().map(|(i, b)| (*i, encode(b))).collect();
        encoded.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(u32, Vec<u8>)>, D::Error> {
        let encoded = Vec::<(u32, String)>::deserialize(d)?;
        encoded.into_iter().map(|(i, s)| decode(&s).map(|b| (i, b)).map_err(D::Error::custom)).collect()
    }
}

/// The bytes a block of `ScriptMemory` holds.
const BLOCK: usize = 1024;

impl ScriptMemory {
    /// How many bytes it holds (the blocks kept).
    pub fn bytes(&self) -> usize {
        self.blocks.iter().map(|(_, b)| b.len()).sum()
    }
}

impl Wasm {
    /// Whether this module exports any stateful script (`tick`, `interact`, or `control`).
    pub fn has_script(&self) -> bool {
        self.tick.is_some() || self.interact.is_some() || self.control.is_some()
    }

    /// Whether the world's clock has anything to run here.
    pub fn ticks(&self) -> bool {
        self.tick.is_some() && !self.stopped
    }

    /// The fuel its last `tick` or `interact` spent (none, if none is counted).
    pub fn spent(&self) -> u64 {
        self.spent
    }

    /// Whether this module's script failed once and is no longer run (`script`).
    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    /// What it keeps from one call to the next, as it is now. A module keeps nothing else: the one
    /// global it may change is its stack's, back where it was after every call (`check::check`).
    pub fn memory(&self) -> ScriptMemory {
        let data = self.memory.data(&self.store);
        let blocks = data.chunks(BLOCK).enumerate().filter(|(_, b)| b.iter().any(|&x| x != 0)).map(|(i, b)| (i as u32, b.to_vec())).collect();
        ScriptMemory { len: data.len(), blocks, stopped: self.stopped }
    }

    /// Goes on from `kept`, another instance's of the same module, seed and params.
    ///
    /// A memory only ever grows, by the most it was asked at once, and how much that was depends on
    /// who asked: a world opened from a save asks more at once than one played on. So where this
    /// one's is already the larger, it is made anew first. (Left larger, the two would not grow
    /// alike from here on.)
    pub fn set_memory(&mut self, kept: &ScriptMemory) -> Result<()> {
        const PAGE: usize = 1 << 16;
        if self.memory.data_size(&self.store) > kept.len {
            *self = Wasm::make(&self.module, self.limits, self.store.data().given.clone())?;
        }
        let len = self.memory.data_size(&self.store);
        if kept.len > len {
            self.memory.grow(&mut self.store, (kept.len - len).div_ceil(PAGE) as u64)?;
        }
        let data = self.memory.data_mut(&mut self.store);
        if data.len() != kept.len {
            return Err(format_err!("a script's memory is {} bytes, not {}", kept.len, data.len()));
        }
        data.fill(0);
        for (i, b) in &kept.blocks {
            let at = (*i as usize).checked_mul(BLOCK).ok_or_else(|| format_err!("a script's memory reaches past its end"))?;
            let end = at.checked_add(b.len()).ok_or_else(|| format_err!("a script's memory reaches past its end"))?;
            data.get_mut(at..end).ok_or_else(|| format_err!("a script's memory reaches past its end"))?.copy_from_slice(b);
        }
        self.stopped = kept.stopped;
        Ok(())
    }

    /// Runs a call of its script, unless an earlier one failed (a trap, its fuel spent): its memory
    /// may then be anything, so it is run no more, and answers with nothing.
    fn script(&mut self, call: impl FnOnce(&mut Wasm) -> Result<Vec<Command>>) -> Result<Vec<Command>> {
        if self.stopped {
            return Ok(Vec::new());
        }
        let out = call(self);
        self.stopped = out.is_err();
        self.spent = match self.fuel_per_sample {
            Some(_) => FUEL_PER_TICK.saturating_sub(self.store.get_fuel().unwrap_or(0)),
            None => 0,
        };
        out
    }

    /// Checks, compiles and makes a module in one: for when one instance is enough.
    pub fn new(bytes: &[u8], seed: u64, limits: Limits) -> Result<Wasm> {
        Compiled::new(bytes, limits)?.instantiate(seed)
    }

    /// Like `new`, given `params` (`Compiled::instantiate_with`).
    pub fn with_params(bytes: &[u8], seed: u64, params: &[f32], limits: Limits) -> Result<Wasm> {
        Compiled::new(bytes, limits)?.instantiate_with(seed, params)
    }

    /// What `host.relations` answers from now on: the relations of declared kinds it is an end of.
    pub fn see_relations(&mut self, relations: Vec<crate::Related>) {
        self.store.data_mut().given.relations = relations;
    }

    /// The kinds of relation it declares (WORLD_PLAN.md phase O), each
    /// named `<namespace>/<its name>`: at most `MOST_KINDS_A_MODULE`, each checked, none of the
    /// engine's own (`KindName::declared_by`), none twice.
    pub fn declares(&mut self, namespace: &str) -> Result<Vec<Declaration>> {
        let Some((call, post)) = self.declares.clone() else {
            return Ok(Vec::new());
        };
        self.fuel(|_| FUEL_TO_DESCRIBE)?;
        let ret = call.call(&mut self.store, ())?;
        let d = Bytes(self.memory.data(&self.store));
        let (p, n) = (d.u32(ret)?, d.u32(ret + 4)? as usize);
        if n > MOST_KINDS_A_MODULE {
            return Err(format_err!("the module declares {n} kinds of relation, at most {MOST_KINDS_A_MODULE}"));
        }
        d.slice(p, n, 24)?;
        let mut out: Vec<Declaration> = Vec::with_capacity(n);
        for k in 0..n as u32 {
            // `relation-kind`: its name (8 bytes), its ends (1 each), its cardinality, three
            // flags, how it is cut, three more flags (1 each; the last, `length`), then how many numbers (4, at 20).
            let b = p + 24 * k;
            let bare = d.name(b)?;
            let raw = d.slice(b + 8, 1, 12)?;
            let flag = |i: usize| match raw[i] {
                0 => Ok(false),
                1 => Ok(true),
                x => Err(format_err!("`{bare}`: a flag was {x}")),
            };
            let cardinality = [Cardinality::Many, Cardinality::OnePerFrom, Cardinality::OnePerTo, Cardinality::OneToOne]
                .get(raw[2] as usize)
                .copied()
                .ok_or_else(|| format_err!("`{bare}`: cardinality {} is none", raw[2]))?;
            let on_cut = [OnCut::Ends, OnCut::Each, OnCut::Anchor].get(raw[6] as usize).copied().ok_or_else(|| format_err!("`{bare}`: on-cut {} is none", raw[6]))?;
            let lasting = |stays: bool| if stays { Lasting::Stays } else { Lasting::Ends };
            let values = d.u32(b + 20)?;
            if values as usize > MOST_VALUES {
                return Err(format_err!("`{bare}` carries {values} numbers, at most {MOST_VALUES}"));
            }
            let name = KindName::declared_by(namespace, &bare).map_err(|why| format_err!("the module may not declare `{bare}`: {why}"))?;
            let decl = Declaration {
                name,
                from: raw[0],
                to: raw[1],
                cardinality,
                holds_up: flag(3)?,
                moves_with: flag(4)?,
                acyclic: flag(5)?,
                on_cut,
                on_remove: lasting(flag(7)?),
                on_move: lasting(flag(8)?),
                length: flag(9)?,
                values: values as u8,
            };
            decl.check()?;
            if out.iter().any(|o| o.name == decl.name) {
                return Err(format_err!("the module declares `{name}` twice"));
            }
            out.push(decl);
        }
        post.call(&mut self.store, ret)?;
        Ok(out)
    }

    /// `list<point>`: 12 bytes a point, aligned to 4, in room the area gives; the area owns it from
    /// the call on. Where it was written.
    fn write_points(&mut self, points: &[[f32; 3]]) -> Result<u32> {
        let count = points.len();
        let at = self.realloc.call(&mut self.store, (0, 0, 4, (count * 12) as u32))?;
        let data = self.memory.data_mut(&mut self.store);
        let room = data.get_mut(at as usize..at as usize + count * 12).ok_or_else(|| format_err!("the area gave room outside its memory"))?;
        for (p, bytes) in points.iter().zip(room.as_chunks_mut::<12>().0) {
            for (c, b) in p.iter().zip(bytes.as_chunks_mut::<4>().0) {
                *b = c.to_le_bytes();
            }
        }
        Ok(at)
    }

    /// `players` (at most `MOST_NEAR`) written in room the module gives: where, and how many. The
    /// module owns the list from the call on (its bindings free it); none is given no room.
    fn write_players(&mut self, players: &[PlayerState]) -> Result<(u32, u32)> {
        if players.len() > crate::MOST_NEAR {
            return Err(format_err!("{} players told of at once, more than the {}", players.len(), crate::MOST_NEAR));
        }
        if players.is_empty() {
            return Ok((4, 0));
        }
        let bytes = players.len() * PLAYER_BYTES;
        let at = self.realloc.call(&mut self.store, (0, 0, 4, bytes as u32))?;
        let data = self.memory.data_mut(&mut self.store);
        let room = data.get_mut(at as usize..at as usize + bytes).ok_or_else(|| format_err!("the area gave room outside its memory"))?;
        for (p, b) in players.iter().zip(room.as_chunks_mut::<PLAYER_BYTES>().0) {
            write_player_state(b, p);
        }
        Ok((at, players.len() as u32))
    }

    fn fuel(&mut self, fuel: impl FnOnce(u64) -> u64) -> Result<()> {
        if let Some(per) = self.fuel_per_sample {
            self.store.set_fuel(fuel(per))?;
        }
        Ok(())
    }

    fn sample_budget(&mut self, count: usize, size: f32, subject: &str) -> Result<()> {
        if count > MOST_POINTS {
            return Err(format_err!("{count} points asked at once, more than the {MOST_POINTS} a batch may have"));
        }
        if !(SMALLEST..=FARTHEST).contains(&size) {
            return Err(format_err!("{subject} is asked for viewers {SMALLEST} to {FARTHEST} m tall, not {size}"));
        }
        self.fuel(|per| FUEL_PER_CALL + per * count as u64)
    }

    fn sample_batch(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        let count = points.len();
        let at = self.write_points(points)?;
        let ret = self.sample.call(&mut self.store, (at, count as u32, size))?;
        // `list<answer>`: a pointer and a length at `ret`; 12 bytes an answer, its distance, its
        // material's number (and three bytes of padding), and its water.
        let data = Bytes(self.memory.data(&self.store));
        let (list, len) = (data.u32(ret)?, data.u32(ret + 4)? as usize);
        if len != count {
            return Err(format_err!("the area gave {len} answers for {count} points"));
        }
        let answers = data.slice(list, len, 12)?;
        out.clear();
        out.reserve(len);
        for b in answers.as_chunks::<12>().0 {
            let distance = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            let material = Material::from_number(b[4]).ok_or_else(|| format_err!("the area answered material {}, which is not one of the engine's", b[4]))?;
            let water = f32::from_le_bytes([b[8], b[9], b[10], b[11]]);
            out.push(Answer { distance, material, water });
        }
        self.post_sample.call(&mut self.store, ret)?;
        Ok(())
    }

    fn open_batch(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<f32>) -> Result<bool> {
        let Some((call, post)) = self.opens.clone() else {
            return Ok(false);
        };
        let count = points.len();
        let at = self.write_points(points)?;
        let ret = call.call(&mut self.store, (at, count as u32, size))?;
        // `option<list<f32>>`: its tag (1 byte, 3 unused), then a pointer and a length.
        let data = Bytes(self.memory.data(&self.store));
        let opened = match data.slice(ret, 1, 1)?[0] {
            0 => false,
            1 => {
                let (list, len) = (data.u32(ret + 4)?, data.u32(ret + 8)? as usize);
                if len != count {
                    return Err(format_err!("the element opened {len} distances for {count} points"));
                }
                out.clear();
                out.extend(data.slice(list, len, 4)?.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)));
                true
            }
            n => return Err(format_err!("the element's opens said {n} for whether it opens")),
        };
        post.call(&mut self.store, ret)?;
        Ok(opened)
    }
}

impl Region for Wasm {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        self.sample_budget(points.len(), size, "an area")?;
        let result = self.sample_batch(points, size, out);
        self.record_batch(points.len());
        result
    }

    fn opens(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<f32>) -> Result<bool> {
        if self.opens.is_none() {
            return Ok(false);
        }
        self.sample_budget(points.len(), size, "an element")?;
        let result = self.open_batch(points, size, out);
        self.record_batch(points.len());
        result
    }

    fn describe(&mut self) -> Result<Description> {
        self.fuel(|_| FUEL_TO_DESCRIBE)?;
        let ret = self.describe.call(&mut self.store, ())?;
        let d = Bytes(self.memory.data(&self.store));
        // `description`: its name (8 bytes), places (8), borders (four edges of 16).
        let name = d.name(ret)?;
        let (list, len) = (d.u32(ret + 8)?, d.u32(ret + 12)? as usize);
        if len > MOST_PLACES {
            return Err(format_err!("the area names {len} places, more than the {MOST_PLACES} it may"));
        }
        let places = d.slice(list, len, 24)?;
        let mut read = Vec::with_capacity(len);
        for k in 0..len as u32 {
            // `place`: its name (8 bytes), its size (1, then 3 unused), where it is (12).
            let at = list + k * 24;
            let size = match places[k as usize * 24 + 8] {
                0 => Size::Tiny,
                1 => Size::Person,
                n => return Err(format_err!("the area's place is for size {n}, which is not one of the engine's")),
            };
            read.push(Place { name: d.name(at)?, size, at: [d.f32(at + 12)?, d.f32(at + 16)?, d.f32(at + 20)?] });
        }
        let edge = |at: u32| -> Result<Edge> {
            // `edge`: its heights (8 bytes), then whether there is water (1, 3 unused) and its level (4).
            let (list, len) = (d.u32(at)?, d.u32(at + 4)? as usize);
            if len != EDGE_HEIGHTS {
                return Err(format_err!("the area's edge has {len} heights, not {EDGE_HEIGHTS}"));
            }
            let ground = d.slice(list, len, 4)?.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)).collect();
            let water = match d.slice(at + 8, 1, 1)?[0] {
                0 => None,
                1 => Some(d.f32(at + 12)?),
                n => return Err(format_err!("the area's edge says {n} for whether there is water")),
            };
            Ok(Edge { ground, water })
        };
        let borders = Borders { north: edge(ret + 16)?, east: edge(ret + 32)?, south: edge(ret + 48)?, west: edge(ret + 64)? };
        let description = Description { name, places: read, borders };
        self.post_describe.call(&mut self.store, ret)?;
        Ok(description)
    }

    fn scene(&mut self) -> Result<Scene> {
        let Some((call_scene, post_scene)) = self.scene.clone() else {
            return Ok(Scene::default());
        };
        self.fuel(|_| FUEL_TO_DESCRIBE)?;
        let ret = call_scene.call(&mut self.store, ())?;
        let scene = read_scene(Bytes(self.memory.data(&self.store)), ret)?;
        post_scene.call(&mut self.store, ret)?;
        Ok(scene)
    }

    fn tick(&mut self, dt: f32, time: f32, players: &[PlayerState]) -> Result<Vec<Command>> {
        let Some((call_tick, post_tick)) = self.tick.clone() else {
            return Ok(Vec::new());
        };
        self.script(|area| {
            area.fuel(|_| FUEL_PER_TICK)?;
            // `dt`, `time`, then `list<player-state>`: a pointer and a length, the list the area owns
            // from the call on.
            let (list, len) = area.write_players(players)?;
            let ret = call_tick.call(&mut area.store, (dt, time, list, len))?;
            let cmds = read_commands(Bytes(area.memory.data(&area.store)), ret)?;
            post_tick.call(&mut area.store, ret)?;
            Ok(cmds)
        })
    }

    fn interact(&mut self, time: f32, who: &PlayerState, players: &[PlayerState]) -> Result<Vec<Command>> {
        let Some((call_interact, post_interact)) = self.interact.clone() else {
            return Ok(Vec::new());
        };
        self.script(|area| {
            area.fuel(|_| FUEL_PER_TICK)?;
            // `time` (4), `who` (`PLAYER_BYTES`), the list of players (a pointer and a length): 96
            // bytes, aligned to 4.
            let (list, len) = area.write_players(players)?;
            let arg = area.realloc.call(&mut area.store, (0, 0, 4, 96))?;
            {
                let data = area.memory.data_mut(&mut area.store);
                let room = data.get_mut(arg as usize..arg as usize + 96).ok_or_else(|| format_err!("the area gave room outside its memory"))?;
                room[0..4].copy_from_slice(&time.to_le_bytes());
                write_player_state(&mut room[4..4 + PLAYER_BYTES], who);
                room[88..92].copy_from_slice(&list.to_le_bytes());
                room[92..96].copy_from_slice(&len.to_le_bytes());
            }
            let ret = call_interact.call(&mut area.store, arg)?;
            let cmds = read_commands(Bytes(area.memory.data(&area.store)), ret)?;
            post_interact.call(&mut area.store, ret)?;
            Ok(cmds)
        })
    }

    fn element_bounds(&mut self) -> Result<Option<ElementBounds>> {
        let Some(call_bounds) = self.element_bounds.clone() else {
            return Ok(None);
        };
        self.fuel(|_| FUEL_PER_CALL)?;
        let ret = call_bounds.call(&mut self.store, ())?;
        let d = Bytes(self.memory.data(&self.store));
        match d.slice(ret, 1, 1)?[0] {
            0 => Ok(None),
            1 => {
                let lo = [d.f32(ret + 4)?, d.f32(ret + 8)?, d.f32(ret + 12)?];
                let hi = [d.f32(ret + 16)?, d.f32(ret + 20)?, d.f32(ret + 24)?];
                let blend = d.f32(ret + 28)?;
                for a in 0..3 {
                    if !lo[a].is_finite() || !hi[a].is_finite() || lo[a] >= hi[a] || lo[a] < -64.0 || hi[a] > 64.0 {
                        return Err(format_err!("element bounds are invalid or out of range: lo={lo:?}, hi={hi:?}"));
                    }
                }
                if !blend.is_finite() || !(0.0..=32.0).contains(&blend) {
                    return Err(format_err!("element blend is invalid or out of range: {blend}"));
                }
                Ok(Some(ElementBounds { lo, hi, blend }))
            }
            n => Err(format_err!("element-bounds option tag was {n}")),
        }
    }

    fn affordances(&mut self) -> Result<Affordances> {
        let Some((call, post)) = self.affordances.clone() else {
            return Ok(Affordances::default());
        };
        self.fuel(|_| FUEL_TO_DESCRIBE)?;
        let ret = call.call(&mut self.store, ())?;
        let d = Bytes(self.memory.data(&self.store));
        let out = read_affordances(d, ret)?;
        post.call(&mut self.store, ret)?;
        Ok(out)
    }

    fn control(&mut self, inputs: &Inputs, time: f32, worker: &PlayerState) -> Result<Vec<Command>> {
        let Some((call, post)) = self.control.clone() else {
            return Ok(Vec::new());
        };
        if inputs.axes.len() > Affordances::MOST_AXES || !inputs.axes.iter().all(|a| a.is_finite() && a.abs() <= 1.0) {
            return Err(format_err!("a control is worked with {} axes, at most {}, each -1 to 1", inputs.axes.len(), Affordances::MOST_AXES));
        }
        self.script(|area| {
            area.fuel(|_| FUEL_PER_TICK)?;
            // `inputs` (its control, its axes as a list the element owns from the call on, its
            // buttons: 16 bytes), `time` (4), then `player-state` (`PLAYER_BYTES`): 104 bytes,
            // aligned to 4.
            let axes = if inputs.axes.is_empty() { 4 } else { area.realloc.call(&mut area.store, (0, 0, 4, (inputs.axes.len() * 4) as u32))? };
            let arg = area.realloc.call(&mut area.store, (0, 0, 4, 104))?;
            {
                let data = area.memory.data_mut(&mut area.store);
                if !inputs.axes.is_empty() {
                    let room = data.get_mut(axes as usize..axes as usize + inputs.axes.len() * 4).ok_or_else(|| format_err!("the element gave room outside its memory"))?;
                    for (a, b) in inputs.axes.iter().zip(room.as_chunks_mut::<4>().0) {
                        *b = a.to_le_bytes();
                    }
                }
                let room = data.get_mut(arg as usize..arg as usize + 104).ok_or_else(|| format_err!("the element gave room outside its memory"))?;
                room[0..4].copy_from_slice(&inputs.control.to_le_bytes());
                room[4..8].copy_from_slice(&axes.to_le_bytes());
                room[8..12].copy_from_slice(&(inputs.axes.len() as u32).to_le_bytes());
                room[12..16].copy_from_slice(&inputs.buttons.to_le_bytes());
                room[16..20].copy_from_slice(&time.to_le_bytes());
                write_player_state(&mut room[20..20 + PLAYER_BYTES], worker);
            }
            let ret = call.call(&mut area.store, arg)?;
            let cmds = read_commands(Bytes(area.memory.data(&area.store)), ret)?;
            post.call(&mut area.store, ret)?;
            Ok(cmds)
        })
    }

    fn parts(&mut self) -> Result<Parts> {
        let Some((call, post)) = self.parts.clone() else {
            return Ok(Parts::default());
        };
        self.fuel(|_| FUEL_TO_DESCRIBE)?;
        let ret = call.call(&mut self.store, ())?;
        let d = Bytes(self.memory.data(&self.store));
        let (p, n) = (d.u32(ret)?, d.u32(ret + 4)? as usize);
        if n > Parts::MOST {
            return Err(format_err!("the element has {n} parts, at most {}", Parts::MOST));
        }
        d.slice(p, n, 60)?;
        let mut out = Parts::default();
        for k in 0..n as u32 {
            // `part`: its kind (1 byte, then 3 of padding), where, its axis, its size (12 each),
            // its mass, power, drives, steers (4 each), whether it brakes (1): 60 bytes.
            let b = p + k * 60;
            let kind = d.slice(b, 1, 1)?[0];
            let kind = PartKind::from_number(kind).ok_or_else(|| format_err!("part {k} is of kind {kind}, which is not one of the engine's"))?;
            let pt = |o: u32| -> Result<[f32; 3]> { Ok([d.f32(b + o)?, d.f32(b + o + 4)?, d.f32(b + o + 8)?]) };
            let brakes = match d.slice(b + 56, 1, 1)?[0] {
                0 => false,
                1 => true,
                v => return Err(format_err!("part {k}'s brakes was {v}")),
            };
            out.parts.push(PartSpec {
                kind,
                at: pt(4)?,
                axis: pt(16)?,
                size: pt(28)?,
                mass: d.f32(b + 40)?,
                power: d.f32(b + 44)?,
                drives: d.u32(b + 48)?,
                steers: d.f32(b + 52)?,
                brakes,
            });
        }
        out.check()?;
        post.call(&mut self.store, ret)?;
        Ok(out)
    }

    fn gear(&mut self) -> Result<Gear> {
        let Some((call, post)) = self.gear.clone() else {
            return Ok(Gear::default());
        };
        self.fuel(|_| FUEL_TO_DESCRIBE)?;
        let ret = call.call(&mut self.store, ())?;
        let gear = read_gear(Bytes(self.memory.data(&self.store)), ret)?;
        post.call(&mut self.store, ret)?;
        let parts = self.parts()?;
        gear.check(&parts)?;
        Ok(gear)
    }

    fn scatter(&mut self) -> Result<Vec<Scatter>> {
        let Some((call, post)) = self.scatter.clone() else {
            return Ok(Vec::new());
        };
        self.fuel(|_| FUEL_TO_DESCRIBE)?;
        let ret = call.call(&mut self.store, ())?;
        let d = Bytes(self.memory.data(&self.store));
        let (ptr, len) = (d.u32(ret)?, d.u32(ret + 4)? as usize);
        if len > Scatter::MOST_KINDS {
            return Err(format_err!("the area scatters {len} kinds, more than the {} it may", Scatter::MOST_KINDS));
        }
        let mut out = Vec::with_capacity(len);
        for k in 0..len as u32 {
            // A `scatter` is its mesh (24 bytes) and eight numbers of four.
            let base = ptr + k * 56;
            d.slice(base, 14, 4)?;
            let mesh = read_mesh(&d, base)?;
            let f = |o: u32| d.f32(base + o);
            let s = Scatter { mesh, density: f(24)?, on: d.u32(base + 28)?, upright: f(32)?, seen: [f(36)?, f(40)?], lean: f(44)?, vary: f(48)?, sway: f(52)? };
            s.check()?;
            out.push(s);
        }
        post.call(&mut self.store, ret)?;
        Ok(out)
    }
}

/// A `gear` record at `at`: seven lists of 8 bytes, its wheel and its engine. Its numbers and names
/// are checked by `Gear::check`.
fn read_gear(d: Bytes<'_>, at: u32) -> Result<Gear> {
    use crate::gear::*;
    d.slice(at, 1, 108)?;
    // Each list: at most `most` rows of `size` bytes, each row's place given to `read`.
    fn rows<T>(d: Bytes<'_>, at: u32, most: usize, size: usize, read: impl Fn(u32) -> Result<T>) -> Result<Vec<T>> {
        let (ptr, n) = (d.u32(at)?, d.u32(at + 4)? as usize);
        if n > most {
            return Err(format_err!("the element's gear lists {n} of what it may have {most} of"));
        }
        d.slice(ptr, n, size)?;
        (0..n as u32).map(|k| read(ptr + k * size as u32)).collect()
    }
    let id = |at: u32| -> Result<u16> { Ok(d.u32(at)? as u16) };
    let pt = |at: u32| -> Result<[f32; 3]> { Ok([d.f32(at)?, d.f32(at + 4)?, d.f32(at + 8)?]) };
    let flag = |at: u32| -> Result<bool> {
        match d.slice(at, 1, 1)?[0] {
            0 => Ok(false),
            1 => Ok(true),
            v => Err(format_err!("the element's gear says {v} where it is yes or no")),
        }
    };
    Ok(Gear {
        grips: rows(d, at, Gear::MOST_GRIPS, 52, |b| {
            Ok(Grip { id: id(b)?, name: d.name(b + 4)?, at: pt(b + 12)?, along: pt(b + 24)?, front: pt(b + 36)?, thick: d.f32(b + 48)? })
        })?,
        wears: rows(d, at + 8, Gear::MOST_WEARS, 16, |b| Ok(Wear { id: id(b)?, name: d.name(b + 4)?, lasts: d.u32(b + 12)? }))?,
        edges: rows(d, at + 16, Gear::MOST_EDGES, 36, |b| {
            let does = d.slice(b + 12, 1, 1)?[0];
            let does = Deed::from_number(does).ok_or_else(|| format_err!("an edge does {does}, which is not one of the engine's deeds"))?;
            Ok(ToolEdge { id: id(b)?, name: d.name(b + 4)?, does, at: pt(b + 16)?, rest: d.u32(b + 28)?, wears: id(b + 32)?, of: Material::Cloud })
        })?,
        sockets: rows(d, at + 24, Gear::MOST_SOCKETS, 76, |b| {
            Ok(Socket {
                id: id(b)?,
                name: d.name(b + 4)?,
                takes: d.name(b + 12)?,
                at: pt(b + 20)?,
                along: pt(b + 32)?,
                front: pt(b + 44)?,
                width: d.f32(b + 56)?,
                heaviest: d.f32(b + 60)?,
                drives: d.u32(b + 64)?,
                filled: flag(b + 68)?.then(|| d.f32(b + 72)).transpose()?,
            })
        })?,
        plugs: rows(d, at + 32, Gear::MOST_PLUGS, 52, |b| {
            Ok(Plug { id: id(b)?, fits: d.name(b + 4)?, at: pt(b + 12)?, along: pt(b + 24)?, front: pt(b + 36)?, width: d.f32(b + 48)? })
        })?,
        shafts: rows(d, at + 40, Gear::MOST_SHAFTS, 40, |b| {
            Ok(Shaft { id: id(b)?, name: d.name(b + 4)?, at: pt(b + 12)?, along: pt(b + 24)?, gives: flag(b + 36)? })
        })?,
        mills: rows(d, at + 48, Gear::MOST_MILLS, 76, |b| {
            Ok(Mill {
                id: id(b)?,
                name: d.name(b + 4)?,
                shaft: id(b + 12)?,
                low: pt(b + 16)?,
                high: pt(b + 28)?,
                blade: pt(b + 40)?,
                along: pt(b + 52)?,
                kerf: d.f32(b + 64)?,
                length: d.f32(b + 68)?,
                watts: d.f32(b + 72)?,
            })
        })?,
        wheel: flag(at + 56)?.then(|| Ok::<_, Error>(WaterWheel { at: pt(at + 60)?, axle: pt(at + 72)?, radius: d.f32(at + 84)?, area: d.f32(at + 88)? })).transpose()?,
        engine: flag(at + 92)?.then(|| Ok::<_, Error>(Engine { watts: d.f32(at + 96)?, holds: d.u32(at + 100)?, starts: d.u32(at + 104)? })).transpose()?,
    })
}

/// An `affordances` record at `at`: its seats (8 bytes), its controls (8), then its climbs (8),
/// every one checked (`Affordances::check`).
fn read_affordances(d: Bytes<'_>, at: u32) -> Result<Affordances> {
    d.slice(at, 1, 24)?;
    let (sp, sn) = (d.u32(at)?, d.u32(at + 4)? as usize);
    let (cp, cn) = (d.u32(at + 8)?, d.u32(at + 12)? as usize);
    let (kp, kn) = (d.u32(at + 16)?, d.u32(at + 20)? as usize);
    if sn > Affordances::MOST_SEATS || cn > Affordances::MOST_CONTROLS || kn > Affordances::MOST_CLIMBS {
        return Err(format_err!(
            "the element offers {sn} seats, {cn} controls and {kn} climbs, at most {}, {} and {}",
            Affordances::MOST_SEATS, Affordances::MOST_CONTROLS, Affordances::MOST_CLIMBS
        ));
    }
    d.slice(sp, sn, 36)?;
    d.slice(cp, cn, 56)?;
    d.slice(kp, kn, 44)?;
    let mut out = Affordances::default();
    for k in 0..sn as u32 {
        // `seat`: its name (8 bytes), where (12), facing, shortest, tallest, heaviest (4 each).
        let b = sp + k * 36;
        out.seats.push(SeatOffer {
            name: d.name(b)?,
            at: [d.f32(b + 8)?, d.f32(b + 12)?, d.f32(b + 16)?],
            facing: d.f32(b + 20)?,
            shortest: d.f32(b + 24)?,
            tallest: d.f32(b + 28)?,
            heaviest: d.f32(b + 32)?,
        });
    }
    let names = |at: u32, most: usize| -> Result<Vec<String>> {
        let (p, n) = (d.u32(at)?, d.u32(at + 4)? as usize);
        if n > most {
            return Err(format_err!("a control names {n} axes or buttons, at most {most}"));
        }
        d.slice(p, n, 8)?;
        (0..n as u32).map(|i| d.name(p + i * 8)).collect()
    };
    for k in 0..cn as u32 {
        // `control`: its name (8), its seat (an option of a u32: 8), where (12), reach, shortest,
        // tallest (4 each), its axes' and buttons' names (8 each).
        let b = cp + k * 56;
        let seat = match d.slice(b + 8, 1, 1)?[0] {
            0 => None,
            1 => Some(d.u32(b + 12)?),
            n => return Err(format_err!("a control's seat option tag was {n}")),
        };
        out.controls.push(ControlOffer {
            name: d.name(b)?,
            seat,
            at: [d.f32(b + 16)?, d.f32(b + 20)?, d.f32(b + 24)?],
            reach: d.f32(b + 28)?,
            shortest: d.f32(b + 32)?,
            tallest: d.f32(b + 36)?,
            axes: names(b + 40, Affordances::MOST_AXES)?,
            buttons: names(b + 48, Affordances::MOST_BUTTONS)?,
        });
    }
    for k in 0..kn as u32 {
        // `climb`: its name (8), its low end and its high end (12 each), reach, shortest, tallest.
        let b = kp + k * 44;
        out.climbs.push(ClimbOffer {
            name: d.name(b)?,
            low: [d.f32(b + 8)?, d.f32(b + 12)?, d.f32(b + 16)?],
            high: [d.f32(b + 20)?, d.f32(b + 24)?, d.f32(b + 28)?],
            reach: d.f32(b + 32)?,
            shortest: d.f32(b + 36)?,
            tallest: d.f32(b + 40)?,
        });
    }
    out.check()?;
    Ok(out)
}

/// The same checked scene layout for scene() and a proposed lifecycle body.
fn read_scene(d: Bytes<'_>, ret: u32) -> Result<Scene> {
    d.slice(ret, 1, 24)?;
    let (meshes_ptr, meshes_len) = (d.u32(ret)?, d.u32(ret + 4)? as usize);
    let (inst_ptr, inst_len) = (d.u32(ret + 8)?, d.u32(ret + 12)? as usize);
    let (lights_ptr, lights_len) = (d.u32(ret + 16)?, d.u32(ret + 20)? as usize);
    if meshes_len > MOST_MESHES {
        return Err(format_err!("the area gave {meshes_len} meshes, more than the {MOST_MESHES} it may"));
    }
    if inst_len > MOST_INSTANCES {
        return Err(format_err!("the area gave {inst_len} instances, more than the {MOST_INSTANCES} it may"));
    }
    if lights_len > MOST_LIGHTS {
        return Err(format_err!("the area gave {lights_len} lights, more than the {MOST_LIGHTS} it may"));
    }

    let mut total_verts = 0usize;
    let mut total_indices = 0usize;
    let mut total_parts = 0usize;
    let mut meshes = Vec::with_capacity(meshes_len);
    d.slice(meshes_ptr, meshes_len, 24)?;
    for m in 0..meshes_len as u32 {
        let mesh = read_mesh(&d, meshes_ptr + m * 24)?;
        total_verts = total_verts.saturating_add(mesh.vertices.len());
        total_indices = total_indices.saturating_add(mesh.indices.len());
        if total_verts > MOST_VERTICES {
            return Err(format_err!("the area's meshes exceed {MOST_VERTICES} total vertices"));
        }
        if total_indices > MOST_INDICES {
            return Err(format_err!("the area's mesh indices are invalid or exceed {MOST_INDICES}"));
        }
        total_parts += mesh.fastened.len();
        if total_parts > MOST_FASTENED {
            return Err(format_err!("the meshes say of more than {MOST_FASTENED} parts where they are fastened"));
        }
        meshes.push(mesh);
    }

    let raw_inst = d.slice(inst_ptr, inst_len, 52)?;
    let mut instances = Vec::with_capacity(inst_len);
    for b in raw_inst.as_chunks::<52>().0 {
        let inst = read_instance(b, meshes_len)?;
        instances.push(inst);
    }

    let raw_lights = d.slice(lights_ptr, lights_len, 36)?;
    let mut lights = Vec::with_capacity(lights_len);
    for b in raw_lights.as_chunks::<36>().0 {
        lights.push(read_light(b)?);
    }

    Ok(Scene { meshes, instances, lights })
}

/// A `mesh-data` at `base`: its vertices (28 bytes each), indices, and where its parts are fastened
/// (24 bytes each), every one checked.
fn read_mesh(d: &Bytes<'_>, base: u32) -> Result<MeshData> {
    let (vptr, vlen) = (d.u32(base)?, d.u32(base + 4)? as usize);
    let (iptr, ilen) = (d.u32(base + 8)?, d.u32(base + 12)? as usize);
    if vlen > MOST_VERTICES || ilen > MOST_INDICES || !ilen.is_multiple_of(3) {
        return Err(format_err!("a mesh of {vlen} vertices and {ilen} indices is more than a mesh may be, or not of triangles"));
    }
    let raw_v = d.slice(vptr, vlen, 28)?;
    let mut vertices = Vec::with_capacity(vlen);
    for b in raw_v.as_chunks::<28>().0 {
        let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let pos = [f(0), f(4), f(8)];
        let normal = [f(12), f(16), f(20)];
        let material = Material::from_number(b[24]).ok_or_else(|| format_err!("vertex material {} is invalid", b[24]))?;
        if !pos.iter().chain(&normal).all(|v| v.is_finite() && v.abs() <= 256.0) {
            return Err(format_err!("a mesh vertex has a non-finite or out-of-range coordinate"));
        }
        vertices.push(Vertex { pos, normal, material, tint: [b[25], b[26], b[27]] });
    }
    let raw_i = d.slice(iptr, ilen, 4)?;
    let mut indices = Vec::with_capacity(ilen);
    for b in raw_i.as_chunks::<4>().0 {
        let idx = u32::from_le_bytes(*b);
        if idx as usize >= vlen {
            return Err(format_err!("a mesh has out-of-bounds vertex index {idx} (vertices: {vlen})"));
        }
        indices.push(idx);
    }
    let (fptr, flen) = (d.u32(base + 16)?, d.u32(base + 20)? as usize);
    if flen > MOST_FASTENED {
        return Err(format_err!("a mesh says of {flen} parts where they are fastened, at most {MOST_FASTENED}"));
    }
    let raw_f = d.slice(fptr, flen, 24)?;
    let mut fastened: Vec<Fastening> = Vec::with_capacity(flen);
    for b in raw_f.as_chunks::<24>().0 {
        let u = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let (first, at, to) = (u(0), [u(4), u(8), u(12)].map(f32::from_bits), u(16));
        let how = match b[20] {
            0 => Fixing::Stiff,
            1 => Fixing::Hanging,
            2 => Fixing::Moving,
            n => return Err(format_err!("a part is fastened in the way {n}, which is none of the engine's")),
        };
        let after = fastened.last().map_or(first == 0, |f| first > f.first);
        if !after || !first.is_multiple_of(3) || first as usize >= ilen {
            return Err(format_err!("a mesh of {ilen} indices has a part that begins at {first}: the first begins at 0, and each at a triangle after the last's"));
        }
        if !at.iter().all(|v| v.is_finite() && v.abs() <= 256.0) {
            return Err(format_err!("a part is fastened at a non-finite or out-of-range point"));
        }
        fastened.push(Fastening { first, at, to, how });
    }
    Ok(MeshData { vertices, indices, fastened })
}

fn read_instance(b: &[u8; 52], meshes_len: usize) -> Result<Instance> {
    let u = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let id = u(0);
    let mesh = u(4);
    if meshes_len > 0 && mesh as usize >= meshes_len {
        return Err(format_err!("instance references mesh {mesh}, only {meshes_len} exist"));
    }
    let pos = [f(8), f(12), f(16)];
    let mut rot = [f(20), f(24), f(28), f(32)];
    let scale = [f(36), f(40), f(44)];
    let solid = match b[48] {
        0 => false,
        1 => true,
        n => return Err(format_err!("instance solid bool was {n}")),
    };
    if !pos.iter().all(|v| v.is_finite() && (-128.0..=192.0).contains(v))
        || !rot.iter().all(|v| v.is_finite())
        || !scale.iter().all(|v| v.is_finite() && v.abs() <= 64.0)
    {
        return Err(format_err!("an instance has an out-of-range or non-finite transform"));
    }
    let rlen = (rot[0] * rot[0] + rot[1] * rot[1] + rot[2] * rot[2] + rot[3] * rot[3]).sqrt();
    if rlen > 1e-5 {
        for c in &mut rot {
            *c /= rlen;
        }
    } else {
        rot = [0.0, 0.0, 0.0, 1.0];
    }
    Ok(Instance { id, mesh, pos, rot, scale, solid })
}

fn read_light(b: &[u8; 36]) -> Result<Light> {
    let u = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let id = u(0);
    let pos = [f(4), f(8), f(12)];
    let raw_color = [f(16), f(20), f(24)];
    let raw_intensity = f(28);
    let raw_radius = f(32);
    if !pos.iter().all(|v| v.is_finite() && (-128.0..=192.0).contains(v))
        || !raw_color.iter().all(|v| v.is_finite())
        || !raw_intensity.is_finite()
        || !raw_radius.is_finite()
    {
        return Err(format_err!("a light has a non-finite or out-of-range value"));
    }
    let color = raw_color.map(|v| v.clamp(0.0, 1.0));
    let intensity = raw_intensity.clamp(0.0, 100_000.0);
    let radius = raw_radius.clamp(0.01, 64.0);
    Ok(Light { id, pos, color, intensity, radius })
}

/// How many bytes a `player-state` is, as the canonical ABI lays it out.
const PLAYER_BYTES: usize = 84;

fn write_player_state(buf: &mut [u8], p: &PlayerState) {
    let put_f = |buf: &mut [u8], o: usize, v: f32| buf[o..o + 4].copy_from_slice(&v.to_le_bytes());
    for (k, v) in [p.feet, p.eye, p.look, p.velocity].iter().flatten().enumerate() {
        put_f(buf, 4 * k, *v);
    }
    put_f(buf, 48, p.size);
    buf[52] = p.grounded as u8;
    buf[53] = p.holding_use as u8;
    buf[54] = 0;
    buf[55] = 0;
    buf[56..60].copy_from_slice(&p.target.to_le_bytes());
    for (k, v) in [p.aim, p.spin].iter().flatten().enumerate() {
        put_f(buf, 60 + 4 * k, *v);
    }
}

fn read_commands(d: Bytes<'_>, ret: u32) -> Result<Vec<Command>> {
    let (ptr, len) = (d.u32(ret)?, d.u32(ret + 4)? as usize);
    if len > MOST_COMMANDS {
        return Err(format_err!("the area emitted {len} commands in one step, more than the {MOST_COMMANDS} allowed"));
    }
    let raw = d.slice(ptr, len, 56)?;
    let mut out = Vec::with_capacity(len);
    for (idx, b) in raw.as_chunks::<56>().0.iter().enumerate() {
        let base = ptr + idx as u32 * 56;
        let cmd = match b[0] {
            0 => {
                let slice: &[u8; 52] = b[4..56].try_into().unwrap();
                Command::SetTransform(read_instance(slice, 0)?)
            }
            1 => {
                let id = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
                let vis = match b[8] {
                    0 => false,
                    1 => true,
                    n => return Err(format_err!("set-visible bool was {n}")),
                };
                Command::SetVisible(id, vis)
            }
            2 => {
                let id = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
                let sol = match b[8] {
                    0 => false,
                    1 => true,
                    n => return Err(format_err!("set-solid bool was {n}")),
                };
                Command::SetSolid(id, sol)
            }
            3 => {
                let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
                let mut dv = [f(4), f(8), f(12)];
                if !dv.iter().all(|v| v.is_finite()) {
                    return Err(format_err!("apply-impulse had a non-finite value"));
                }
                let mag = (dv[0] * dv[0] + dv[1] * dv[1] + dv[2] * dv[2]).sqrt();
                if mag > MAX_IMPULSE {
                    let s = MAX_IMPULSE / mag;
                    dv = [dv[0] * s, dv[1] * s, dv[2] * s];
                }
                Command::ApplyImpulse(dv)
            }
            4 => {
                let slice: &[u8; 36] = b[4..40].try_into().unwrap();
                Command::SetLight(read_light(slice)?)
            }
            5 => Command::Say(d.name(base + 4)?),
            6 => {
                let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
                let (forward, turn) = (f(4), f(8));
                if !forward.is_finite() || !turn.is_finite() {
                    return Err(format_err!("propel had a non-finite value"));
                }
                Command::Propel(forward.clamp(-MOST_PROPEL, MOST_PROPEL), turn.clamp(-MOST_TURN_RATE, MOST_TURN_RATE))
            }
            7 => {
                let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
                let seat = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
                let mut dv = [f(8), f(12), f(16)];
                if !dv.iter().all(|v| v.is_finite()) {
                    return Err(format_err!("jolt had a non-finite value"));
                }
                let mag = (dv[0] * dv[0] + dv[1] * dv[1] + dv[2] * dv[2]).sqrt();
                if mag > MAX_IMPULSE {
                    dv = dv.map(|v| v * MAX_IMPULSE / mag);
                }
                Command::Jolt(seat, dv)
            }
            8 => {
                let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
                let part = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
                let asked = PartInput { part, throttle: f(8), steer: f(12), brake: f(16) };
                if !(asked.throttle.is_finite() && asked.steer.is_finite() && asked.brake.is_finite()) {
                    return Err(format_err!("drive had a non-finite value"));
                }
                Command::Drive(asked.clamped())
            }
            // `tie`: its kind's name (8 bytes), whether it goes out (1, at 8), the other end's name
            // (8, at 12), its numbers (a list: 8, at 20); after the tag, at 4.
            9 | 10 => {
                let kind = d.name(base + 4)?;
                let outgoing = match b[12] {
                    0 => false,
                    1 => true,
                    n => return Err(format_err!("a tie's outgoing was {n}")),
                };
                let other = d.name(base + 16)?;
                let (vp, vn) = (d.u32(base + 24)?, d.u32(base + 28)? as usize);
                if kind.len() > crate::graph::LONGEST_KIND || other.len() > crate::graph::LONGEST_KIND || vn > crate::graph::MOST_VALUES {
                    return Err(format_err!("a tie's kind, other end or numbers were too long"));
                }
                let values: Vec<f32> = d.slice(vp, vn, 4)?.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
                if !values.iter().all(|v| v.is_finite()) {
                    return Err(format_err!("a tie had a non-finite number"));
                }
                let tie = crate::Tie { kind, outgoing, other, values };
                if b[0] == 9 { Command::Relate(tie) } else { Command::Unrelate(tie) }
            }
            tag => return Err(format_err!("unknown command tag {tag}")),
        };
        out.push(cmd);
    }
    Ok(out)
}

/// An area's memory, read with every pointer and length checked.
#[derive(Clone, Copy)]
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    /// `n` things of `size` bytes from `at`, aligned to 4 if larger than a byte.
    fn slice(&self, at: u32, n: usize, size: usize) -> Result<&[u8]> {
        if size > 1 && !at.is_multiple_of(4) {
            return Err(format_err!("the area answered with a pointer out of line"));
        }
        let end = n.checked_mul(size).and_then(|len| (at as usize).checked_add(len));
        end.and_then(|end| self.0.get(at as usize..end)).ok_or_else(|| format_err!("the area answered outside its memory"))
    }

    fn u32(&self, at: u32) -> Result<u32> {
        let b = self.slice(at, 1, 4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn f32(&self, at: u32) -> Result<f32> {
        Ok(f32::from_bits(self.u32(at)?))
    }

    /// A `string` at `at`: its pointer and its length, UTF-8, not too long.
    fn name(&self, at: u32) -> Result<String> {
        let (ptr, len) = (self.u32(at)?, self.u32(at + 4)? as usize);
        if len > LONGEST_NAME {
            return Err(format_err!("the area gave a name {len} bytes long, more than the {LONGEST_NAME} a name may be"));
        }
        let bytes = self.slice(ptr, len, 1)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| format_err!("the area gave a name that is not UTF-8"))
    }
}
