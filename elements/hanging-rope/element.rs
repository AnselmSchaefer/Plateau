//! A rope for the tiny, hooked over the edge of what it hangs from (ISLAND_PLAN.md, I2).
//!
//! Its origin is the rope's lower end. It rises straight up its first parameter's length (default
//! 19 cm), where a short hook bends off along -x and lies on top of a deck. The hook resting there
//! is what holds it up, so it goes wherever that deck goes. It offers one hold the whole way up
//! for bodies 8.5 mm to 10 cm tall: anyone that small climbs it, whatever their own grip, and
//! slides down it no faster than they walk. A person is too heavy for a rope 4 mm thick.
use plateau_sdk::*;

const R: f32 = 0.002;
const HOOK: f32 = 0.012;

struct Rope;

fn length() -> f32 {
    param(&params(), 0, 0.19).clamp(0.02, 1.5)
}

impl Element for Rope {
    fn new(_: u64) -> Self { Self }
    fn name(&self) -> &str { "Hanging rope" }

    fn scene(&self) -> Scene {
        let top = length();
        let mut line = MeshBuilder::new();
        line.tint(214, 190, 140);
        line.sweep_tube(&[(point(0.0, 0.0, 0.0), R), (point(0.0, 0.5 * top, 0.0), R), (point(0.0, top, 0.0), R)], 6, true, Material::Wood);
        // Bent over the edge: its underside at the rope's length, on the deck.
        line.sweep_tube(&[(point(0.0, top + R, 0.0), R), (point(-HOOK, top + R, 0.0), R)], 6, true, Material::Wood);
        // A knot at the foot to hold, only to look at.
        let mut knot = MeshBuilder::new();
        knot.stiff(point(0.0, 0.004, 0.0));
        knot.tint(198, 172, 122);
        knot.ellipsoid(point(0.0, 0.004, 0.0), point(1.8 * R, 2.4 * R, 1.8 * R), 8, 5, Material::Wood);
        let mut scene = SceneBuilder::new();
        let line = scene.add_mesh(line.build());
        let knot = scene.add_mesh(knot.build());
        scene.place(line, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        scene.place(knot, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        scene.build()
    }

    fn affordances(&self) -> Affordances {
        let top = length();
        Affordances {
            seats: Vec::new(),
            controls: Vec::new(),
            climbs: vec![Climb::new("rope", point(0.0, 0.004, 0.0), point(0.0, top, 0.0), 0.01, 0.0085, 0.1)],
        }
    }
}

element!(Rope);
