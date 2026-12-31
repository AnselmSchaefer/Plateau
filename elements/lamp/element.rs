//! A charged brass work lamp. Press the red switch to save what is left.
use plateau_sdk::{life::*, *};

const BULB: Point = point(0.0, 0.39, 0.0);
const COLOUR: [f32; 3] = [1.0, 0.76, 0.42];
const POWER: f32 = 95.0;
const RANGE: f32 = 7.0;

struct Lamp;
impl Element for Lamp {
    fn new(_: u64) -> Self {
        Self
    }
    fn name(&self) -> &str {
        "Brass work lamp"
    }
    fn scene(&self) -> Scene {
        let mut frame = MeshBuilder::new();
        frame.tint(64, 59, 55);
        frame.sweep_tube(
            &[
                (point(0.0, 0.0, 0.0), 0.18),
                (point(0.0, 0.045, 0.0), 0.18),
                (point(0.0, 0.095, 0.0), 0.13),
            ],
            16,
            true,
            Material::Stone,
        );
        frame.tint(190, 132, 59);
        frame.sweep_tube(
            &[
                (point(0.0, 0.09, 0.0), 0.12),
                (point(0.0, 0.15, 0.0), 0.05),
                (point(0.0, 0.29, 0.0), 0.04),
                (point(0.0, 0.31, 0.0), 0.10),
            ],
            12,
            true,
            Material::Stone,
        );
        frame.sweep_tube(
            &[
                (point(0.0, 0.48, 0.0), 0.15),
                (point(0.0, 0.54, 0.0), 0.07),
                (point(0.0, 0.56, 0.0), 0.04),
            ],
            16,
            true,
            Material::Stone,
        );
        frame.tint(255, 227, 157);
        frame.ellipsoid(BULB, point(0.095, 0.11, 0.095), 16, 10, Material::Sand);

        let mut switch = MeshBuilder::new();
        switch.stiff(point(0.0, -0.05, -0.04));
        switch.tint(200, 46, 28);
        switch.cuboid(point(0.0, 0.0, 0.0), point(0.055, 0.04, 0.045), Material::Wood);
        let mut scene = SceneBuilder::new();
        let base = scene.add_mesh(frame.build());
        let button = scene.add_mesh(switch.build());
        let unit = point(1.0, 1.0, 1.0);
        scene.place(base, point(0.0, 0.0, 0.0), Quat::IDENTITY, unit, true);
        scene.spawn(1, button, point(0.0, 0.11, 0.14), Quat::IDENTITY, unit, false);
        scene.light(1, BULB, COLOUR, POWER, RANGE);
        scene.build()
    }

    fn lifecycle(&self) -> Option<&dyn Lifecycle> {
        Some(self)
    }
}

fn start(tick: u64, on: bool, left: u64) -> Result<Start, Failure> {
    let wake_at = if on {
        Some(tick.checked_add(60.min(left)).ok_or(Failure::BadDeadline)?)
    } else {
        None
    };
    let value = Life {
        form_id: if on { 2 } else { 1 },
        state: counter(1, (300 - left) as u16),
    };
    Ok(Start { value, wake_at })
}

impl Lifecycle for Lamp {
    fn describe_forms(&self) -> Definition {
        let form = |id, name: &str, use_item| Form {
            id,
            name: name.into(),
            events: Subscriptions {
                use_item,
                ..Default::default()
            },
            probes: vec![],
        };
        Definition {
            forms: vec![form(2, "lit", true), form(1, "off", true), form(3, "powered base", false)],
            parameters: vec![],
            mature: None,
            stocked: 0,
        }
    }

    fn initial(&self, _: DefinitionInput, form: u16, now: Context) -> Result<Start, Failure> {
        if now.stock != 300 || !matches!(form, 1 | 2) {
            return Err(Failure::BadState);
        }
        start(now.tick, form == 2, now.stock)
    }

    fn validate_life(&self, _: DefinitionInput, current: Life) -> Result<(), Failure> {
        match (current.form_id, read_counter(1, &current.state)?) {
            (1 | 3, 0..=300) | (2, 0..=299) => Ok(()),
            _ => Err(Failure::BadState),
        }
    }

    fn describe_body(&self, input: DefinitionInput, current: Life, _: u32) -> Result<Body, Failure> {
        self.validate_life(input, current)?;
        Ok(Body {
            shape: self.scene(),
            parts: vec![],
            part_ids: vec![],
            anchors: vec![
                Anchor { id: 1, at: point(0.0, 0.11, 0.14), part_id: None },
                Anchor { id: 2, at: point(0.0, 0.04, 0.0), part_id: None },
                Anchor { id: 3, at: BULB, part_id: None },
            ],
            offers: Affordances { seats: vec![], controls: vec![], climbs: vec![] },
            seat_anchors: vec![],
            control_anchors: vec![],
            climb_anchors: vec![],
        })
    }

    fn respond(&self, _: DefinitionInput, current: Life, event: Cause, now: Context) -> Result<Proposal, Failure> {
        if current.form_id == 3 {
            return Err(Failure::Unavailable);
        }
        let lit = current.form_id == 2;
        let pressed = match event {
            Cause::UseItem(1) => true,
            Cause::Wake if lit => false,
            _ => return Err(Failure::BadReference),
        };
        if u64::from(read_counter(1, &current.state)?) + now.stock != 300 {
            return Err(Failure::BadState);
        }
        if !lit && now.stock == 0 {
            return Err(Failure::Exhausted);
        }
        let spend = if lit { (now.tick - now.last_commit).min(now.stock) } else { 0 };
        let left = now.stock - spend;
        let on = (lit ^ pressed) && left > 0;
        let next = start(now.tick, on, left)?;
        Ok(Proposal {
            next,
            spend,
            revise_body: false,
            commands: vec![Command::SetLight(light(1, BULB, COLOUR, if on { POWER } else { 0.0 }, RANGE))],
            births: vec![],
        })
    }

    fn partition(&self, _: DefinitionInput, current: Life, _: Separation, pieces: Vec<Fragment>, now: Context) -> Result<Vec<Survivor>, Failure> {
        if u64::from(read_counter(1, &current.state)?) + now.stock != 300 {
            return Err(Failure::BadState);
        }
        let lit = current.form_id == 2;
        let spend = if lit { (now.tick - now.last_commit).min(now.stock) } else { 0 };
        let left = now.stock - spend;
        let mut out = Vec::new();
        for frag in pieces {
            // Only the fragment holding the power source (anchor 2) retains the stored energy.
            // A detached casing/bulb gets no energy and stays inert.
            if !frag.anchors.contains(&2) {
                continue;
            }
            if frag.anchors.contains(&1) && frag.anchors.contains(&3) {
                let on = lit && left > 0;
                out.push(Survivor { index: frag.index, next: start(now.tick, on, left)?, stock: left });
            } else {
                out.push(Survivor {
                    index: frag.index,
                    next: Start { value: Life { form_id: 3, state: counter(1, (300 - left) as u16) }, wake_at: None },
                    stock: left,
                });
            }
        }
        Ok(out)
    }
}
element!(Lamp);
