//! Pictures of the walled garden (POC_PLAN.md, step 4), played natively: its fixed views and plans
//! as its description gives them, and its reach maps showing the cave as the tiny's alone ("Done
//! when"). The pictures themselves are made by `examples/look.rs`.

mod played;

use std::sync::Arc;

use plateau_engine::compose::PlacementTransform;
use plateau_engine::picture::{Camera, Plan, map, picture, plan, plans, views};
use plateau_engine::reach::World;
use plateau_engine::scene::SceneWorld;
use plateau_engine::{Answer, Description, Instance, Material, MeshData, Region, Result, START, SIZES, Scene, Size, Solids, Vertex};

const SEED: u64 = 7;

fn garden() -> played::Native {
    played::area("garden", SEED)
}

#[test]
fn the_garden_s_views_and_plans_follow_from_what_it_describes() {
    let mut g = garden();
    let d = g.describe().unwrap();
    let names: Vec<String> = views(&mut g, &d).unwrap().into_iter().map(|(n, _)| n).collect();
    // An overview over the area, each size at the start, each place seen from somewhere clear of it.
    assert_eq!(names, ["over-the-area", "tiny-at-the-start", "person-at-the-start", "tiny-the-cave-behind-the-crack"]);
    let names: Vec<String> = plans(&d).into_iter().map(|(n, _, _)| n).collect();
    assert_eq!(names, ["plan", "plan-tiny-the-cave-behind-the-crack"]);
}

#[test]
fn the_cave_s_plan_is_cut_through_the_wall_above_it_and_shows_its_floor() {
    let d = garden().describe().unwrap();
    let (_, cave, _) = plans(&d).into_iter().find(|(n, _, _)| n.contains("cave")).unwrap();
    let side = 64;
    let pixels = plan(&|| Ok(garden()), &cave, side).unwrap();
    let at = |x: f32, z: f32| {
        let (i, j) = cave.pixel(x, z, side).unwrap();
        pixels[j * side + i]
    };
    // At the place: the cave's earthen floor, lit, under the wall cut away. Just south of the cave,
    // in the wall: stone, cut, flat and dark.
    let floor = at(cave.middle[0], cave.middle[1]);
    let wall = at(54.0, 30.6);
    assert!(floor[0] > floor[2] + 20, "the floor is earth, brown: {floor:?}");
    assert!(wall[0].abs_diff(wall[2]) < 12 && wall[0] < floor[0], "the wall is cut stone, grey and darker: {wall:?}");
}

#[test]
fn the_reach_maps_show_the_cave_as_the_tiny_s_alone() {
    let mut g = garden();
    let d = g.describe().unwrap();
    let mut world = World::new(&mut g, &d.places);
    let reaches = world.reaches().unwrap();
    let side = 256;
    let all = plans(&d);
    let bits = |s: Size| 1u8 << s as u8;
    let pixel = |p: &Plan, x: f32, z: f32| {
        let (i, j) = p.pixel(x, z, side).unwrap();
        j * side + i
    };

    // About the cave, cut away above it: what is opened at the place, and nowhere else about it
    // that a person stands, is the tiny's.
    let (_, cave, band) = all.iter().find(|(n, _, _)| n.contains("cave")).unwrap();
    let m = map(&world, &reaches, cave, *band, side);
    let at = pixel(cave, cave.middle[0], cave.middle[1]);
    assert_eq!(m.opens[at], bits(Size::Tiny), "the cave is opened by the tiny alone");
    assert_eq!(m.all[at], bits(Size::Tiny), "and only the tiny stand in it");
    let tiny_only = (0..side * side).filter(|&k| m.opens[k] == bits(Size::Tiny)).count();
    assert!(tiny_only > side * side / 20, "the cave fills a good part of its plan: {tiny_only} pixels");

    // The whole garden from above: the start is anyone's, and nobody steps onto the 2.4 m wall.
    let (_, whole, band) = &all[0];
    let m = map(&world, &reaches, whole, *band, side);
    let start = pixel(whole, START[0] as f32, START[1] as f32);
    assert!(m.all[start] != 0 && m.opens[start] == 0, "anyone stands at the start");
    assert_eq!(m.all[pixel(whole, 54.0, 40.0)], 0, "nobody steps onto the 2.4 m wall");
}

