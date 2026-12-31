//! A cotton wick on a glazed stand. The tip takes a second to soak through.
//! Pull it clear before then and it dries without completing a soak.
use plateau_sdk::{life::*, *};

struct Wick;
const DRY: u16 = 1;
const WET: u16 = 2;
const SOAKED: u16 = 3;

impl Element for Wick {
    fn new(_: u64) -> Self {
        Self
    }
    fn name(&self) -> &str {
        "Cotton wick"
    }
    fn lifecycle(&self) -> Option<&dyn Lifecycle> {
        Some(self)
    }
    fn scene(&self) -> Scene {
        let mut m = MeshBuilder::new();
        m.tint(36, 98, 116);
        m.cuboid(point(0.0, 0.02, 0.0), point(0.10, 0.02, 0.07), Material::Stone);
        m.cuboid(point(0.0, 0.29, 0.0), point(0.027, 0.25, 0.027), Material::Stone);
        m.tint(192, 101, 43);
        m.cuboid(point(0.0, 0.54, 0.05), point(0.038, 0.028, 0.085), Material::Wood);
        m.tint(248, 231, 184);
        m.cuboid(point(0.0, 0.32, 0.10), point(0.018, 0.20, 0.018), Material::Wood);
        m.ellipsoid(point(0.0, 0.12, 0.10), point(0.03, 0.04, 0.03), 12, 8, Material::Wood);
        let mut scene = SceneBuilder::new();
        let mesh = scene.add_mesh(m.build());
        scene.place(mesh, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        scene.build()
    }
}

fn wet(now: &Context) -> Result<bool, Failure> {
    now.samples.first().and_then(|s| s.value).ok_or(Failure::Unavailable)
}

fn start(tick: u64, form_id: u16, count: u16) -> Result<Start, Failure> {
    let wake_at = if form_id == WET { Some(tick.checked_add(60).ok_or(Failure::BadDeadline)?) } else { None };
    Ok(Start { value: Life { form_id, state: counter(1, count) }, wake_at })
}

impl Lifecycle for Wick {
    fn describe_forms(&self) -> Definition {
        let form = |id, name: &str| Form {
            id,
            name: name.into(),
            events: Subscriptions { immersion: true, ..Default::default() },
            probes: vec![Probe { id: 1, at: point(0.0, 0.12, 0.10), need: Fact::Wet, required: true }],
        };
        Definition {
            forms: vec![form(DRY, "dry"), form(WET, "wet"), form(SOAKED, "soaked")],
            parameters: vec![],
            mature: None,
            stocked: 0,
        }
    }
    fn initial(&self, _: DefinitionInput, _: u16, now: Context) -> Result<Start, Failure> {
        start(now.tick, if wet(&now)? { WET } else { DRY }, 0)
    }
    fn validate_life(&self, _: DefinitionInput, value: Life) -> Result<(), Failure> {
        let count = read_counter(1, &value.state)?;
        match value.form_id {
            DRY | WET => Ok(()),
            SOAKED if count > 0 => Ok(()),
            _ => Err(Failure::BadState),
        }
    }
    fn respond(&self, _: DefinitionInput, old: Life, event: Cause, now: Context) -> Result<Proposal, Failure> {
        let count = read_counter(1, &old.state)?;
        let submerged = wet(&now)?;
        let next = match event {
            Cause::Immersion(on) if on == submerged => start(now.tick, if on { WET } else { DRY }, count)?,
            Cause::Wake if submerged && old.form_id == WET => start(now.tick, SOAKED, count.saturating_add(1))?,
            Cause::Wake => start(now.tick, old.form_id, count)?,
            _ => return Err(Failure::BadReference),
        };
        Ok(Proposal { next, spend: 0, revise_body: false, commands: vec![], births: vec![] })
    }
}
element!(Wick);
