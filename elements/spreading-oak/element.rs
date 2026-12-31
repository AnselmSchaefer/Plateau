//! A remix of the oak tree (`elements/tree`): the same oak, and over wet ground it goes on to put
//! out one more bough, low and to the east, with its leaves.
//!
//! Its first form has the oak's own wood, corner for corner: `trunk_and_canopy` is that element's
//! code, drawing the same numbers in the same order. So an oak standing already, and whatever has
//! been carved into it, can be upgraded to this one (`Action::Upgrade`). A growing body is still
//! wood: it neither sways nor rustles as the oak does.
use plateau_sdk::{life::*, *};

struct Oak(u64);

/// Where the new bough leaves the trunk, how high, and where it ends.
const FORK: f32 = 1.55;
const TIP: Point = Point { x: 2.0, y: 1.95, z: 0.0 };

fn trunk_and_canopy(seed: u64) -> (MeshBuilder, MeshBuilder) {
    let mut s = Seeds::of(seed, 1);
    let lean_x = s.next(-0.18, 0.18);
    let lean_z = s.next(-0.18, 0.18);
    let height = s.next(4.2, 5.2);

    // Mesh 0: flared root buttresses, slightly curved trunk, and main limbs (solid wood).
    let mut trunk = MeshBuilder::new();
    trunk.tint(215, 198, 178);
    trunk.sweep_tube(
        &[
            (point(0.0, -0.25, 0.0), 0.44),
            (point(0.0, 0.12, 0.0), 0.34),
            (point(lean_x * 0.3, height * 0.32, lean_z * 0.3), 0.25),
            (point(lean_x * 0.7, height * 0.62, lean_z * 0.7), 0.20),
            (point(lean_x, height * 0.84, lean_z), 0.14),
        ],
        10,
        true,
        Material::Wood,
    );
    // Four buttress roots anchoring into uneven ground.
    for i in 0..4 {
        let a = i as f32 * (TAU * 0.25) + s.next(-0.25, 0.25);
        let (ca, sa) = (cos(a), sin(a));
        trunk.tint(195, 180, 160);
        trunk.sweep_tube(
            &[
                (point(ca * 0.16, 0.45, sa * 0.16), 0.14),
                (point(ca * 0.46, 0.10, sa * 0.46), 0.11),
                (point(ca * 0.78, -0.22, sa * 0.78), 0.06),
            ],
            6,
            true,
            Material::Wood,
        );
    }
    // Five spreading boughs.
    let mut crown_pts = Vec::new();
    for i in 0..5 {
        let a = i as f32 * (TAU / 5.0) + s.next(-0.22, 0.22);
        let (ca, sa) = (cos(a), sin(a));
        let fork_y = height * s.next(0.56, 0.74);
        let reach = s.next(1.15, 1.65);
        let tip_y = fork_y + s.next(0.75, 1.35);
        let base_p = point(lean_x * 0.65, fork_y, lean_z * 0.65);
        let mid_p = point(base_p.x + ca * reach * 0.55, fork_y + (tip_y - fork_y) * 0.55, base_p.z + sa * reach * 0.55);
        let tip_p = point(base_p.x + ca * reach, tip_y, base_p.z + sa * reach);
        trunk.tint(210, 195, 175);
        trunk.sweep_tube(&[(base_p, 0.14), (mid_p, 0.095), (tip_p, 0.055)], 7, true, Material::Wood);
        crown_pts.push((tip_p, mid_p + (tip_p - mid_p) * 0.9));
    }

    // Mesh 1: lush layered oak foliage clusters in sunlit & shaded greens.
    let mut canopy = MeshBuilder::new();
    canopy.tint(225, 245, 200);
    // Each cluster sits on its own wood: the crown on the top of the trunk, the rest on a bough's end.
    canopy.stiff(point(lean_x * 0.97, height * 0.818, lean_z * 0.97));
    canopy.ellipsoid(point(lean_x, height + 0.35, lean_z), point(1.45, 1.05, 1.45), 10, 7, Material::Leaf);
    for (i, &(bp, wood)) in crown_pts.iter().enumerate() {
        let bright = if i % 2 == 0 { (245, 255, 210) } else { (195, 225, 175) };
        canopy.tint(bright.0, bright.1, bright.2);
        canopy.stiff(wood);
        let rx = s.next(0.95, 1.35);
        let ry = s.next(0.72, 1.02);
        let rz = s.next(0.95, 1.35);
        canopy.ellipsoid(bp + point(0.0, 0.35, 0.0), point(rx, ry, rz), 9, 6, Material::Leaf);
        canopy.tint(175, 210, 160);
        canopy.ellipsoid(bp + point(0.0, -0.05, 0.0), point(rx * 0.78, ry * 0.65, rz * 0.78), 8, 5, Material::Leaf);
    }
    (trunk, canopy)
}

