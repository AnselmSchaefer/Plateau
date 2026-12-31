//! I1's seed germinates once after a fixed delay. Its shell stays the same size.
use plateau_sdk::{life::*, *};

struct Seed;
impl Element for Seed {
    fn new(_: u64) -> Self {
        Self
    }
    fn name(&self) -> &str {
        "Sleeping acorn"
    }
    fn lifecycle(&self) -> Option<&dyn Lifecycle> {
        Some(self)
    }
    fn scene(&self) -> Scene {
        let mut mesh = MeshBuilder::new();
        mesh.tint(169, 97, 39);
        mesh.ellipsoid(point(0.0, 0.045, 0.0), point(0.033, 0.045, 0.033), 12, 8, Material::Wood);
        mesh.tint(91, 63, 38);
        mesh.ellipsoid(point(0.0, 0.071, 0.0), point(0.038, 0.021, 0.038), 12, 6, Material::Wood);
        let mut scene = SceneBuilder::new();
        let shell = scene.add_mesh(mesh.build());
        scene.place(shell, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        scene.build()
    }
}

impl Lifecycle for Seed {
    fn describe_forms(&self) -> Definition {
        let form = |id, name: &str| Form { id, name: name.into(), events: Subscriptions::default(), probes: vec![] };
        Definition {
            forms: vec![form(1, "dormant"), form(2, "germinated")],
            parameters: vec![Parameter { id: 1, name: "delay in ticks".into(), low: 1.0, high: 3600.0, initial: 60.0 }],
            mature: None,
            stocked: 0,
        }
    }

    fn initial(&self, input: DefinitionInput, form: u16, now: Context) -> Result<Start, Failure> {
        if form != 1 {
            return Err(Failure::UnknownForm);
        }
        let delay = input.params[0] as u64;
        let due = now.tick.checked_add(delay).ok_or(Failure::BadDeadline)?;
        Ok(Start { value: Life { form_id: 1, state: counter(1, 0) }, wake_at: Some(due) })
    }

    fn validate_life(&self, _: DefinitionInput, current: Life) -> Result<(), Failure> {
        match (current.form_id, read_counter(1, &current.state)?) {
            (1, 0) | (2, 1) => Ok(()),
            _ => Err(Failure::BadState),
        }
    }

    fn respond(&self, _: DefinitionInput, current: Life, event: Cause, _: Context) -> Result<Proposal, Failure> {
        if current.form_id != 1 || !matches!(event, Cause::Wake) {
            return Err(Failure::BadReference);
        }
        Ok(Proposal {
            next: Start { value: Life { form_id: 2, state: counter(1, 1) }, wake_at: None },
            spend: 0,
            revise_body: false,
            commands: vec![],
            births: vec![],
        })
    }
}
element!(Seed);
