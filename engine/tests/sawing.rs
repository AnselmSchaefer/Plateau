//! A saw taken to a thing again and again (`docs/HAND_FINDINGS.md`, G72 and G75; `docs/FIX_PLAN.md`,
//! group 9): each bit of it, wood and leaf, is in one of the pieces only, however many cuts it has seen,
//! and what is left of a limb is sawn off as the limb was. Asked of every element there is.

use std::collections::BTreeSet;
use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::compose::CompiledElement;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::live::{Action, Actor, Outcome, Summary, World};
use plateau_engine::mesh_sdf::MeshSdf;
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::scene::instance_local_to_world;
use plateau_engine::{Limits, Material, laws};

const PERSON: f32 = 1.7;

fn open() -> (World, Body) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
    let mut world = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
    let body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    (world, body)
}

/// Every element there is, carried or made, that has a solid of its own to saw.
fn all() -> Vec<String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found: Vec<String> = Vec::new();
    for dir in ["elements/modules", "made/elements"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap().flatten() {
            let name = entry.file_name().into_string().unwrap();
            let module = if name.ends_with(".wasm") { format!("{dir}/{name}") } else { format!("{dir}/{name}/element.wasm") };
            if module.ends_with(".wasm") && root.join(&module).is_file() {
                found.push(module);
            }
        }
    }
    found.sort();
    found.retain(|m| {
        let el = CompiledElement::load(m, &std::fs::read(root.join(m)).unwrap(), Limits::default()).unwrap();
        MeshSdf::from_solid_scene(&el.preview_scene).is_some()
    });
    found
}

fn plant(module: &str) -> bool {
    ["oak", "tree", "willow"].iter().any(|n| module.contains(n)) && !module.contains("door")
}

fn place(world: &mut World, body: &mut Body, module: &str, scale: f32) -> Outcome {
    let lawn = world.ground_height(42.0, 44.0).unwrap();
    let place = Action::Place { module: module.into(), pos: [42.0, lawn, 44.0], yaw: 0.0, rot: None, scale, fitted: false, opening: None, seed: Some(7), params: Vec::new() };
    world.apply_settled(Actor { id: "local", body }, place)
}

/// What there is of an element: its solid as made (and as planes cut it), what is carved from it, what
/// is fastened to it.
struct Piece {
    id: u32,
    solid: MeshSdf,
    edits: Vec<plateau_engine::edit::Edit>,
    parts: Vec<[u32; 3]>,
    kg: f32,
    lo: [f32; 3],
    hi: [f32; 3],
}

impl Piece {
    fn of(world: &World, id: u32) -> Option<Piece> {
        let scene = world.runtime.local_scene_of(id)?;
        let phys = world.physics_of(id)?;
        let mut parts = Vec::new();
        for inst in &scene.instances {
            for (f, _) in scene.meshes[inst.mesh as usize].parts().filter(|(f, _)| f.to == 0) {
                parts.push(instance_local_to_world(f.at, inst).map(f32::to_bits));
            }
        }
        let edits = world.find(id)?.local_edits.clone();
        Some(Piece { id, solid: MeshSdf::from_solid_scene(scene)?, edits, parts, kg: phys.world_mass_kg, lo: phys.local_lo, hi: phys.local_hi })
    }

    fn deep(&self, p: [f32; 3]) -> f32 {
        let there = self.solid.sample(p, f32::INFINITY).unwrap();
        self.edits.iter().fold(there, |a, e| e.apply(p, a)).distance
    }

    /// Where one sees it, looking from `from` along `dir`.
    fn seen(&self, from: [f32; 3], dir: [f32; 3], far: f32) -> Option<[f32; 3]> {
        let mut t = 0.0;
        for _ in 0..200 {
            let p = [0, 1, 2].map(|a| from[a] + t * dir[a]);
            let d = self.deep(p);
            if d < 1e-4 {
                return Some(p);
            }
            t += d;
            if t > far {
                return None;
            }
        }
        None
    }
}

/// What was just placed, and what came fitted in it (a car's engine, a shovel's blade): things of their own,
/// which are not sawn as it is.
fn placed(world: &World, put: &Outcome) -> (u32, BTreeSet<u32>) {
    let Outcome::Done(put) = put else { panic!("{put:?}") };
    let fitted: BTreeSet<u32> = put.added.iter().flat_map(|&id| world.pieces_of(id)).map(|(_, piece)| piece).collect();
    (*put.added.iter().find(|id| !fitted.contains(id)).unwrap(), fitted)
}

