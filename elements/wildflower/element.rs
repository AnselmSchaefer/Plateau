//! A wildflower (ISLAND_PLAN.md, I5), whose every generation seeds the next. It comes up where there is
//! light and damp and it is warm, flowers, and is pollinated if another stands in flower within 8 m: any
//! plant whose form is called `flowering`, whoever made it. Then for the better part of a minute it lets
//! seeds fall within two metres, each from the reserve the light and the damp gave it, and goes back into the ground.
//! Alone it flowers, fades and leaves none. No child stands farther than 10 m from the first of them.

use plateau_sdk::{life::*, *};

struct Wildflower(u64);

const FORMS: [&str; 4] = ["seedling", "flowering", "in seed", "withered"];
/// How long from one look at the world to the next (ticks).
const LOOKS: u64 = 300;
/// How long it flowers at most, waiting for another to stand in flower near it.
const WAITS: u16 = 12;
const COSTS: u64 = 600;
const TOP: f32 = 0.42;

fn shape(seed: u64, revision: u32) -> Scene {
    let mut s = SceneBuilder::new();
    let mut add = |mesh: MeshBuilder, solid| {
        let index = s.add_mesh(mesh.build());
        s.place(index, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), solid);
    };
    let mut rng = Seeds::of(seed, 2);
    // Each stage keeps what the one before was made of, and adds to it.
    let mut root = MeshBuilder::new();
    root.tint(150, 170, 90);
    root.sweep_tube(&[(point(0.0, -0.18, 0.0), 0.006), (point(0.0, 0.0, 0.0), 0.014), (point(0.0, 0.05, 0.0), 0.010)], 6, true, Material::Wood);
    add(root, true);
    let mut leaves = MeshBuilder::new();
    leaves.tint(96, 158, 70);
    for k in 0..5 {
        let a = TAU * k as f32 / 5 as f32 + rng.next(-0.2, 0.2);
        let (c, d) = (cos(a), sin(a));
        leaves.ellipsoid(point(0.055 * c, 0.03, 0.055 * d), point(0.055, 0.012, 0.035), 6, 4, Material::Leaf);
    }
    add(leaves, false);
    if revision >= 1 {
        let mut stem = MeshBuilder::new();
        stem.tint(120, 160, 78);
        stem.sweep_tube(&[(point(0.0, 0.04, 0.0), 0.008), (point(0.0, 0.6 * TOP, 0.0), 0.007), (point(0.0, TOP, 0.0), 0.006)], 6, true, Material::Wood);
        add(stem, true);
    }
    if revision == 1 {
        let mut petals = MeshBuilder::new();
        petals.tint(214, 72, 96);
        for k in 0..6 {
            let a = TAU * k as f32 / 6.0;
            petals.ellipsoid(point(0.04 * cos(a), TOP + 0.01, 0.04 * sin(a)), point(0.032, 0.010, 0.032), 6, 4, Material::Leaf);
        }
        petals.tint(238, 200, 70);
        petals.ellipsoid(point(0.0, TOP + 0.02, 0.0), point(0.018, 0.014, 0.018), 6, 4, Material::Leaf);
        add(petals, false);
    }
    if revision >= 2 {
        let mut head = MeshBuilder::new();
        head.tint(188, 160, 104);
        head.ellipsoid(point(0.0, TOP + 0.015, 0.0), point(0.022, 0.026, 0.022), 8, 5, Material::Wood);
        add(head, true);
    }
    s.build()
}

impl Element for Wildflower {
    fn new(seed: u64) -> Self {
        Wildflower(seed)
    }

    fn name(&self) -> &str {
        "Wildflower"
    }

    fn lifecycle(&self) -> Option<&dyn Lifecycle> {
        Some(self)
    }

    fn scene(&self) -> Scene {
        shape(self.0, param(&params(), 0, 0.0) as u32)
    }

    fn workings(&self) -> Workings {
        Workings { seeding: Some(Seeding::new(1, 10.0, COSTS, 4 * COSTS).ends_in(4)), tinder: Some(Tinder::new(230.0, 0.4, 0.0)), ..Workings::default() }
    }
}

/// How many looks it has had in its form, and whether it stood in flower beside another.
fn record(revision: u32, looks: u16, set: bool) -> Life {
    Life { form_id: revision as u16 + 1, state: vec![1, looks as u8, u8::from(set)] }
}

fn begun(revision: u32, looks: u16, set: bool, tick: u64) -> Result<Start, Failure> {
    let wake_at = if revision < 3 { Some(tick.checked_add(LOOKS).ok_or(Failure::BadDeadline)?) } else { None };
    Ok(Start { value: record(revision, looks, set), wake_at })
}

