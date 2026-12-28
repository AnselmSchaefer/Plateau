//! Phase I (WORLD_PLAN.md): one element, made once, fits any number of openings by the params each
//! site gives it (`SiteContext::params`), placed where the site is, scaled by nothing but the
//! site's own frame: the carried door into a round tunnel, a square doorway and a wide low arch,
//! and into each again once it is widened.

mod played;

use std::path::PathBuf;
use std::sync::Arc;

use plateau_engine::body;
use plateau_engine::compose::{CompiledElement, Composed, ComposedLog};
use plateau_engine::edit::{Edit, EditLog, Shape, surface_normal};
use plateau_engine::fit::{cavity_fit, fit_to_site, fit_transform};
use plateau_engine::scene::SceneWorld;
use plateau_engine::site::{self, SiteContext, SiteProbe};
use plateau_engine::{Limits, Material, Region, SIZES};

const TINY: f32 = SIZES[0].1;
const PERSON: f32 = SIZES[1].1;

type World = Composed<played::Native, Arc<ComposedLog>>;

fn door() -> Arc<CompiledElement> {
    let rel = "elements/modules/hobbit-door.wasm";
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(rel);
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (run ./elements/build.sh)", path.display()));
    CompiledElement::load(rel, &bytes, Limits::default()).unwrap()
}

fn garden_with(edits: &[Edit]) -> World {
    let log = ComposedLog::new(Arc::new(EditLog::from_edits(edits.to_vec()).unwrap()), Vec::new(), 1);
    Composed::new(played::area("garden", 7), Arc::new(log))
}

fn measured(area: &mut dyn Region, from: [f32; 3], size: f32) -> SiteContext {
    let t = body::look(area, from.map(|c| c as f64), [0.0, 0.0, -1.0], size, size * 45.0).unwrap().expect("something looked at");
    let normal = surface_normal(area, t, size).unwrap();
    SiteContext::measure(area, &SiteProbe { target: t.map(|c| c as f32), normal, from: Some(from), size }).unwrap()
}

/// A block of soil on the lawn, a person's height and more (`scale` times as large), its face at
/// z = 49.
fn block(scale: f32, size: f32) -> Edit {
    Edit::add(Shape::Box { half: [3.0 * scale, 2.5 * scale, 3.0 * scale], round: 0.1 * scale }, [32.0, 1.5 * scale, 49.0 - 3.0 * scale], 0.0, Material::Soil, size)
}

/// A tunnel of the round brush, radius `r`, straight in from z = 49 at height `y`.
fn round(r: f32, y: f32, size: f32) -> Vec<Edit> {
    (0..6).map(|k| Edit::carve(Shape::Sphere { radius: r }, [32.0, y, 49.0 - 0.45 * r * k as f32], 0.35 * r, None, size)).collect()
}

/// A square doorway `w` wide and `h` high, dug in from z = 49 with the block brush.
fn square(w: f32, h: f32, size: f32) -> Vec<Edit> {
    (0..6).map(|k| Edit::carve(Shape::Box { half: [0.5 * w, 0.5 * h, 0.27 * h], round: 0.02 * h }, [32.0, 0.5 * h, 49.0 - 0.23 * h * k as f32], 0.0, None, size)).collect()
}

/// A low doorway twice as wide as it is high, its corners well rounded.
fn arch(w: f32, size: f32) -> Vec<Edit> {
    (0..6).map(|k| Edit::carve(Shape::Box { half: [0.5 * w, 0.25 * w, 0.3 * w], round: 0.2 * w }, [32.0, 0.25 * w, 49.0 - 0.25 * w * k as f32], 0.0, None, size)).collect()
}

/// The door fitted to the opening seen from `from` in `edits` by the site's params, and held to it.
fn fits_by_params(what: &str, edits: &[Edit], from: [f32; 3], size: f32) -> (SiteContext, Vec<f32>) {
    let door = door();
    let world = SceneWorld::default();
    let mut area = garden_with(edits);
    let site = measured(&mut area, from, size);
    let c = site.cavity.clone().unwrap_or_else(|| panic!("{what}: no opening"));
    assert!(c.walkable, "{what}: {}", site.summary());
    let fitted = fit_to_site(&mut area, &world, &site, &door, 7).unwrap().unwrap_or_else(|why| panic!("{what}: {why}"));
    assert_eq!(fitted.tf, site.frame, "{what}: placed where the site is, as it is");
    assert_eq!(fitted.params, site.params(), "{what}: given the site's params");
    let fit = cavity_fit(&mut area, &world, &site, &door, 7, &fitted.params, fitted.tf).unwrap().unwrap_or_else(|why| panic!("{what}: {why}"));
    assert!(fit.leaf && fit.walkable, "{what}: {fit:?}");
    (site, fitted.params)
}

