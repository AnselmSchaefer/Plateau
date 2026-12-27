//! A one-room house for the tiny, 4 cm square and 3.4 cm to the ridge (ISLAND_PLAN.md, I2).
//!
//! Its origin is the middle of its floor's underside. Floor, walls and roof are one solid of
//! wood; the door on the +x side and the windows are painted on, only to look at. It holds up
//! nothing and asks for nothing: it goes where what it rests on goes.
use plateau_sdk::*;

const HALF: f32 = 0.02;
const WALL: f32 = 0.0015;
const EAVES: f32 = 0.024;
const RIDGE: f32 = 0.034;

struct House;

impl Element for House {
    fn new(_: u64) -> Self { Self }
    fn name(&self) -> &str { "Tiny house" }

    fn scene(&self) -> Scene {
        let mut wood = MeshBuilder::new();
        wood.tint(176, 128, 82);
        wood.cuboid(point(0.0, 0.001, 0.0), point(HALF, 0.001, HALF), Material::Wood);
        let wall = 0.5 * (EAVES - 0.002);
        let y = 0.002 + wall;
        wood.tint(214, 186, 140);
        for s in [-1.0, 1.0] {
            wood.cuboid(point(s * (HALF - 0.5 * WALL), y, 0.0), point(0.5 * WALL, wall, HALF), Material::Wood);
            wood.cuboid(point(0.0, y, s * (HALF - 0.5 * WALL)), point(HALF - WALL, wall, 0.5 * WALL), Material::Wood);
        }
        // A gable roof running along x, a little wider than the walls.
        wood.tint(132, 74, 48);
        let over = HALF + 0.003;
        wood.flat_tri(point(-over, EAVES, -over), point(-over, RIDGE, 0.0), point(-over, EAVES, over), Material::Wood);
        wood.flat_tri(point(over, EAVES, over), point(over, RIDGE, 0.0), point(over, EAVES, -over), Material::Wood);
        for s in [-1.0, 1.0] {
            let (a, b) = (wood.vertex(point(-over, EAVES, s * over), point(0.0, 1.0, s), Material::Wood), wood.vertex(point(over, EAVES, s * over), point(0.0, 1.0, s), Material::Wood));
            let (c, d) = (wood.vertex(point(over, RIDGE, 0.0), point(0.0, 1.0, s), Material::Wood), wood.vertex(point(-over, RIDGE, 0.0), point(0.0, 1.0, s), Material::Wood));
            if s > 0.0 { wood.quad(a, b, c, d) } else { wood.quad(b, a, d, c) };
        }
        let mut paint = MeshBuilder::new();
        paint.stiff(point(HALF - 0.5 * WALL, 0.011, 0.0));
        paint.tint(92, 58, 34);
        paint.cuboid(point(HALF + 0.0002, 0.011, 0.0), point(0.0003, 0.009, 0.006), Material::Wood);
        paint.tint(255, 226, 150);
        for s in [-1.0, 1.0] {
            paint.stiff(point(0.0, 0.014, s * (HALF - 0.5 * WALL)));
            paint.cuboid(point(0.0, 0.014, s * (HALF + 0.0002)), point(0.005, 0.004, 0.0003), Material::Wood);
        }
        let mut scene = SceneBuilder::new();
        let wood = scene.add_mesh(wood.build());
        let paint = scene.add_mesh(paint.build());
        scene.place(wood, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        scene.place(paint, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        scene.build()
    }
}

element!(House);