fn pieces(world: &World, but: &BTreeSet<u32>) -> Vec<Piece> {
    world.placed.iter().filter(|p| !but.contains(&p.id)).filter_map(|p| Piece::of(world, p.id)).collect()
}

/// Numbers in 0..1, the same every time.
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn way(&mut self) -> [f32; 3] {
        loop {
            let v = [0; 3].map(|_| 2.0 * self.next() - 1.0);
            let l = v.iter().map(|c| c * c).sum::<f32>().sqrt();
            if (0.1..1.0).contains(&l) {
                return v.map(|c| c / l);
            }
        }
    }
}

fn less(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|k| a[k] - b[k])
}

fn length(v: [f32; 3]) -> f32 {
    v.iter().map(|c| c * c).sum::<f32>().sqrt()
}

/// `K` at `hit` (in the element's frame), looking along `dir`.
fn saw(world: &mut World, body: &mut Body, id: u32, hit: [f32; 3], dir: [f32; 3]) -> Outcome {
    let tf = world.find(id).unwrap().transform();
    let at = tf.local_to_world_point(hit);
    let of = Piece::of(world, id).unwrap().solid.sample(hit, f32::INFINITY).unwrap().material;
    let tool = if matches!(of, Material::Stone | Material::Soil) { Tool::Pickaxe } else { Tool::Saw };
    world.apply_settled(Actor { id: "local", body }, Action::Cut { id, hit: at, dir: tf.local_to_world_dir(dir), tool, material: None })
}

/// Points of the solid of `whole`: spread through it, and just within its surface, its thin ends too.
fn grains(world: &World, whole: &Piece) -> Vec<[f32; 3]> {
    let mut dice = Dice(5);
    let mut out = Vec::new();
    for _ in 0..6000 {
        let p = [0, 1, 2].map(|a| whole.lo[a] + dice.next() * (whole.hi[a] - whole.lo[a]));
        out.push(p);
    }
    let scene = world.runtime.local_scene_of(whole.id).unwrap();
    let long = length(less(whole.hi, whole.lo));
    for inst in scene.instances.iter().filter(|i| scene.is_body(i)) {
        let mesh = &scene.meshes[inst.mesh as usize];
        for t in mesh.indices.chunks(3).step_by(1 + mesh.indices.len() / 6000) {
            let v = [0, 1, 2].map(|k| instance_local_to_world(mesh.vertices[t[k] as usize].pos, inst));
            let (e, f) = (less(v[1], v[0]), less(v[2], v[0]));
            let n = [e[1] * f[2] - e[2] * f[1], e[2] * f[0] - e[0] * f[2], e[0] * f[1] - e[1] * f[0]];
            let l = length(n);
            if l > 1e-12 {
                for s in [1.0f32, -1.0] {
                    out.push([0, 1, 2].map(|k| (v[0][k] + v[1][k] + v[2][k]) / 3.0 + s * 0.0008 * long * n[k] / l));
                }
            }
        }
    }
    out.retain(|p| whole.deep(*p) < -0.0004 * long);
    out
}

/// What a cut leaves of a thing's parts hangs on where each says it is fastened: said in the air, a part is
/// kept by no piece (a saw bench's sash went as it was sawn). Asked of every element there is, as
/// `plateau check-element` asks it of the one that is being made.
#[test]
fn every_part_of_everything_is_fastened_in_a_solid() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut wrong = Vec::new();
    let all = all();
    for module in &all {
        let el = CompiledElement::load(module, &std::fs::read(root.join(module)).unwrap(), Limits::default()).unwrap();
        for seed in [7, 8, 9] {
            if let Err(why) = laws::fastened(&el, seed, &[]).unwrap() {
                wrong.push(format!("{module}, seed {seed}: {why}"));
            }
        }
    }
    assert!(all.len() > 20 && wrong.is_empty(), "of {}: {wrong:#?}", all.len());
}

