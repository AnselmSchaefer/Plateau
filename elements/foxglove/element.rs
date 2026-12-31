//! A foxglove that seeds itself. It grows where it is light and warm enough, flowers, and once another
//! of its kind stands near enough for a bee to go between them, it casts seed about itself on every
//! warm wake. In the cold it waits.
//!
//! What it is stocked with is how many may ever come of it. Each seed takes one out of that, and is
//! given an even share of what is left. Where a seed comes to lie, and whether it grows there, is the
//! world's to say.
use plateau_sdk::{life::*, *};

struct Foxglove(u64);

/// How many may come of one put down by hand.
const STOCK: u64 = 24;
/// The most seeds cast at once.
const CASTS: u64 = 2;
/// From how much of the sky, and from how many degrees, it grows and bears.
const LIGHT: f32 = 0.25;
const GROWS: f32 = 6.0;
const BEARS: f32 = 10.0;

const CROWN: Point = Point { x: 0.0, y: 0.02, z: 0.0 };

fn shape(seed: u64, revision: u32) -> Scene {
    let mut scene = SceneBuilder::new();
    let mut add = |mesh: MeshBuilder, solid| {
        let index = scene.add_mesh(mesh.build());
        scene.place(index, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), solid);
    };
    let mut root = MeshBuilder::new();
    root.tint(140, 170, 90);
    root.sweep_tube(&[(point(0.0, -0.17, 0.0), 0.006), (CROWN, 0.02)], 8, true, Material::Leaf);
    root.ellipsoid(CROWN, point(0.028, 0.02, 0.028), 8, 5, Material::Leaf);
    add(root, true);
    // Each form adds to the solid of the one before.
    if revision >= 1 {
        let mut heart = MeshBuilder::new();
        heart.tint(128, 164, 84);
        heart.ellipsoid(point(0.0, 0.035, 0.0), point(0.034, 0.03, 0.034), 8, 5, Material::Leaf);
        add(heart, true);
    }
    if revision >= 2 {
        let mut stem = MeshBuilder::new();
        stem.tint(118, 158, 84);
        stem.sweep_tube(&[(CROWN, 0.012), (point(0.0, 0.5, 0.0), 0.009), (point(0.01, 0.95, 0.0), 0.005)], 6, true, Material::Leaf);
        add(stem, true);
    }
    let mut rng = Seeds::of(seed, 1);
    let turn = rng.next(0.0, TAU);
    let mut leaves = MeshBuilder::new();
    leaves.stiff(CROWN);
    let (n, long) = if revision == 0 { (3, 0.05) } else { (7, 0.17) };
    for k in 0..n {
        let a = turn + TAU * k as f32 / n as f32;
        let (x, z) = (cos(a), sin(a));
        leaves.tint(96, 150 + (k % 3) as u8 * 14, 74);
        leaves.ellipsoid(point(0.55 * long * x, 0.03 + 0.12 * long, 0.55 * long * z), point(long * (0.25 + 0.3 * abs(x)), 0.12 * long, long * (0.25 + 0.3 * abs(z))), 8, 4, Material::Leaf);
    }
    add(leaves, false);
    if revision >= 2 {
        let mut bells = MeshBuilder::new();
        bells.stiff(point(0.0, 0.6, 0.0));
        for k in 0..11 {
            let y = 0.42 + 0.05 * k as f32;
            let a = turn + 2.4 * k as f32;
            let r = 0.030 - 0.0015 * k as f32;
            bells.tint(206, 96 + 6 * k as u8, 168);
            bells.ellipsoid(point(1.3 * r * cos(a), y - 0.012, 1.3 * r * sin(a)), point(0.75 * r, 1.1 * r, 0.75 * r), 6, 4, Material::Leaf);
        }
        add(bells, false);
    }
    scene.build()
}

/// How long it is from one wake to the next (ticks).
fn pace(input: &DefinitionInput) -> u64 {
    input.params[1] as u64
}

fn stage(revision: u32, wake_at: Option<u64>) -> Start {
    Start { value: Life { form_id: revision as u16 + 1, state: counter(1, revision as u16) }, wake_at }
}

/// The reading of the probe `id`.
fn reading(now: &Context, id: u16) -> Option<f32> {
    now.samples.iter().find(|s| s.probe_id == id).and_then(|s| s.reading)
}

