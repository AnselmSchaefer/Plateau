// Built with LIGHT true for the resource tests and false for the staged body tests.
// Each seed changes one proposal. Validation deliberately accepts every state.
use plateau_sdk::{life::*, *};

struct Block(u64);

fn block(tall: bool) -> Scene {
    let mut mesh = MeshBuilder::new();
    let height = if tall { 0.8 } else { 0.4 };
    mesh.cuboid(point(0.0, height, 0.0), point(0.2, height, 0.2), Material::Wood);
    let mut scene = SceneBuilder::new();
    let wood = scene.add_mesh(mesh.build());
    let unit = point(1.0, 1.0, 1.0);
    scene.place(wood, point(0.0, 0.0, 0.0), Quat::IDENTITY, unit, true);
    if LIGHT {
        let button = point(0.0, 0.2, 0.2);
        let mut knob = MeshBuilder::new();
        knob.stiff(point(0.0, 0.0, -0.5)).cuboid(point(0.0, height, 0.0), point(0.2, height, 0.2), Material::Wood);
        let knob = scene.add_mesh(knob.build());
        scene.spawn(1, knob, button, Quat::IDENTITY, point(0.1, 0.1, 0.1), false);
        scene.light(1, button, [1.0; 3], 10.0, 1.0);
    }
    scene.build()
}

fn offers(grip: bool) -> Affordances {
    let mut climbs = vec![];
    if grip {
        climbs.push(Climb::new("grip", point(0.2, 0.1, 0.0), point(0.2, 0.3, 0.0), 0.05, 0.01, 0.1));
    }
    Affordances { seats: vec![], controls: vec![], climbs }
}

impl Element for Block {
    fn new(seed: u64) -> Self { Self(seed) }
    fn name(&self) -> &str { "Partition fixture" }
    fn lifecycle(&self) -> Option<&dyn Lifecycle> { Some(self) }
    fn scene(&self) -> Scene { block(self.0 == 4 && params().first() == Some(&1.0)) }
    fn affordances(&self) -> Affordances { offers(matches!(self.0, 5 | 7) && params().first() == Some(&1.0)) }
}

fn start(form_id: u16) -> Start {
    Start { value: Life { form_id, state: vec![] }, wake_at: None }
}

impl Lifecycle for Block {
    fn describe_forms(&self) -> Definition {
        let form = |id, name: &str| Form {
            id, name: name.into(), probes: vec![],
            events: Subscriptions { use_item: LIGHT && id < 3, ..Default::default() },
        };
        let mut forms = vec![form(1, "original"), form(2, "piece")];
        if LIGHT { forms.push(form(3, "reserve")); }
        Definition {
            forms,
            parameters: if LIGHT { vec![] } else {
                vec![Parameter { id: 1, name: "body revision".into(), low: 0.0, high: 1.0, initial: 0.0 }]
            },
            mature: (!LIGHT).then_some(MatureSize { lo: point(-0.2, 0.0, -0.2), hi: point(0.2, 0.8, 0.2) }),
            stocked: 0,
        }
    }
    fn initial(&self, _: DefinitionInput, form: u16, now: Context) -> Result<Start, Failure> {
        Ok(Start { wake_at: LIGHT.then_some(now.tick + 60), ..start(form) })
    }
    fn validate_life(&self, _: DefinitionInput, _: Life) -> Result<(), Failure> { Ok(()) }
    fn respond(&self, _: DefinitionInput, _: Life, _: Cause, _: Context) -> Result<Proposal, Failure> {
        Err(Failure::Unavailable)
    }
    fn describe_body(&self, input: DefinitionInput, _: Life, revision: u32) -> Result<Body, Failure> {
        let grip = input.seed == 5 && revision == 1;
        let mut anchors = vec![];
        if !LIGHT {
            anchors.push(Anchor { id: 1, at: point(0.2, 0.1, 0.0), part_id: None });
            anchors.push(Anchor { id: 2, at: point(0.2, 0.3, 0.0), part_id: None });
            if revision == 0 || input.seed == 6 {
                anchors.push(Anchor { id: 3, at: point(0.2, 0.7, 0.0), part_id: None });
            }
        }
        Ok(Body {
            shape: block(false), parts: vec![], part_ids: vec![], anchors, offers: offers(grip),
            seat_anchors: vec![], control_anchors: vec![], climb_anchors: if grip { vec![(1, 2)] } else { vec![] },
        })
    }
    fn partition(&self, input: DefinitionInput, _: Life, _: Separation, pieces: Vec<Fragment>, now: Context) -> Result<Vec<Survivor>, Failure> {
        if pieces.len() != 2 { return Err(Failure::BadReference) }
        if LIGHT {
            let stock = if input.seed == 1 { now.stock / 2 } else { now.stock };
            return Ok(vec![
                Survivor { index: 0, next: start(3), stock },
                Survivor { index: 1, next: start(3), stock },
            ]);
        }
        if input.seed == 3 { core::arch::wasm32::unreachable() }
        let form = if input.seed == 2 { 99 } else { 2 };
        Ok(vec![Survivor { index: 0, next: start(form), stock: 0 }])
    }
}
element!(Block);