fn shape(seed: u64, revision: u32) -> Scene {
    let mut scene = SceneBuilder::new();
    let mut add = |mesh: MeshBuilder, solid| {
        let index = scene.add_mesh(mesh.build());
        scene.place(index, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), solid);
    };
    let (trunk, canopy) = trunk_and_canopy(seed);
    add(trunk, true);
    add(canopy, false);
    if revision >= 1 {
        let mut bough = MeshBuilder::new();
        bough.tint(222, 200, 170);
        bough.sweep_tube(&[(point(0.0, FORK, 0.0), 0.13), (point(1.1, 1.72, 0.0), 0.085), (TIP, 0.05)], 7, true, Material::Wood);
        add(bough, true);
        let mut leaves = MeshBuilder::new();
        leaves.tint(190, 232, 140);
        leaves.stiff(point(1.91, 1.927, 0.0));
        leaves.ellipsoid(TIP + point(0.0, 0.2, 0.0), point(0.7, 0.45, 0.6), 9, 6, Material::Leaf);
        add(leaves, false);
    }
    scene.build()
}

impl Element for Oak {
    fn new(seed: u64) -> Self { Self(seed) }
    fn name(&self) -> &str { "Spreading oak" }
    fn lifecycle(&self) -> Option<&dyn Lifecycle> { Some(self) }
    fn scene(&self) -> Scene { shape(self.0, param(&params(), 0, 0.0) as u32) }
}

fn stage(revision: u32, tick: u64) -> Result<Start, Failure> {
    let value = Life { form_id: revision as u16 + 1, state: counter(1, revision as u16) };
    let wake_at = match revision {
        0 => Some(tick.checked_add(60).ok_or(Failure::BadDeadline)?),
        1 => None,
        _ => return Err(Failure::UnknownForm),
    };
    Ok(Start { value, wake_at })
}

impl Lifecycle for Oak {
    fn describe_forms(&self) -> Definition {
        Definition {
            forms: vec![
                Form {
                    id: 1, name: "an old oak".into(), events: Subscriptions::default(),
                    probes: vec![
                        Probe { id: 1, at: point(0.0, 0.015, 0.0), need: Fact::Wet, required: true },
                        Probe { id: 2, at: TIP, need: Fact::Occupied, required: true },
                    ],
                },
                Form { id: 2, name: "an oak with a new bough".into(), events: Subscriptions::default(), probes: vec![] },
            ],
            parameters: vec![Parameter { id: 1, name: "body revision".into(), low: 0.0, high: 1.0, initial: 0.0 }],
            // Every seed's crown: a bough's tip up to 1.8 m out and its leaves 1.35 m beyond, the
            // crown's top 1.4 m over the tallest trunk.
            mature: Some(MatureSize { lo: point(-3.2, -0.3, -3.2), hi: point(3.2, 6.65, 3.2) }),
            stocked: 0,
        }
    }
    fn initial(&self, _: DefinitionInput, _: u16, now: Context) -> Result<Start, Failure> {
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
        if !matches!(cause, Cause::Wake) || now.revision != 0 || now.samples.len() != 2 {
            return Err(Failure::BadReference);
        }
        let wet = now.samples[0].value.ok_or(Failure::Unavailable)?;
        if wet && now.samples[1].value != Some(false) {
            return Err(Failure::Occupied);
        }
        Ok(Proposal { next: stage(u32::from(wet), now.tick)?, spend: 0, revise_body: wet, commands: vec![], births: vec![] })
    }
    fn describe_body(&self, input: DefinitionInput, current: Life, revision: u32) -> Result<Body, Failure> {
        let seed = input.seed;
        self.validate_life(input, current)?;
        Ok(Body {
            shape: shape(seed, revision), parts: vec![], part_ids: vec![], anchors: vec![],
            offers: Affordances { seats: vec![], controls: vec![], climbs: vec![] }, seat_anchors: vec![], control_anchors: vec![], climb_anchors: vec![],
        })
    }
    /// Felled, it is wood: no piece of it grows again.
    fn partition(&self, _: DefinitionInput, _: Life, _: Separation, _: Vec<Fragment>, _: Context) -> Result<Vec<Survivor>, Failure> {
        Ok(vec![])
    }
}
element!(Oak);