#[test]
fn the_site_s_params_are_its_opening_in_local_metres() {
    let mut edits = vec![block(1.0, PERSON)];
    edits.extend(square(1.2, 2.2, PERSON));
    let mut area = garden_with(&edits);
    let s = measured(&mut area, [32.3, 1.6, 52.0], PERSON);
    let p = s.params();
    assert_eq!(p.len(), site::PARAMS);
    assert_eq!(p[site::P_OPENING], 1.0);
    assert!((p[site::P_WIDTH] - 1.2).abs() < 0.02 && (p[site::P_HEIGHT] - 2.2).abs() < 0.03, "{p:?}");
    assert!((p[site::P_MIDDLE] - 1.1).abs() < 0.05, "{p:?}");
    assert_eq!(p[site::P_WALKABLE], 1.0);
    // Straight right, up, left and down from the middle: half the width, half the height.
    let r = |k: usize| p[site::P_RADII + k];
    let q = site::SPOKES / 4;
    assert!((r(0) - 0.6).abs() < 0.02 && (r(2 * q) - 0.6).abs() < 0.02, "{p:?}");
    assert!((r(q) - 1.1).abs() < 0.03 && (r(3 * q) - p[site::P_MIDDLE]).abs() < 1e-6, "{p:?}");

    // The same doorway dug by a tiny at a hundredth the size: the same params, to within what
    // a hundredth of the measuring is.
    let mut edits = vec![block(0.01, TINY)];
    edits.extend(square(0.012, 0.022, TINY));
    let mut area = garden_with(&edits);
    let tiny = measured(&mut area, [32.003, 0.016, 49.03], TINY).params();
    for k in 0..site::PARAMS {
        assert!((tiny[k] - p[k]).abs() < 0.05 + 0.03 * p[k].abs(), "param {k}: {} against {}", tiny[k], p[k]);
    }

    // Lawn: no opening, all nought but the first.
    let mut lawn = played::area("garden", 7);
    let probe = SiteProbe { target: [46.0, 0.0, 47.0], normal: [0.0, 1.0, 0.0], from: Some([46.0, 1.6, 48.0]), size: PERSON };
    let none = SiteContext::measure(&mut lawn, &probe).unwrap().params();
    assert_eq!(none, vec![0.0; site::PARAMS]);
}

