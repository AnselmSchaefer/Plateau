//! A rooted acorn. Two wet seconds add a shoot and then a crown.
//! Each stage keeps every earlier solid so a cut never needs the live guest.
//! The shoot and the trunk offer the tiny a hold between two stable anchors.
use plateau_sdk::{life::*, *};

struct Oak(u64);

// The flat tip is a seat for a tiny deck. Its ID follows the growing
// bough even though the old wood stays behind as a lower step.
fn tip(revision: u32) -> Point {
    point(0.3125, if revision == 1 { 0.1875 } else { 1.125 }, 0.0)
}

// The trunk is a hold for the tiny from its foot in the ground (anchor 1),
// so that whoever stands beside it, downhill too, can take it, up to where
// the bough leaves it (anchor 2, the bough's first cap), which rises as the
// oak grows. Anchor 3 marks the living root tip underground so only a viable
// rooted piece can resprout after a cut. Anchors lie on the surface: the
// hold's foot is the root's lowest cap too.
/// The root's top cap.
const COLLAR: Point = Point { x: 0.0, y: 0.04, z: 0.0 };
// Bottom of the collar ellipsoid. Even a well-anchored root cannot
// sprout if the entire collar was sawn away.
const ROOT_NECK: Point = Point { x: 0.0, y: -0.005, z: 0.0 };
const ROOT_TIP: Point = Point { x: 0.0, y: -0.2, z: 0.0 };

fn base_stage(revision: u32) -> u32 {
    match revision {
        0 => 0,
        1 | 3 | 4 | 7 | 8 => 1,
        2 | 5 | 6 | 9 | 10 => 2,
        _ => 0,
    }
}

fn has_coppice(revision: u32) -> bool {
    matches!(revision, 4 | 6 | 8 | 10)
}

fn thickness(revision: u32) -> f32 {
    if base_stage(revision) == 1 { 0.012 } else { 0.039 }
}

fn fork(revision: u32) -> Point {
    point(0.0, tip(base_stage(revision)).y - 3.0 * thickness(revision), 0.0)
}

fn trunk(revision: u32) -> Vec<Climb> {
    let base = base_stage(revision);
    if base == 0 || matches!(revision, 3..=6) {
        return vec![];
    }
    let reach = if base == 1 { 0.05 } else { 0.2 };
    vec![Climb::new("trunk", ROOT_TIP, fork(base), reach, 0.0085, 0.1)]
}

fn bough(revision: u32) -> MeshBuilder {
    let mut wood = MeshBuilder::new();
    wood.tint(157, 111, 66);
    let at = tip(revision);
    let r = thickness(revision);
    wood.sweep_tube(&[
        (fork(revision), r),
        (point(0.22, at.y - 1.5 * r, 0.0), 0.8 * r),
        (point(at.x, at.y - 0.016, 0.0), 0.009),
    ], 8, true, Material::Wood);
    wood.cuboid(point(at.x, at.y - 0.012, 0.0), point(0.04, 0.012, 0.035), Material::Wood);
    wood
}

