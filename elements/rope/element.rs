//! A hank of rope (`elements/rope/element.rs`), to tie things together (`WORLD_PLAN.md`, phase O).
//!
//! Pure procedural `Scene` layer: a rope 1.4 m long and 10 cm thick (a fat mooring line, so a saw
//! finds it), lying along x on `y >= 0`, with an eye spliced at one end (`Material::Wood`, fibrous:
//! it floats, and a saw cuts it).
//!
//! It declares one kind of relation, `rope/tether`: the rope tied to an element or an area's
//! object (a raft, a boat). Properties, not code: one thing to a rope (`one_per_from`); the rope
//! goes with what it is tied to wherever the world moves it (`moves_with`: towed behind a boat
//! rowed); cut through, it ties nothing (`on_cut: ends`); taken away, the knot goes with it; carried
//! elsewhere or fallen, it stays tied (a rope's length).

use plateau_sdk::*;

struct Rope {
    seed: u64,
}

impl Element for Rope {
    fn new(seed: u64) -> Self {
        Rope { seed }
    }

    fn name(&self) -> &str {
        "Rope"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 7);
        let r = 0.05;
        let mut line = MeshBuilder::new();
        line.tint(214, 190, 140);
        // A little slack along its length.
        let sag = s.next(-0.04, 0.04);
        line.sweep_tube(
            &[(point(-0.7, r, 0.0), r), (point(-0.25, r, sag), r), (point(0.25, r, -sag), r), (point(0.62, r, 0.0), r)],
            8,
            true,
            Material::Wood,
        );
        // The spliced eye at its end, only to look at.
        let mut eye = MeshBuilder::new();
        eye.stiff(point(0.6, r, 0.0));
        eye.tint(198, 172, 122);
        let knots: Vec<(Point, f32)> = (0..=10)
            .map(|k| {
                let a = k as f32 / 10.0 * 6.0;
                (point(0.72 + 0.09 * cos(a), r, 0.09 * sin(a)), 0.022)
            })
            .collect();
        eye.sweep_tube(&knots, 6, true, Material::Wood);
        let mut sc = SceneBuilder::new();
        let m_line = sc.add_mesh(line.build());
        let m_eye = sc.add_mesh(eye.build());
        sc.place(m_line, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(m_eye, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }

    fn declares(&self) -> Vec<RelationKind> {
        vec![RelationKind::new("tether", ends::ELEMENT, ends::ELEMENT | ends::OBJECT).cardinality(Cardinality::OnePerFrom).moves_with().stays_moved()]
    }

    fn interact(&mut self, p: &PlayerState, _now: &Now) -> Vec<Command> {
        if p.target != 0 {
            return Vec::new();
        }
        let tied = relations().into_iter().find(|r| r.is("tether") && r.outgoing);
        match tied {
            Some(r) => vec![Command::Say(format!("Rope: tied to {}.", r.other))],
            None => Vec::new(),
        }
    }
}

element!(Rope);