#[test]
fn the_door_made_once_fits_three_openings_by_params_alone_and_again_once_each_is_widened() {
    let person = |cut: Vec<Edit>| {
        let mut e = vec![block(1.0, PERSON)];
        e.extend(cut);
        e
    };
    // What, dug as it is and then widened, seen from where, by someone how tall.
    type Case = (&'static str, Vec<Edit>, Vec<Edit>, [f32; 3], f32);
    let cases: [Case; 3] = [
        ("round tunnel", person(round(1.15, 1.1, PERSON)), person(round(1.4, 1.3, PERSON)), [32.0, 1.3, 53.0], PERSON),
        ("square doorway", person(square(1.2, 2.2, PERSON)), person(square(1.6, 2.4, PERSON)), [32.3, 1.6, 53.0], PERSON),
        ("tiny's low arch", {
            let mut e = vec![block(0.015, TINY)];
            e.extend(arch(0.04, TINY));
            e
        }, {
            let mut e = vec![block(0.015, TINY)];
            e.extend(arch(0.05, TINY));
            e
        }, [32.0, 0.01, 49.05], TINY),
    ];
    let door = door();
    for (what, before, after, from, size) in cases {
        let (site, params) = fits_by_params(what, &before, from, size);
        // Made for no opening in particular, the round door does not fit the square or the arch
        // however it is turned and scaled; by params, it does.
        if what != "round tunnel" {
            let mut area = garden_with(&before);
            assert!(fit_transform(&mut area, &SceneWorld::default(), &site, &door.preview_scene).unwrap().is_err(), "{what}");
        }
        // Widened: the old params no longer fit where the opening now is; the new ones do.
        let (wider, again) = fits_by_params(&format!("{what}, widened"), &after, from, size);
        assert!(again[site::P_WIDTH] > params[site::P_WIDTH] * 1.1, "{what}: {} then {}", params[site::P_WIDTH], again[site::P_WIDTH]);
        let mut area = garden_with(&after);
        let old = cavity_fit(&mut area, &SceneWorld::default(), &wider, &door, 7, &params, wider.frame).unwrap();
        assert!(old.is_err(), "{what}: the door made for the opening before it was widened should not fit it now");
    }
}

/// A hole of two balls one behind the other has a rim where they meet, too: the tester's door went to
/// that one, 1.5 m further in and turned aside, when they aimed at the wall beyond it (G37). It goes to
/// the first rim on the way in, facing out, wherever in the hole one aims. And there is no room in a
/// ball for the door to swing inwards (G38); outwards there is.
#[test]
fn wherever_in_a_hole_one_aims_the_door_goes_to_its_mouth() {
    let hole = [[32.0, 1.3, 48.7], [32.25, 1.25, 46.9]].map(|c| Edit::carve(Shape::Sphere { radius: 1.3 }, c, 0.0, None, PERSON));
    let mut area = garden_with(&[&[block(1.0, PERSON)], &hole[..]].concat());
    let from = [32.0f32, 1.6, 53.0];
    let mut seen = Vec::new();
    for to in [[32.2, 1.3, 46.0], [31.2, 1.0, 47.9], [32.9, 1.6, 47.7], [32.0, 2.4, 48.2], [33.2, 1.3, 46.6]] {
        let d = [0, 1, 2].map(|a| to[a] - from[a]);
        let l = d.iter().map(|c| c * c).sum::<f32>().sqrt();
        let t = body::look(&mut area, from.map(f64::from), d.map(|c| c / l), PERSON, 20.0).unwrap().unwrap();
        let normal = surface_normal(&mut area, t, PERSON).unwrap();
        let site = SiteContext::measure(&mut area, &SiteProbe { target: t.map(|c| c as f32), normal, from: Some(from), size: PERSON }).unwrap();
        let out = site.frame.local_to_world_dir([0.0, 0.0, 1.0]);
        assert!((site.frame.pos[2] - 49.0).abs() < 0.35 && out[2] > 0.97, "aimed at {to:?}: {:?}, facing {out:?}", site.frame.pos);
        let p = site.params();
        let [inwards, outwards] = [p[site::P_SWING], p[site::P_SWING + 1]];
        assert!(inwards < 1.2 && outwards > 1.55, "aimed at {to:?}: room to swing {inwards} in, {outwards} out");
        seen.push(site.frame.pos);
    }
    assert!(seen.iter().all(|p| (0..3).all(|a| (p[a] - seen[0][a]).abs() < 0.1)), "{seen:?}");
}

mod in_the_world {
    //! The same, played: placed through `World::apply` with its site's params, the door is made for its
    //! doorway once. The doorway made wider leaves it as it is (hand test, G40: it grew and moved with
    //! each stroke beside it), a gap round it where the soil was; with nothing left to touch, it falls.

    use super::*;
    use plateau_engine::body::Body;
    use plateau_engine::edit::{SavedTile, WorldSave};
    use plateau_engine::graph::Opening;
    use plateau_engine::live::{Action, Actor, Outcome, SculptTarget, Summary, World};
    use plateau_engine::modules::ModuleCheck;
    use plateau_engine::physics::Tool;

    const DOOR: &str = "elements/modules/hobbit-door.wasm";

    fn open() -> World {
        let mut save = WorldSave::new("The walled garden", 7, Vec::new());
        save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
    }

    fn done(outcome: Outcome) -> Summary {
        match outcome {
            Outcome::Done(s) => s,
            other => panic!("not done: {other:?}"),
        }
    }

    fn sculpt(world: &mut World, body: &mut Body, edits: &[Edit]) -> Vec<Summary> {
        edits
            .iter()
            .map(|&edit| done(world.apply(Actor { id: "local", body }, Action::Sculpt { edit, hit: edit.center, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } })))
            .collect()
    }

    fn site(world: &mut World, from: [f32; 3]) -> SiteContext {
        measured(&mut world.combined(), from, PERSON)
    }

    /// Placed as play places what it fitted: where `fit_to_site` says, given what it says.
    fn place_fitted(world: &mut World, body: &mut Body, site: &SiteContext) -> u32 {
        let door = door();
        let fitted = fit_to_site(&mut world.combined(), &SceneWorld::default(), site, &door, 7).unwrap().unwrap();
        let tf = fitted.tf;
        let place = Action::Place {
            module: DOOR.into(),
            pos: tf.pos,
            yaw: 0.0,
            rot: Some(tf.rot),
            scale: tf.scale,
            fitted: true,
            opening: Some(Opening { target: site.target, normal: site.normal, size: site.size }),
            seed: Some(7),
            params: fitted.params,
        };
        done(world.apply(Actor { id: "local", body }, place)).added[0]
    }

    /// The 2.2 m doorway of the block, 1.2 m wide, and the door in it.
    fn doorway_with_door(world: &mut World) -> (Body, SiteContext, u32) {
        let mut body = Body::standing(&mut world.combined(), [36.0, 40.0, 54.0], PERSON).unwrap();
        let mut doorway = vec![block(1.0, PERSON)];
        doorway.extend(square(1.2, 2.2, PERSON));
        sculpt(world, &mut body, &doorway);
        let site = site(world, [32.3, 1.6, 53.0]);
        let id = place_fitted(world, &mut body, &site);
        (body, site, id)
    }

    /// The soil either side of the doorway dug away, from the ground up to over the door, but not the
    /// door: a stroke to its left, one to its right.
    fn beside() -> [Edit; 2] {
        [-1.0, 1.0].map(|side| Edit::carve(Shape::Box { half: [0.3, 1.2, 0.5], round: 0.0 }, [32.0 + side * 0.98, 1.2, 48.9], 0.0, None, PERSON))
    }

    #[test]
    fn a_door_keeps_its_shape_and_place_when_its_doorway_is_widened() {
        let mut world = open();
        let (mut body, before, id) = doorway_with_door(&mut world);
        let door = world.find(id).unwrap().clone();
        assert_eq!(door.params, before.params());
        let said: Vec<Option<String>> = sculpt(&mut world, &mut body, &beside()).into_iter().map(|s| s.said).collect();
        assert!(said.iter().flatten().all(|s| !s.contains("fits")), "{said:?}");
        let now = world.find(id).unwrap().clone();
        assert_eq!((&now.params, now.transform(), now.seed), (&door.params, door.transform(), door.seed), "made once, and it stands on its sill");
        // The gap is a gap: someone tiny looks through beside it.
        let through = body::look(&mut world.combined(), [32.95, 1.0, 50.0], [0.0, 0.0, -1.0], TINY, 1.2).unwrap();
        assert!(through.is_none(), "{through:?}");
        // Saved and opened again, so.
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("fit-params-door.plateau");
        world.save(&path).unwrap();
        let reopened = World::open(WorldSave::load(&path).unwrap(), None, &world.root.clone(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
        assert_eq!(reopened.find(id), Some(&now));
    }

    /// I2: the hole carved through a door is where it was made, whatever is dug beside it.
    #[test]
    fn widening_a_doorway_keeps_the_hole_carved_in_its_door() {
        let mut world = open();
        let (mut body, _, id) = doorway_with_door(&mut world);
        let tf = world.find(id).unwrap().transform();
        let (hole, through) = (tf.local_to_world_point([0.0, 1.0, 0.0]), tf.local_to_world_dir([0.0, 0.0, -1.0]));
        // Whether there is wood within 15 cm either side of the door's face at `at`.
        let wood = |world: &mut World, at: [f32; 3]| {
            let from = [0, 1, 2].map(|a| (at[a] - 0.15 * through[a]) as f64);
            body::look(&mut world.combined(), from, through, TINY, 0.30).unwrap().is_some()
        };
        assert!(wood(&mut world, hole));
        let edit = Edit::carve(Shape::Sphere { radius: 0.09 }, hole, 0.0, None, TINY);
        let carve = Action::Sculpt { edit, hit: edit.center, tool: Tool::Saw, target: SculptTarget::Element(id) };
        done(world.apply_settled(Actor { id: "local", body: &mut body }, carve));
        let side = [0, 1, 2].map(|a| hole[a] + 0.25 * tf.local_to_world_dir([1.0, 0.0, 0.0])[a]);
        assert_eq!((wood(&mut world, hole), wood(&mut world, side)), (false, true));

        sculpt(&mut world, &mut body, &beside());
        let after = world.find(id).unwrap().clone();
        assert_eq!(after.transform(), tf);
        assert!(!wood(&mut world, hole) && wood(&mut world, side), "a hole through the door still, and no other");

        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("fit-params-carved-door.plateau");
        world.save(&path).unwrap();
        let mut reopened = World::open(WorldSave::load(&path).unwrap(), None, &world.root.clone(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
        assert_eq!(reopened.find(id), Some(&after));
        assert!(!wood(&mut reopened, hole) && wood(&mut reopened, side));
    }

    /// Dug free all round, sill and all, it comes down to what is beneath it.
    #[test]
    fn a_door_that_touches_nothing_any_more_falls() {
        let mut world = open();
        let (mut body, _, id) = doorway_with_door(&mut world);
        let was = world.find(id).unwrap().transform();
        // Each stroke takes the frame's edge that is in the wall with it; the last one what it stands on.
        let dig = |half, centre| Edit::carve(Shape::Box { half, round: 0.0 }, centre, 0.0, None, PERSON);
        let all_round = [
            dig([0.4, 1.4, 0.7], [31.03, 1.3, 48.9]),
            dig([0.4, 1.4, 0.7], [32.97, 1.3, 48.9]),
            dig([1.4, 0.3, 0.7], [32.0, 2.46, 48.9]),
            dig([1.4, 0.5, 0.7], [32.0, -0.49, 48.9]),
        ];
        for edit in all_round {
            done(world.apply_settled(Actor { id: "local", body: &mut body }, Action::Sculpt { edit, hit: edit.center, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }));
        }
        let now = world.find(id).unwrap().transform();
        assert!(now.pos[1] < was.pos[1] - 0.3, "{was:?} {now:?}, {:?}", world.graph.out_of(&plateau_engine::graph::Node::Element(id)).collect::<Vec<_>>());
        assert!(world.unborne().is_empty());
    }

    /// A door made for no opening, only scaled to one, does not refuse the stroke that outgrows it either.
    #[test]
    fn an_opening_may_outgrow_a_door_fitted_by_scale_alone() {
        let mut world = open();
        let mut body = Body::standing(&mut world.combined(), [36.0, 40.0, 54.0], PERSON).unwrap();
        let mut tunnel = vec![block(1.0, PERSON)];
        tunnel.extend(round(1.15, 1.1, PERSON));
        sculpt(&mut world, &mut body, &tunnel);
        let s = site(&mut world, [32.0, 1.3, 53.0]);
        let door = door();
        let (tf, _) = fit_transform(&mut world.combined(), &SceneWorld::default(), &s, &door.preview_scene).unwrap().unwrap();
        let place = Action::Place {
            module: DOOR.into(),
            pos: tf.pos,
            yaw: 0.0,
            rot: Some(tf.rot),
            scale: tf.scale,
            fitted: true,
            opening: Some(Opening { target: s.target, normal: s.normal, size: s.size }),
            seed: Some(7),
            params: Vec::new(),
        };
        let id = done(world.apply(Actor { id: "local", body: &mut body }, place)).added[0];
        done(world.apply_settled(Actor { id: "local", body: &mut body }, Action::Sculpt {
            edit: Edit::carve(Shape::Sphere { radius: 0.5 }, [32.0, 2.6, 48.9], 0.0, None, PERSON), hit: [32.0, 2.6, 48.9], tool: Tool::All, target: SculptTarget::Terrain { aimed: None },
        }));
        let now = world.find(id).unwrap();
        assert!(now.params.is_empty() && now.transform() == tf, "it was given nothing, and not moved");
    }
}

#[test]
fn the_guide_gives_the_params_where_the_engine_puts_them() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let guide = std::fs::read_to_string(root.join("make/ELEMENT_GUIDE.md")).unwrap();
    for (index, words) in [
        (site::P_OPENING.to_string(), "1 if there is an opening"),
        (format!("{}, {}", site::P_WIDTH, site::P_HEIGHT), "width and height"),
        (site::P_MIDDLE.to_string(), "middle is above the sill"),
        (site::P_DEPTH.to_string(), "how deep"),
        (site::P_THROUGH.to_string(), "goes on through"),
        (site::P_WALL.to_string(), "least wall"),
        (site::P_ROUND.to_string(), "roundness"),
        (site::P_HEADROOM.to_string(), "headroom"),
        (site::P_WALKABLE.to_string(), "walks in"),
        (format!("{} to {}", site::P_RADII, site::P_SWING - 1), &format!("{} distances", site::SPOKES)),
        (format!("{} to {}", site::P_SWING, site::PARAMS - 1), "room to swing"),
    ] {
        assert!(guide.lines().any(|l| l.starts_with(&format!("| {index} |")) && l.contains(words)), "the guide's row {index} ({words})");
    }
}