/// Level sand.
struct Sand;

impl Region for Sand {
    fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
        out.clear();
        out.extend(points.iter().map(|p| Answer::new(p[1], Material::Sand)));
        Ok(())
    }

    fn describe(&mut self) -> Result<Description> {
        unreachable!("no one asks what it is")
    }
}

/// A leaf two metres square lies level, two metres over the sand. It is no solid, so nothing a ray asks
/// on its way tells of it.
#[test]
fn a_leaf_is_in_the_picture_and_shades_the_ground_though_it_is_not_solid() {
    let corner = |x: f32, z: f32| Vertex { pos: [x, 0.0, z], normal: [0.0, 1.0, 0.0], material: Material::Leaf, tint: [0; 3] };
    let leaf = MeshData { vertices: vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)], indices: vec![0, 1, 2, 0, 2, 3], fastened: Vec::new() };
    let hung = Instance { id: 0, mesh: 0, pos: [0.0; 3], rot: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], solid: false };
    let mut world = SceneWorld::default();
    world.add_layer(1, &Scene { meshes: vec![leaf], instances: vec![hung], lights: Vec::new() }, Some(PlacementTransform::with_rot([0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0], 1.0)));
    assert_eq!(world.seen_box(1), Some(([-1.0, 2.0, -1.0], [1.0, 2.0, 1.0])));
    let (bare, leafy) = (Arc::new(SceneWorld::default()), Arc::new(world));

    // Seen from the south and a little above it: the leaf where it hangs, and its shade on the sand
    // to the north-west of it, away from the sun.
    let (w, h) = (160, 90);
    let camera = Camera { eye: [0.0, 4.0, 8.0], at: [0.0, 1.0, 0.0], fov: 60.0, size: SIZES[1].1 };
    let seen = |world: &Arc<SceneWorld>| picture(&|| Ok(Solids { region: Sand, world: world.clone() }), &camera, w, h).unwrap();
    let (without, with) = (seen(&bare), seen(&leafy));
    let at = |p: [f32; 3]| {
        // Straight ahead is down the picture's middle: 8 m north for 3 m down.
        let (y, z) = (p[1] - 4.0, 8.0 - p[2]);
        let long = 73f32.sqrt();
        let (deep, up) = ((8.0 * z - 3.0 * y) / long, (8.0 * y + 3.0 * z) / long);
        let half = 30f32.to_radians().tan() * deep;
        let (i, j) = ((p[0] / half * 0.5 + 0.5) * w as f32, (0.5 - 0.5 * up / half * w as f32 / h as f32) * h as f32);
        j as usize * w + i as usize
    };
    let bright = |c: [u8; 3]| c.iter().map(|&c| c as i32).sum::<i32>();
    let (on_the_leaf, in_its_shade, beside_it) = (at([0.0, 2.0, 0.0]), at([-1.37, 0.0, -1.51]), at([2.0, 0.0, -1.51]));
    assert!(without[on_the_leaf][0] > without[on_the_leaf][2] && with[on_the_leaf][1] > with[on_the_leaf][0] + 40, "green before the sand: {:?}", with[on_the_leaf]);
    assert!(bright(with[in_its_shade]) + 150 < bright(without[in_its_shade]), "{:?} in its shade, {:?} without it", with[in_its_shade], without[in_its_shade]);
    assert_eq!(with[beside_it], without[beside_it]);

    // A plan is of what one can walk on: it is not in one.
    let below = Plan { middle: [0.0, 0.0], half: 4.0, top: 6.0, size: SIZES[1].1 };
    let from_above = |world: &Arc<SceneWorld>| plan(&|| Ok(Solids { region: Sand, world: world.clone() }), &below, 32).unwrap();
    assert!(from_above(&bare) == from_above(&leafy));
}
