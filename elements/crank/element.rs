//! A hand crank on a post (`elements/crank/element.rs`): a generator to power things
//! (`WORLD_PLAN.md`, phase O).
//!
//! Pure procedural `Scene` layer: a timber post on a stone foot set into the ground, a drum at its top and a handle
//! that turns (dynamic instance 1), and a brass socket low on the post where a wire is fixed.
//!
//! It declares one kind of relation, `crank/powers`: the crank powering an element (a lantern).
//! Properties, not code: one crank to a thing powered (`one_per_to`); cut apart, the piece holding
//! the socket keeps it, on either end (`on_cut: anchor`: fix it with the anchors where its wire
//! goes, `SOCKET` on the crank); taken away or carried off, the wire comes away. While it powers
//! anything its handle turns of itself (`relations()`), as one turning it would; what it powers
//! reads the relation in its own `tick` (the post lantern burns brighter).

use plateau_sdk::*;

/// Where the wire is fixed on the crank, in its own frame: low on the post's south face.
pub const SOCKET: Point = Point { x: 0.0, y: 0.3, z: 0.09 };
const DRUM: Point = Point { x: 0.0, y: 1.05, z: 0.0 };

struct Crank {
    turn: f32,
}

impl Element for Crank {
    fn new(_seed: u64) -> Self {
        Crank { turn: 0.0 }
    }

    fn name(&self) -> &str {
        "Hand Crank"
    }

    fn scene(&self) -> Scene {
        let mut post = MeshBuilder::new();
        post.tint(190, 186, 178);
        // Its stone foot set into the ground: it stands where it is put.
        post.cuboid(point(0.0, 0.0, 0.0), point(0.16, 0.16, 0.16), Material::Stone);
        post.tint(168, 140, 112);
        post.cuboid(point(0.0, 0.6, 0.0), point(0.07, 0.45, 0.07), Material::Wood);
        post.tint(150, 150, 158);
        post.sweep_tube(&[(point(-0.1, DRUM.y, 0.0), 0.11), (point(0.1, DRUM.y, 0.0), 0.11)], 10, true, Material::Stone);
        // The socket, brass, where the wire is fixed.
        post.tint(222, 180, 90);
        post.cuboid(SOCKET, point(0.03, 0.03, 0.02), Material::Stone);
        // The handle: an arm off the drum's axle and a grip, turning about x.
        let mut handle = MeshBuilder::new();
        handle.moving(point(0.0, 0.0, 0.0));
        handle.tint(120, 96, 70);
        handle.cuboid(point(0.14, 0.0, 0.09), point(0.02, 0.02, 0.11), Material::Wood);
        handle.sweep_tube(&[(point(0.14, 0.0, 0.2), 0.022), (point(0.26, 0.0, 0.2), 0.022)], 6, true, Material::Wood);
        let mut sc = SceneBuilder::new();
        let m_post = sc.add_mesh(post.build());
        let m_handle = sc.add_mesh(handle.build());
        sc.place(m_post, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.spawn(1, m_handle, DRUM, Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }

    fn declares(&self) -> Vec<RelationKind> {
        vec![RelationKind::new("powers", ends::ELEMENT, ends::ELEMENT).cardinality(Cardinality::OnePerTo).on_cut(OnCut::Anchor)]
    }

    fn tick(&mut self, dt: f32, _now: &Now) -> Vec<Command> {
        // Powering something, it turns of itself.
        if !relations().iter().any(|r| r.is("powers") && r.outgoing) {
            return Vec::new();
        }
        self.turn += dt * 3.0;
        vec![Command::SetTransform(instance(1, 1, DRUM, Quat::from_axis_angle(point(1.0, 0.0, 0.0), self.turn), point(1.0, 1.0, 1.0), false))]
    }

    fn interact(&mut self, p: &PlayerState, _now: &Now) -> Vec<Command> {
        if p.target != 1 && p.target != 0 {
            return Vec::new();
        }
        let powered: Vec<String> = relations().into_iter().filter(|r| r.is("powers") && r.outgoing).map(|r| r.other).collect();
        let said = if powered.is_empty() { "Crank: powering nothing.".to_string() } else { format!("Crank: powering #{}.", powered.join(", #")) };
        vec![Command::Say(said)]
    }
}

element!(Crank);