impl Element for Foxglove {
    fn new(seed: u64) -> Self { Self(seed) }
    fn name(&self) -> &str { "Foxglove" }
    fn lifecycle(&self) -> Option<&dyn Lifecycle> { Some(self) }
    fn scene(&self) -> Scene { shape(self.0, param(&params(), 0, 0.0) as u32) }
}

impl Lifecycle for Foxglove {
    fn describe_forms(&self) -> Definition {
        let form = |id, name: &str, kin: bool| {
            let probe = |id, y, need| Probe { id, at: point(0.0, y, 0.0), need, required: false };
            let mut probes = vec![probe(1, 0.1, Fact::Light), probe(2, 0.1, Fact::Warmth)];
            if kin {
                probes.push(probe(3, 0.1, Fact::Kin));
            }
            Form { id, name: name.into(), events: Subscriptions::default(), probes }
        };
        Definition {
            forms: vec![form(1, "seedling", false), form(2, "rosette", false), form(3, "foxglove in flower", true)],
            parameters: vec![
                Parameter { id: 1, name: "body revision".into(), low: 0.0, high: 2.0, initial: 0.0 },
                Parameter { id: 2, name: "ticks between its wakes".into(), low: 30.0, high: 36_000.0, initial: 3600.0 },
            ],
            mature: Some(MatureSize { lo: point(-0.24, -0.18, -0.24), hi: point(0.24, 1.0, 0.24) }),
            stocked: STOCK,
        }
    }

    fn initial(&self, input: DefinitionInput, _: u16, now: Context) -> Result<Start, Failure> {
        let wake = now.tick.checked_add(pace(&input)).ok_or(Failure::BadDeadline)?;
        Ok(stage(now.revision, Some(wake)))
    }

    fn validate_life(&self, input: DefinitionInput, current: Life) -> Result<(), Failure> {
        let expected = stage(input.params[0] as u32, None).value;
        if current.form_id != expected.form_id || current.state != expected.state {
            return Err(Failure::BadState);
        }
        Ok(())
    }

    fn respond(&self, input: DefinitionInput, _: Life, cause: Cause, now: Context) -> Result<Proposal, Failure> {
        if !matches!(cause, Cause::Wake) { return Err(Failure::BadReference) }
        let next = Some(now.tick.checked_add(pace(&input)).ok_or(Failure::BadDeadline)?);
        let (light, warmth) = (reading(&now, 1).unwrap_or(0.0), reading(&now, 2).unwrap_or(0.0));
        let grows = now.revision < 2 && light >= LIGHT && warmth >= GROWS;
        let mut births = vec![];
        if now.revision == 2 && warmth >= BEARS && reading(&now, 3).unwrap_or(0.0) >= 1.0 {
            let n = now.stock.min(CASTS);
            let share = (now.stock - n) / (n + 1);
            let mut rng = Seeds::of(input.seed, now.tick as usize);
            for _ in 0..n {
                let (a, r) = (rng.next(0.0, TAU), rng.next(0.4, 1.3));
                births.push(Birth { form_id: 1, at: point(r * cos(a), 0.8, r * sin(a)), stock: share });
            }
        }
        // With nothing left to give it only stands there.
        let wakes = now.revision < 2 || now.stock > 0;
        Ok(Proposal {
            next: stage(now.revision + u32::from(grows), next.filter(|_| wakes)),
            spend: 0, revise_body: grows, commands: vec![], births,
        })
    }

    fn describe_body(&self, input: DefinitionInput, current: Life, revision: u32) -> Result<Body, Failure> {
        let seed = input.seed;
        self.validate_life(input, current)?;
        Ok(Body {
            shape: shape(seed, revision), parts: vec![], part_ids: vec![],
            anchors: vec![Anchor { id: 1, at: CROWN, part_id: None }],
            offers: Affordances { seats: vec![], controls: vec![], climbs: vec![] },
            seat_anchors: vec![], control_anchors: vec![], climb_anchors: vec![],
        })
    }

    fn partition(&self, _: DefinitionInput, _: Life, _: Separation, _: Vec<Fragment>, _: Context) -> Result<Vec<Survivor>, Failure> {
        // Cut, it is so much greenery.
        Ok(vec![])
    }
}
element!(Foxglove);
