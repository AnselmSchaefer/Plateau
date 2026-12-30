//! A tiny deck. The middle bearer sits on the named support at the origin.
use plateau_sdk::*;

struct Deck;

impl Element for Deck {
    fn new(_: u64) -> Self { Self }
    fn name(&self) -> &str { "Branch platform" }

    fn declares(&self) -> Vec<RelationKind> {
        vec![RelationKind::new("mount", ends::ELEMENT, ends::ELEMENT)
            .cardinality(Cardinality::OnePerFrom).acyclic().holds_up().moves_with().on_cut(OnCut::Anchor).values(1)]
    }

    fn scene(&self) -> Scene {
        let mut wood = MeshBuilder::new();
        wood.tint(121, 71, 37);
        for x in [-0.032, 0.0, 0.032] {
            wood.cuboid(point(x, 0.004, 0.0), point(0.004, 0.004, 0.044), Material::Wood);
        }
        for i in -2..=2 {
            wood.tint(205, if i % 2 == 0 { 155 } else { 143 }, 82);
            wood.cuboid(point(0.0, 0.011, i as f32 * 0.018), point(0.055, 0.003, 0.0085), Material::Wood);
        }
        // A balanced pair of approach planks. An end can cross a plot
        // boundary even when the whole crown is on the owner's side.
        let span = param(&params(), 0, 0.0).clamp(0.0, 1.0);
        if span > 0.0 {
            wood.tint(182, 127, 79);
            for side in [-1.0, 1.0] {
                wood.cuboid(point(0.0, 0.011, side * (0.044 + span * 0.5)), point(0.022, 0.003, span * 0.5), Material::Wood);
            }
        }
        let mut scene = SceneBuilder::new();
        let deck = scene.add_mesh(wood.build());
        scene.place(deck, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        scene.build()
    }
}
element!(Deck);
