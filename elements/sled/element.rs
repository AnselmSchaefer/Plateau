//! A hand sled (`elements/sled/element.rs`) with a lead rope, pulled along by whoever takes its lead
//! (`WORLD_PLAN.md`, phase O's leftovers: an element writing its own relations, a tie of some
//! length, a tie toward a character).
//!
//! Pure procedural `Scene` layer: two runners and a slatted deck of wood, 1.1 m long and 0.55 m
//! wide, its lead's eye at its front (-z). It lies loose on what it is set on.
//!
//! It declares one kind of relation, `sled/lead`: the sled led by a character (or tied to another
//! element: a sled behind a cart). Properties, not code: one lead a sled (`one_per_from`); it goes
//! with what holds its lead (`moves_with`) only once that is farther than the lead is long (its one
//! number, `length`): slack, it stays where it is; taut, it is drawn over the ground after them.
//! Sawn through, it is led no more; carried elsewhere, it stays led.
//!
//! `interact` (`F`) takes its lead for whoever pressed it (`relate`, to `@`), `LEAD` long, or lets it
//! go if they hold it; the engine checks it as a player's tie (whoever may carry the sled may lead
//! it) and writes it as theirs, logged and undone with the rest.

use plateau_sdk::*;

struct Sled {
    seed: u64,
}

/// How long its lead is (metres), and where its eye is (its front).
const LEAD: f32 = 1.6;
const EYE: (f32, f32) = (0.2, -0.6);

impl Element for Sled {
    fn new(seed: u64) -> Self {
        Sled { seed }
    }

    fn name(&self) -> &str {
        "Sled"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 41);
        let mut body = MeshBuilder::new();
        // Two runners, curled up at the front.
        body.tint(120, 86, 58);
        for side in [-1.0f32, 1.0] {
            let x = side * 0.24;
            body.sweep_tube(
                &[(point(x, 0.03, 0.55), 0.03), (point(x, 0.03, -0.38), 0.03), (point(x, 0.08, -0.52), 0.03), (point(x, 0.17, -0.56), 0.03)],
                6,
                true,
                Material::Wood,
            );
            // Two posts from each runner up to the deck.
            for z in [-0.3f32, 0.35] {
                body.cuboid(point(x, 0.1, z), point(0.025, 0.05, 0.025), Material::Wood);
            }
        }
        // The deck: slats across, each a little different.
        for k in 0..6 {
            let z = -0.38 + k as f32 * 0.16;
            let c = (182.0 + s.next(-14.0, 14.0)) as u8;
            body.tint(c, (c as f32 * 0.78) as u8, (c as f32 * 0.56) as u8);
            body.cuboid(point(0.0, 0.17, z), point(0.28, 0.02, 0.065), Material::Wood);
        }
        // The eye its lead is tied to.
        body.tint(214, 190, 140);
        let eye: Vec<(Point, f32)> = (0..=10)
            .map(|k| {
                let a = k as f32 / 10.0 * 6.0;
                (point(0.0, EYE.0 + 0.05 * sin(a), EYE.1 - 0.05 * cos(a)), 0.015)
            })
            .collect();
        body.sweep_tube(&eye, 6, true, Material::Wood);
        let mut sc = SceneBuilder::new();
        let m = sc.add_mesh(body.build());
        sc.place(m, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.build()
    }

    fn declares(&self) -> Vec<RelationKind> {
        vec![RelationKind::new("lead", ends::ELEMENT, ends::CHARACTER | ends::ELEMENT).cardinality(Cardinality::OnePerFrom).moves_with().length().stays_moved()]
    }

    fn interact(&mut self, p: &PlayerState, _now: &Now) -> Vec<Command> {
        if p.target != 0 {
            return Vec::new();
        }
        match relations().into_iter().find(|r| r.is("lead") && r.outgoing) {
            // Let go by who holds it; anyone else is told who does.
            Some(r) if r.other.starts_with('@') => vec![unrelate("lead", &r.other)],
            Some(r) => vec![Command::Say(format!("Sled: its lead is tied to {}.", r.other))],
            None => vec![relate("lead", "@", &[LEAD]), Command::Say("Sled: you take its lead.".into())],
        }
    }
}

element!(Sled);
