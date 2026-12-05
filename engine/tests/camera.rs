//! The camera kept clear (`body::clear_along`, `body::inside_solid`, `body::way_out`): played by
//! hand 2026-12-05, a rower under the windmill's low arch saw the bridge from inside its stone.

use plateau_engine::{Answer, Borders, Description, Edge, Material, Region, Result, body};

/// Flat ground at y = 0 and a bridge's deck over it, 1 to 1.4 m up, 4 m wide (x from -2 to 2),
/// running along z.
struct UnderADeck;

impl Region for UnderADeck {
    fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
        out.clear();
        for p in points {
            let ground = p[1];
            let deck = (p[0].abs() - 2.0).max((p[1] - 1.2).abs() - 0.2);
            out.push(Answer { distance: ground.min(deck), material: Material::Stone });
        }
        Ok(())
    }

    fn describe(&mut self) -> Result<Description> {
        let edge = Edge { ground: vec![0.0; 65], water: None };
        Ok(Description { name: "under a deck".into(), places: Vec::new(), borders: Borders { north: edge.clone(), east: edge.clone(), south: edge.clone(), west: edge } })
    }
}

#[test]
fn a_camera_grazing_a_deck_keeps_clear_of_it() {
    let mut area = UnderADeck;
    // From 0.85 m up under the deck, back along x and a little up: a ray meets the deck's
    // underside (1 m up) only at a graze; a ball 0.2 m across stops before it comes within 0.2 m.
    let dir = { let (x, y) = (1.0f32, 0.05f32); let l = (x * x + y * y).sqrt(); [x / l, y / l, 0.0] };
    let t = body::clear_along(&mut area, [0.0, 0.85, 0.0], dir, 1.7, 3.4, 0.2).unwrap();
    assert!(t < 1e-3, "the eye 0.15 m under the deck is already within the ball: {t}");
    let t = body::clear_along(&mut area, [0.0, 0.6, 0.0], dir, 1.7, 3.4, 0.2).unwrap();
    let y = 0.6 + dir[1] * t;
    assert!(t > 0.5 && 1.0 - y >= 0.2 - 2e-3, "stopped {t} m along, {:.3} m under the deck", 1.0 - y);
    // Out from under it, nothing in the way: the whole arm.
    let t = body::clear_along(&mut area, [3.0, 1.2, 0.0], [1.0, 0.0, 0.0], 1.7, 3.4, 0.2).unwrap();
    assert_eq!(t, 3.4);
}

#[test]
fn an_eye_in_the_stone_backs_out_of_it() {
    let mut area = UnderADeck;
    // A rider's eye in the deck (1.2 m up): out along +x it is clear 0.2 m past the deck's side.
    let eye = [1.0, 1.2, 0.0];
    assert!(body::inside_solid(&mut area, eye, 1.7).unwrap());
    let t = body::way_out(&mut area, eye, [1.0, 0.0, 0.0], 1.7, 5.0, 0.2).unwrap().expect("out");
    assert!((t - 1.2).abs() < 0.05, "out {t} m along");
    assert!(!body::inside_solid(&mut area, [1.0 + t as f64, 1.2, 0.0], 1.7).unwrap());
    // Not out within the reach given.
    assert_eq!(body::way_out(&mut area, eye, [1.0, 0.0, 0.0], 1.7, 0.5, 0.2).unwrap(), None);
    // Under the deck is not in it.
    assert!(!body::inside_solid(&mut area, [0.0, 0.5, 0.0], 1.7).unwrap());
}