fn shape(seed: u64, revision: u32) -> Scene {
    let base = base_stage(revision);
    let mut scene = SceneBuilder::new();
    let mut add = |mesh: MeshBuilder, solid| {
        let index = scene.add_mesh(mesh.build());
        scene.place(index, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), solid);
    };
    let mut root = MeshBuilder::new();
    root.tint(162, 85, 32);
    root.sweep_tube(&[(ROOT_TIP, 0.012), (COLLAR, 0.032)], 10, true, Material::Wood);
    root.ellipsoid(point(0.0, 0.04, 0.0), point(0.04, 0.045, 0.04), 10, 6, Material::Wood);
    root.tint(89, 49, 26);
    root.ellipsoid(point(0.0, 0.068, 0.0), point(0.043, 0.021, 0.043), 10, 5, Material::Wood);
    add(root, true);
    if base >= 1 {
        let mut shoot = MeshBuilder::new();
        shoot.tint(172, 129, 68);
        // From in the ground, and wider than the acorn's cup: a tiny climbs past that.
        shoot.sweep_tube(&[
            (point(0.0, -0.19, 0.0), 0.05), (point(0.0, 0.08, 0.0), 0.046), (point(0.0, 0.13, 0.0), 0.021), (point(0.0, 0.25, 0.0), 0.012),
        ], 10, true, Material::Wood);
        add(shoot, true);
        add(bough(1), true);
        let mut leaves = MeshBuilder::new();
        if base == 1 {
            leaves.tint(154, 209, 67);
            for side in [-1.0, 1.0] {
                leaves.stiff(point(0.0, 0.22 + side * 0.012, 0.0));
                leaves.ellipsoid(point(0.052 * side, 0.229 + side * 0.02, 0.0), point(0.056, 0.022, 0.033), 8, 5, Material::Leaf);
            }
        } else {
            let mut wood = MeshBuilder::new();
            wood.tint(168, 130, 97);
            wood.sweep_tube(&[
                // From in the ground, which it grows into: on a slope nothing shows under it.
                (point(0.0, -0.19, 0.0), 0.18), (point(0.0, 0.055, 0.0), 0.17), (point(0.0, 0.6, 0.0), 0.13),
                (point(0.0, 1.75, 0.0), 0.1), (point(0.0, 3.0, 0.0), 0.04),
            ], 12, true, Material::Wood);
            add(wood, true);
            let mut wood = MeshBuilder::new();
            wood.tint(168, 130, 97);
            add(bough(2), true);
            let mut rng = Seeds::of(seed, 1);
            for i in 0..5 {
                let a = TAU * i as f32 / 5.0 + rng.next(-0.2, 0.2);
                let (x, z) = (cos(a), sin(a));
                let y = 1.34 + 0.16 * i as f32;
                let tip = point(0.85 * x, y + 0.64, 0.85 * z);
                wood.sweep_tube(&[
                    (point(0.0, y, 0.0), 0.074), (point(0.42 * x, y + 0.2, 0.42 * z), 0.052), (tip, 0.021),
                ], 8, true, Material::Wood);
                leaves.tint(112, 160 + i * 13, 61);
                leaves.stiff(point(0.8 * x, y + 0.59, 0.8 * z));
                leaves.ellipsoid(tip + point(0.0, 0.21, 0.0), point(0.71, 0.5, 0.68), 10, 6, Material::Leaf);
            }
            leaves.tint(175, 215, 91);
            leaves.stiff(point(0.0, 2.95, 0.0));
            leaves.ellipsoid(point(0.0, 3.05, 0.0), point(0.95, 0.65, 0.96), 12, 8, Material::Leaf);
            add(wood, true);
        }
        add(leaves, false);
    }
    if has_coppice(revision) {
        let mut sprout = MeshBuilder::new();
        sprout.tint(164, 128, 66);
        sprout.sweep_tube(&[
            (point(0.0, 0.035, 0.0), 0.018),
            (point(0.0, 0.09, 0.0), 0.018),
            (point(0.16, 0.24, 0.0), 0.016),
            (point(0.24, 0.52, 0.0), 0.012),
        ], 8, true, Material::Wood);
        add(sprout, true);
        let mut fresh = MeshBuilder::new();
        fresh.tint(148, 212, 72);
        fresh.stiff(point(0.236, 0.505, 0.0));
        fresh.ellipsoid(point(0.24, 0.56, 0.0), point(0.14, 0.09, 0.14), 8, 5, Material::Leaf);
        add(fresh, false);
    }
    scene.build()
}

impl Element for Oak {
    fn new(seed: u64) -> Self { Self(seed) }
    fn name(&self) -> &str { "Growing oak" }
    fn lifecycle(&self) -> Option<&dyn Lifecycle> { Some(self) }
    fn scene(&self) -> Scene { shape(self.0, param(&params(), 0, 0.0) as u32) }
    fn affordances(&self) -> Affordances {
        Affordances { seats: vec![], controls: vec![], climbs: trunk(param(&params(), 0, 0.0) as u32) }
    }
}

fn stage(revision: u32, tick: u64) -> Result<Start, Failure> {
    let height = *[0, 250, 3000, 250, 520, 3000, 520, 250, 520, 3000, 520].get(revision as usize).ok_or(Failure::UnknownForm)?;
    let value = Life { form_id: revision as u16 + 1, state: counter(1, height) };
    let wakes = matches!(revision, 0 | 1 | 3 | 5 | 7 | 9);
    let wake_at = if wakes { Some(tick.checked_add(60).ok_or(Failure::BadDeadline)?) } else { None };
    Ok(Start { value, wake_at })
}

