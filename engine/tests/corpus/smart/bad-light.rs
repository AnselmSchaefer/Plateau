//! An element that claims its own wrong proposals are valid.
use plateau_sdk::{life::*, *};

struct BadLight;

impl Element for BadLight {
    fn new(_: u64) -> Self { Self }
    fn name(&self) -> &str { "Bad light" }
    fn lifecycle(&self) -> Option<&dyn Lifecycle> { Some(self) }
    fn scene(&self) -> Scene {
        let mut mesh = MeshBuilder::new();
        mesh.stiff(point(0.0, 0.0, 0.0)).cuboid(point(0.0, 0.0, 0.0), point(0.1, 0.1, 0.1), Material::Wood);
        let mut scene = SceneBuilder::new();
        let button = scene.add_mesh(mesh.build());
        scene.spawn(1, button, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        scene.light(1, point(0.0, 0.0, 0.0), [1.0; 3], 10.0, 1.0);
        scene.build()
    }
}

impl Lifecycle for BadLight {
    fn describe_forms(&self) -> Definition {
        let form = |id, name: &str| Form {
            id, name: name.into(), events: Subscriptions { use_item: true, ..Default::default() }, probes: vec![],
        };
        Definition { forms: vec![form(7, "on"), form(8, "off")], parameters: vec![], mature: None, stocked: 0 }
    }
    fn initial(&self, _: DefinitionInput, form_id: u16, _: Context) -> Result<Start, Failure> {
        Ok(Start { value: Life { form_id, state: vec![] }, wake_at: Some(60) })
    }
    fn validate_life(&self, _: DefinitionInput, _: Life) -> Result<(), Failure> { Ok(()) }

    fn respond(&self, _: DefinitionInput, value: Life, _: Cause, now: Context) -> Result<Proposal, Failure> {
        let mut bulb = light(1, point(0.0, 0.0, 0.0), [1.0; 3], 10.0, 1.0);
        let mut spend = now.tick;
        let mut wake_at = Some(now.tick + 60);
        match now.tick {
            60 | 120 | 121 => spend = 0,
            61 => bulb.id = 2,
            62 => bulb.intensity = 20.0,
            63 => wake_at = None,
            _ => {}
        }
        Ok(Proposal {
            next: Start { value, wake_at }, spend, revise_body: false,
            commands: vec![Command::SetLight(bulb)], births: vec![],
        })
    }
}
element!(BadLight);