/// The second bough sawn off an oak came down with a copy of another bough's leaves and end (G72). Any
/// row of cuts, on any element: each grain of its solid is in one piece only, and each leaf; the pieces
/// weigh no more than it did, and each says how far it reaches.
#[test]
fn whatever_row_of_cuts_it_has_seen_each_bit_of_it_is_in_one_piece_only() {
    let (mut world, mut body) = open();
    let empty = world.state();
    let (mut wrong, mut asked, mut sawn) = (Vec::new(), 0, 0);
    for module in all().into_iter() {
        let mut cuts = 0;
        for row in 0..if plant(&module) { 6u64 } else { 2 } {
            world.restore(&empty).unwrap();
            let put = place(&mut world, &mut body, &module, if module.contains("spreading") { 0.6 } else { 1.0 });
            if !put.is_done() {
                break;
            }
            let (id, fitted) = placed(&world, &put);
            let weighed: Vec<f32> = fitted.iter().map(|&p| world.physics_of(p).unwrap().world_mass_kg).collect();
            let whole = Piece::of(&world, id).unwrap();
            let grains = grains(&world, &whole);
            assert!(grains.len() > 200, "{module}: {} grains", grains.len());
            let long = length(less(whole.hi, whole.lo));
            let mut dice = Dice(row + 1);
            let mut done = 0;
            for _ in 0..40 {
                // At the largest piece, or now and then another.
                let mut now = pieces(&world, &fitted);
                now.sort_by(|a, b| b.kg.total_cmp(&a.kg));
                let at = &now[if dice.next() < 0.8 { 0 } else { now.len() - 1 }];
                let to = grains[(dice.next() * grains.len() as f32) as usize];
                let dir = dice.way();
                let Some(hit) = at.seen([0, 1, 2].map(|a| to[a] - long * dir[a]), dir, 2.0 * long) else { continue };
                let id = at.id;
                let Outcome::Done(Summary { said, .. }) = saw(&mut world, &mut body, id, hit, dir) else { continue };
                (done, cuts) = (done + 1, cuts + 1);
                let now = pieces(&world, &fitted);
                let what = format!("{module}, row {row}, cut {done} at {hit:.2?} ({said:?}, {} pieces)", now.len());
                let mut leaves: Vec<_> = now.iter().flat_map(|p| p.parts.clone()).collect();
                let mut made = whole.parts.clone();
                leaves.sort_unstable();
                made.sort_unstable();
                if leaves != made {
                    wrong.push(format!("{what}: {} parts, {} as made", leaves.len(), made.len()));
                }
                let (mut twice, mut nowhere, mut beyond) = (0, 0, 0);
                let mut first = None;
                for &g in &grains {
                    let has: Vec<&Piece> = now.iter().filter(|p| p.deep(g) < -0.0002 * long).collect();
                    twice += usize::from(has.len() > 1);
                    if has.len() > 1 && first.is_none() { first = Some((g, has.iter().map(|p| (p.id, p.deep(g))).collect::<Vec<_>>())); }
                    nowhere += usize::from(now.iter().all(|p| p.deep(g) > 0.0));
                    beyond += has.iter().filter(|p| (0..3).any(|a| g[a] < p.lo[a] - 1e-3 * long || g[a] > p.hi[a] + 1e-3 * long)).count();
                }
                // What went with one piece is gone from every other: far within the one, it is far from them.
                let deep = 0.012 * long;
                let ghosts = grains.iter().filter(|g| now.iter().any(|p| p.deep(**g) < -deep) && now.iter().any(|p| (0.0..0.15 * deep).contains(&p.deep(**g)))).count();
                if ghosts * 200 > grains.len() {
                    wrong.push(format!("{what}: {ghosts} of {} grains as if they were there still", grains.len()));
                }
                if twice > 0 {
                    wrong.push(format!("{what}: {twice} of {} grains in two pieces, as {first:.3?}", grains.len()));
                }
                if nowhere * 200 > grains.len() {
                    wrong.push(format!("{what}: {nowhere} of {} grains gone", grains.len()));
                }
                if beyond > 0 {
                    wrong.push(format!("{what}: {beyond} of {} grains outside the box their piece says it is in", grains.len()));
                }
                let kg: f32 = now.iter().map(|p| p.kg).sum();
                if (kg - whole.kg).abs() > 0.03 * whole.kg {
                    wrong.push(format!("{what}: {kg} kg, {} as made", whole.kg));
                }
                let left: Vec<f32> = fitted.iter().filter_map(|&p| Some(world.physics_of(p)?.world_mass_kg)).collect();
                if left != weighed {
                    wrong.push(format!("{what}: what was fitted in it weighs {left:?} kg, {weighed:?} before"));
                }
                if done == 5 {
                    break;
                }
            }
        }
        asked += usize::from(cuts > 0);
        sawn += cuts;
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    assert!(asked >= 20 && sawn > 200, "{asked} elements, {sawn} cuts");
}

/// The most that is left of `id` in one, once sawn at `hit`: how much, or what was said instead.
fn most_left(world: &mut World, body: &mut Body, id: u32, hit: [f32; 3], dir: [f32; 3]) -> Result<f32, String> {
    match saw(world, body, id, hit, dir) {
        Outcome::Done(s) => Ok(s.added.iter().filter_map(|&id| world.physics_of(id)).map(|p| p.world_mass_kg).fold(0.0, f32::max)),
        Outcome::Denied(why) => Err(why),
        o => Err(format!("{o:?}")),
    }
}

/// What `K` at `hit` takes off `id`, if it takes a limb off by itself: that piece and what stays; or what
/// it says instead.
fn limb_off(world: &mut World, body: &mut Body, id: u32, hit: [f32; 3], dir: [f32; 3]) -> Result<[Piece; 2], String> {
    match saw(world, body, id, hit, dir) {
        Outcome::Done(s) if s.said.as_ref().is_some_and(|s| s.starts_with("sawed a piece off")) => {
            let [stays, off] = s.added[..2] else { return Err("no two pieces".into()) };
            match (Piece::of(world, stays), Piece::of(world, off)) {
                (Some(stays), Some(off)) => Ok([off, stays]),
                _ => Err("fell to pieces".into()),
            }
        }
        Outcome::Done(s) => Err(s.said.unwrap_or_default()),
        Outcome::Denied(why) => Err(why),
        _ => Err(String::new()),
    }
}

/// `K` at the stub of a bough sawn off before took the whole crown (G75): a stub is too short to be sawn
/// through like a limb. Any limb of any element, sawn off and then sawn at again nearer to what bears
/// it, or at the face of the cut: the stub comes off, or too little would, and never much more than did when
/// there was all of it.
#[test]
fn the_stub_of_a_limb_comes_off_as_the_limb_did() {
    let (mut world, mut body) = open();
    let empty = world.state();
    let (mut wrong, mut stubs, mut faces, mut refused) = (Vec::new(), 0, 0, 0);
    for module in all().into_iter() {
        world.restore(&empty).unwrap();
        let put = place(&mut world, &mut body, &module, if module.contains("spreading") { 0.6 } else { 1.0 });
        if !put.is_done() {
            continue;
        }
        let (id, _) = placed(&world, &put);
        let from = world.state();
        let whole = Piece::of(&world, id).unwrap();
        let grains = grains(&world, &whole);
        let long = length(less(whole.hi, whole.lo));
        let mut dice = Dice(11);
        // Its limbs, as they come off the whole thing: where aimed, and what came.
        let mut limbs: Vec<([f32; 3], [f32; 3], Piece)> = Vec::new();
        for _ in 0..if plant(&module) { 60 } else { 25 } {
            let to = grains[(dice.next() * grains.len() as f32) as usize];
            let dir = dice.way();
            let Some(hit) = whole.seen([0, 1, 2].map(|a| to[a] - long * dir[a]), dir, 2.0 * long) else { continue };
            world.restore(&from).unwrap();
            if let Ok([off, _]) = limb_off(&mut world, &mut body, id, hit, dir) {
                limbs.push((hit, dir, off));
            }
        }
        let (mut its, mut its_faces) = (0, 0);
        for (hit, dir, off) in &limbs {
            // Nearer what bears it on the same limb: what comes off there has this place on it.
            let nearer: Vec<_> = limbs.iter().filter(|(_, _, more)| more.kg > 1.05 * off.kg && more.deep(*hit) < 0.002 * long).take(3).collect();
            world.restore(&from).unwrap();
            let stood = world.find(id).unwrap().transform();
            let Ok([_, stays]) = limb_off(&mut world, &mut body, id, *hit, *dir) else { continue };
            // (Fallen over, it may lie on the stub: what holds a thing up is no limb of it.)
            if world.find(stays.id).unwrap().transform() != stood {
                continue;
            }
            let sawn = world.state();
            for (at, along, more) in nearer.iter().filter(|(at, _, _)| stays.deep(*at) < 0.001 * long) {
                world.restore(&sawn).unwrap();
                its += 1;
                match most_left(&mut world, &mut body, stays.id, *at, *along) {
                    Ok(kg) if kg >= stays.kg - (2.0 * more.kg).max(0.2 * whole.kg) => {}
                    Err(why) if why.starts_with("too little would come off") => refused += 1,
                    got => wrong.push(format!("{module}: {hit:.2?} sawn ({:.2} kg), then {at:.2?} ({:.2} kg): {got:?} of {:.2} kg", off.kg, more.kg, stays.kg)),
                }
            }
            // The face of the cut, looked at straight on where it is widest: what is on the outside now and
            // was not. Where less than its own thickness is left behind it, it is what bore the limb that
            // is aimed at. (Asked of plants: what bears a limb of a made thing may be a rail between two
            // posts, or a block, which do not come off by themselves.)
            if !plant(&module) {
                continue;
            }
            let on_face = |dice: &mut Dice| {
                let p = [0, 1, 2].map(|a| hit[a] + 0.12 * long * (dice.next() - 0.5));
                (whole.deep(p) < -0.004 * long && stays.deep(p).abs() < 0.0015 * long).then(|| (whole.deep(p), p))
            };
            let faced = (0..2000).filter_map(|_| on_face(&mut dice)).min_by(|a, b| a.0.total_cmp(&b.0)).and_then(|(deep, p)| {
                let e = 0.001 * long;
                let out = [0, 1, 2].map(|a| { let (mut q, mut r) = (p, p); (q[a], r[a]) = (p[a] + e, p[a] - e); stays.deep(q) - stays.deep(r) });
                let dir = out.map(|c| -c / length(out).max(1e-9));
                let borne = (1..=8).any(|k| whole.deep([0, 1, 2].map(|a| p[a] - 0.25 * k as f32 * deep * dir[a])) < 1.4 * deep);
                let face = stays.seen([0, 1, 2].map(|a| p[a] - 0.01 * long * dir[a]), dir, 0.05 * long)?;
                (!borne).then_some((face, dir))
            });
            let Some((face, dir)) = faced else { continue };
            world.restore(&sawn).unwrap();
            its_faces += 1;
            match most_left(&mut world, &mut body, stays.id, face, dir) {
                Ok(kg) if kg >= 0.8 * stays.kg => {}
                Err(why) if why.starts_with("too little would come off") => refused += 1,
                got => wrong.push(format!("{module}: {hit:.2?} sawn ({:.2} kg), then its face {face:.2?}: {got:?} of {:.2} kg", off.kg, stays.kg)),
            }
        }
        (stubs, faces) = (stubs + its, faces + its_faces);
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    assert!(stubs > 60 && faces > 20 && 4 * refused < stubs + faces, "{stubs} stubs and {faces} faces of cuts, {refused} times too little");
}

/// As the tester did (G72): one bough of an oak sawn off, then another. The second came down with a
/// tuft of a third bough, which the tree kept too.
#[test]
fn a_second_bough_comes_down_with_its_own_leaves_alone() {
    let (mut world, mut body) = open();
    let put = place(&mut world, &mut body, "elements/modules/spreading-oak.wasm", 0.6);
    let (id, _) = placed(&world, &put);
    let from = world.state();
    let whole = Piece::of(&world, id).unwrap();
    // Each bough, aimed at level from outside, by the leaves fastened to it.
    let boughs: Vec<([f32; 3], [f32; 3])> = whole
        .parts
        .iter()
        .filter_map(|at| {
            let at = at.map(f32::from_bits);
            let out = length([at[0], 0.0, at[2]]);
            let dir = [-at[2] / out, 0.0, at[0] / out];
            let to = [0.6 * at[0], at[1] - 0.25, 0.6 * at[2]];
            Some((whole.seen([0, 1, 2].map(|a| to[a] - 1.5 * dir[a]), dir, 3.0)?, dir))
        })
        .collect();
    let mut pairs = 0;
    for (i, first) in boughs.iter().enumerate() {
        for second in boughs.iter().skip(i + 1) {
            world.restore(&from).unwrap();
            let Ok([one, tree]) = limb_off(&mut world, &mut body, id, first.0, first.1) else { continue };
            if tree.deep(second.0) > 0.002 {
                continue;
            }
            let Ok([two, tree]) = limb_off(&mut world, &mut body, tree.id, second.0, second.1) else { continue };
            pairs += 1;
            let mut all = [one.parts, two.parts, tree.parts].concat();
            let mut made = whole.parts.clone();
            all.sort_unstable();
            made.sort_unstable();
            assert_eq!(all, made, "{first:.2?}, then {second:.2?}");
        }
    }
    assert!(pairs >= 3, "{pairs} pairs of boughs");
}
