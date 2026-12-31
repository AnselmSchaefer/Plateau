//! A staff gauge with sixteen enamel marks. Each bit records one submerged
//! mark at the last reading, so water in separate pockets stays distinguishable.
use plateau_sdk::{life::*, *};

struct Gauge;

const MARKS: u16 = 16;
const DRY_FORM: u16 = 1;
const WET_FORM: u16 = 2;
const UNKNOWN: u16 = 3;

fn height(id: u16) -> f32 {
    id as f32 * 0.05
}

impl Element for Gauge {
    fn new(_: u64) -> Self {
        Self
    }
    fn name(&self) -> &str {
        "Water gauge"
    }
    fn lifecycle(&self) -> Option<&dyn Lifecycle> {
        Some(self)
    }
    fn scene(&self) -> Scene {
        let mut mesh = MeshBuilder::new();
        mesh.tint(87, 62, 42);
        mesh.cuboid(point(0.0, 0.43, 0.0), point(0.052, 0.43, 0.025), Material::Wood);
        mesh.tint(244, 235, 199);
        mesh.cuboid(point(0.0, 0.43, 0.027), point(0.046, 0.404, 0.003), Material::Stone);
        for id in 1..=MARKS {
            let major = id % 4 == 0;
            if major {
                mesh.tint(191, 55, 33);
            } else {
                mesh.tint(29, 66, 83);
            }
            let width = if major { 0.044 } else { 0.023 };
            mesh.cuboid(point(width - 0.044, height(id), 0.031), point(width, 0.005, 0.002), Material::Stone);
        }
        let mut scene = SceneBuilder::new();
        let staff = scene.add_mesh(mesh.build());
        scene.place(staff, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        scene.build()
    }
}

fn read(now: Context) -> Result<Start, Failure> {
    let mut mask = 0u16;
    if now.samples.len() != MARKS as usize {
        return Err(Failure::BadReference);
    }
    for (i, sample) in now.samples.iter().enumerate() {
        if sample.probe_id != i as u16 + 1 {
            return Err(Failure::BadReference);
        }
        if sample.value == Some(true) {
            mask |= 1 << i;
        }
    }
    let form_id = if now.incomplete {
        UNKNOWN
    } else if mask == 0 {
        DRY_FORM
    } else {
        WET_FORM
    };
    Ok(Start {
        value: Life { form_id, state: counter(1, mask) },
        wake_at: Some(now.tick.checked_add(60).ok_or(Failure::BadDeadline)?),
    })
}

impl Lifecycle for Gauge {
    fn describe_forms(&self) -> Definition {
        let form = |id, name: &str| Form {
            id,
            name: name.into(),
            events: Subscriptions::default(),
            probes: (1..=MARKS).rev().map(|id| Probe {
                id,
                at: point(0.0, height(id), 0.05),
                need: Fact::Wet,
                required: false,
            }).collect(),
        };
        Definition {
            forms: vec![form(DRY_FORM, "dry"), form(WET_FORM, "wet"), form(UNKNOWN, "incomplete")],
            parameters: vec![],
            mature: None,
            stocked: 0,
        }
    }
    fn initial(&self, _: DefinitionInput, _: u16, now: Context) -> Result<Start, Failure> {
        read(now)
    }
    fn validate_life(&self, _: DefinitionInput, value: Life) -> Result<(), Failure> {
        match (value.form_id, read_counter(1, &value.state)?) {
            (DRY_FORM, 0) | (WET_FORM, 1..) | (UNKNOWN, _) => Ok(()),
            _ => Err(Failure::BadState),
        }
    }
    fn respond(&self, _: DefinitionInput, _: Life, cause: Cause, now: Context) -> Result<Proposal, Failure> {
        if !matches!(cause, Cause::Wake) {
            return Err(Failure::BadReference);
        }
        Ok(Proposal {
            next: read(now)?,
            spend: 0,
            revise_body: false,
            commands: vec![],
            births: vec![],
        })
    }
}
element!(Gauge);
