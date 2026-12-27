//! What a cut leaves: each part with the piece it is on, whole, and together no heavier than what was
//! cut (docs/HAND_FINDINGS.md, G12).
use std::path::Path;

use plateau_engine::{Limits, Region, Scene};
use plateau_engine::compose::ElementCatalog;
use plateau_engine::cut::{ClipPlane, ObjectPhysics, clip_scene};

fn scene_of(module: &str) -> Scene {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut catalog = ElementCatalog::new(root.to_path_buf(), Limits::default());
    catalog.get_or_load(&format!("elements/modules/{module}.wasm")).unwrap().compiled.instantiate(1).unwrap().scene().unwrap()
}

/// The bench, sawn level with the top of its seat as the tester sawed it: the back is the one piece, the
/// seat and legs the other, and nothing flat of the seat is with the back.
#[test]
fn a_bench_sawn_level_with_its_seat_leaves_the_seat_with_its_legs() {
    let bench = scene_of("bench");
    let whole = ObjectPhysics::compute(&bench, 1.0).world_mass_kg;
    let seat = 0.46;
    let up = ClipPlane::new([0.0, 1.0, 0.0], seat);
    let (back, legs) = (clip_scene(&bench, &[up]), clip_scene(&bench, &[up.flipped()]));
    let flat = |s: &Scene| -> usize {
        let at = |m: &plateau_engine::MeshData, i: u32| m.vertices[i as usize].pos[1];
        s.meshes.iter().map(|m| m.indices.as_chunks::<3>().0.iter().filter(|t| t.iter().all(|&i| (at(m, i) - seat).abs() < 1e-5)).count()).sum()
    };
    let kg = |s: &Scene| ObjectPhysics::compute(s, 1.0).world_mass_kg;
    assert!((kg(&back) + kg(&legs) - whole).abs() < 0.01 * whole, "{} kg and {} kg of {whole} kg", kg(&back), kg(&legs));
    // What of the back's lies in the plane is where its own posts and boards were cut.
    let posts: f32 = back.meshes.iter().flat_map(|m| m.indices.as_chunks::<3>().0.iter().map(move |t| t.map(|i| m.vertices[i as usize].pos))).filter(|t| t.iter().all(|p| (p[1] - seat).abs() < 1e-5)).map(|[a, b, c]| 0.5 * ((b[0] - a[0]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[0] - a[0])).abs()).sum();
    assert!(posts < 0.06, "{posts} m² of the back lie in the plane, {} faces", flat(&back));
}

/// Every element, cut level with its own faces and between them: its pieces weigh together what it did.
#[test]
fn the_pieces_of_any_cut_weigh_what_the_whole_did() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut names: Vec<String> = std::fs::read_dir(root.join("elements")).unwrap().map(|d| d.unwrap()).filter(|d| d.path().join("element.rs").exists()).map(|d| d.file_name().into_string().unwrap()).collect();
    names.sort();
    let mut wrong = Vec::new();
    for name in names {
        let scene = scene_of(&name);
        let kg = |s: &Scene| ObjectPhysics::compute(s, 1.0).world_mass_kg;
        if !scene.instances.iter().any(|i| i.solid) {
            continue;
        }
        let whole = kg(&scene);
        for axis in 0..3 {
            // The coordinates most of its corners share, where its instances are not turned.
            let mut at: std::collections::BTreeMap<i64, (usize, f32)> = Default::default();
            for i in scene.instances.iter().filter(|i| i.solid && i.rot == [0.0, 0.0, 0.0, 1.0]) {
                for v in &scene.meshes[i.mesh as usize].vertices {
                    let c = v.pos[axis] * i.scale[axis] + i.pos[axis];
                    at.entry((c * 1e5).round() as i64).or_insert((0, c)).0 += 1;
                }
            }
            let mut at: Vec<(usize, f32)> = at.into_values().collect();
            at.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
            at.truncate(8);
            for k in 0..at.len() {
                let mut normal = [0.0; 3];
                normal[axis] = 1.0;
                for c in [at[k].1, 0.5 * (at[k].1 + at[(k + 1) % at.len()].1)] {
                    let plane = ClipPlane::new(normal, c);
                    let two = [plane, plane.flipped()].map(|p| clip_scene(&scene, &[p]));
                    let [a, b] = [&two[0], &two[1]].map(kg);
                    if (a + b - whole).abs() > 0.01 * whole + 0.002 {
                        wrong.push(format!("{name} cut across {} at {c}: {a} + {b} kg, not {whole}", ["x", "y", "z"][axis]));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} cuts:\n{}", wrong.len(), wrong.join("\n"));
}