fn measured(now: &Context, id: u16) -> f32 {
    now.samples.iter().find(|s| s.probe_id == id).and_then(|s| s.measure).unwrap_or(0.0)
}

impl Lifecycle for Wildflower {
    fn describe_forms(&self) -> Definition {
        let sense = |id, need| Probe { id, at: point(0.0, 0.1, 0.0), need, required: true };
        let form = |k: usize, probes| Form { id: k as u16 + 1, name: FORMS[k].into(), events: Subscriptions::default(), probes };
        Definition {
            forms: vec![
                form(0, vec![sense(1, Fact::Light), sense(2, Fact::Moisture), sense(3, Fact::Warmth)]),
                form(1, vec![sense(4, Fact::Kin), sense(5, Fact::Season)]),
                form(2, vec![sense(5, Fact::Season)]),
                form(3, vec![]),
            ],
            parameters: vec![Parameter { id: 1, name: "body revision".into(), low: 0.0, high: 3.0, initial: 0.0 }],
            mature: Some(MatureSize { lo: point(-0.2, -0.2, -0.2), hi: point(0.2, TOP + 0.08, 0.2) }),
        }
    }

    fn initial(&self, _: DefinitionInput, _: u16, now: Context) -> Result<Start, Failure> {
        begun(now.revision, 0, false, now.tick)
    }

    fn validate_life(&self, input: DefinitionInput, current: Life) -> Result<(), Failure> {
        let revision = input.params[0] as u32;
        match current.state.as_slice() {
            &[1, _, set] if set <= 1 && current.form_id == revision as u16 + 1 => Ok(()),
            _ => Err(Failure::BadState),
        }
    }

    fn respond(&self, input: DefinitionInput, current: Life, cause: Cause, now: Context) -> Result<Proposal, Failure> {
        if !matches!(cause, Cause::Wake) {
            return Err(Failure::BadReference);
        }
        let &[1, looks, set] = current.state.as_slice() else { return Err(Failure::BadState) };
        let (looks, set) = (looks as u16 + 1, set == 1);
        let stay = |set| begun(now.revision, looks.min(250), set, now.tick);
        let on = |set| begun(now.revision + 1, 0, set, now.tick);
        let says = |next: Result<Start, Failure>, moved: bool| Ok(Proposal { next: next?, spend: 0, revise_body: moved, commands: vec![], births: vec![] });
        match now.revision {
            // It comes up where there is light and damp, once it is warm.
            0 => {
                let grows = measured(&now, 1) >= 0.3 && measured(&now, 2) >= 0.15 && measured(&now, 3) >= 8.0;
                says(if grows { on(false) } else { stay(false) }, grows)
            }
            // In flower it waits for another in flower near by. Alone, it fades without seed.
            1 => {
                let met = set || measured(&now, 4) >= 1.0;
                // Met, it stays open a while yet: the other is to meet it too.
                let over = looks >= if met { 4 } else { WAITS };
                says(if over { on(met) } else { stay(met) }, over)
            }
            // A seed each time its reserve allows, for a while; one that finds no place costs it
            // nothing, and it tries again. Then it is spent.
            2 => {
                if looks >= 10 || !set {
                    return says(on(set), true);
                }
                let ready = now.stock >= COSTS;
                let mut rng = Seeds::of(input.seed ^ now.tick, 5);
                let (a, far) = (rng.next(0.0, TAU), rng.next(0.5, 1.8));
                let births = if ready { vec![Birth { form_id: 1, at: point(far * cos(a), 0.1, far * sin(a)), stock: 0 }] } else { vec![] };
                Ok(Proposal { next: stay(true)?, spend: if ready { COSTS } else { 0 }, revise_body: false, commands: vec![], births })
            }
            _ => Err(Failure::BadState),
        }
    }

    fn describe_body(&self, input: DefinitionInput, current: Life, revision: u32) -> Result<Body, Failure> {
        let seed = input.seed;
        self.validate_life(input, current)?;
        Ok(Body {
            shape: shape(seed, revision), parts: vec![], part_ids: vec![],
            anchors: vec![Anchor { id: 1, at: point(0.0, -0.18, 0.0), part_id: None }],
            offers: Affordances { seats: vec![], controls: vec![], climbs: vec![] }, seat_anchors: vec![], control_anchors: vec![], climb_anchors: vec![],
        })
    }
}

element!(Wildflower);