impl Lifecycle for Oak {
    fn describe_forms(&self) -> Definition {
        let growing = |id, name: &str, at| Form {
            id, name: name.into(), events: Subscriptions::default(),
            probes: vec![
                Probe { id: 1, at: point(0.0, 0.015, 0.0), need: Fact::Wet, required: true },
                Probe { id: 2, at, need: Fact::Occupied, required: true },
            ],
        };
        let resting = |id, name: &str| Form {
            id, name: name.into(), events: Subscriptions::default(), probes: vec![],
        };
        Definition {
            forms: vec![
                growing(1, "acorn", point(0.0, 0.2, 0.0)),
                growing(2, "sapling", point(0.0, 1.5, 0.0)),
                resting(3, "mature oak"),
                growing(4, "sapling stump", point(0.24, 0.45, 0.0)),
                resting(5, "resprouted sapling"),
                growing(6, "oak stump", point(0.24, 0.45, 0.0)),
                resting(7, "resprouted oak"),
                growing(8, "pruned sapling", point(0.24, 0.45, 0.0)),
                resting(9, "resprouted tall sapling"),
                growing(10, "pruned oak", point(0.24, 0.45, 0.0)),
                resting(11, "resprouted tall oak"),
            ],
            parameters: vec![Parameter { id: 1, name: "body revision".into(), low: 0.0, high: 10.0, initial: 0.0 }],
            // The room it asks for, every seed's crown in it: a bough's tip 0.85 m out,
            // and its leaves 0.71 m across and 0.68 m deep beyond that; the crown's top.
            mature: Some(MatureSize { lo: point(-1.56, -0.2, -1.53), hi: point(1.56, 3.7, 1.53) }),
            stocked: 0,
        }
    }
    fn initial(&self, _: DefinitionInput, _: u16, now: Context) -> Result<Start, Failure> {
        if now.revision > 2 {
            return Err(Failure::UnknownForm);
        }
        stage(now.revision, now.tick)
    }
    fn validate_life(&self, input: DefinitionInput, current: Life) -> Result<(), Failure> {
        let expected = stage(input.params[0] as u32, 0)?.value;
        if current.form_id != expected.form_id || current.state != expected.state {
            return Err(Failure::BadState);
        }
        Ok(())
    }
    fn respond(&self, _: DefinitionInput, _: Life, cause: Cause, now: Context) -> Result<Proposal, Failure> {
        if !matches!(cause, Cause::Wake) || now.samples.len() != 2 { return Err(Failure::BadReference) }
        if !matches!(now.revision, 0 | 1 | 3 | 5 | 7 | 9) { return Err(Failure::BadState) }
        let wet = now.samples[0].value.ok_or(Failure::Unavailable)?;
        if wet && now.samples[1].value != Some(false) { return Err(Failure::Occupied) }
        Ok(Proposal {
            next: stage(now.revision + u32::from(wet), now.tick)?,
            spend: 0, revise_body: wet, commands: vec![], births: vec![],
        })
    }
    fn describe_body(&self, input: DefinitionInput, current: Life, revision: u32) -> Result<Body, Failure> {
        let seed = input.seed;
        self.validate_life(input, current)?;
        let base = base_stage(revision);
        let mut anchors = vec![
            Anchor { id: 3, at: ROOT_TIP, part_id: None },
            Anchor { id: 4, at: ROOT_NECK, part_id: None },
        ];
        let climbs = trunk(revision);
        if !climbs.is_empty() {
            anchors.push(Anchor { id: 1, at: ROOT_TIP, part_id: None });
            anchors.push(Anchor { id: 2, at: fork(base), part_id: None });
        }
        if matches!(revision, 1 | 2) {
            anchors.push(Anchor { id: 7, at: tip(base), part_id: None });
        }
        let climb_anchors = climbs.iter().map(|_| (1, 2)).collect();
        Ok(Body {
            shape: shape(seed, revision), parts: vec![], part_ids: vec![], anchors,
            offers: Affordances { seats: vec![], controls: vec![], climbs }, seat_anchors: vec![], control_anchors: vec![],
            climb_anchors,
        })
    }
    fn partition(&self, _: DefinitionInput, current: Life, _: Separation, pieces: Vec<Fragment>, now: Context) -> Result<Vec<Survivor>, Failure> {
        // Only a viable rooted fragment (retaining the living root anchor, grounded in soil,
        // with enough living wood) can resprout. Detached trunks, branches, upper stump slices,
        // uprooted roots, and already-resprouted stumps become inert wood.
        let stump_rev = match current.form_id {
            1 => 0,
            2 | 4 | 8 => 3,
            3 | 6 | 10 => 5,
            _ => return Ok(vec![]),
        };
        let mut out = Vec::new();
        for frag in pieces {
            if frag.supported && frag.anchors.contains(&3) && frag.anchors.contains(&4) && frag.mass_kg >= 0.02 {
                // A tall stump still offers the original climb between its two ends.
                let tall = frag.anchors.contains(&1) && frag.anchors.contains(&2);
                let stump_rev = if tall { stump_rev + 4 } else { stump_rev };
                out.push(Survivor { index: frag.index, next: stage(stump_rev, now.tick)?, stock: 0 });
            }
        }
        Ok(out)
    }
}
element!(Oak);
