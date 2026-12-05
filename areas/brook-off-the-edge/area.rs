//! A brook off the edge (WORLD_PLAN.md, phase T): made wrong on purpose. The landscape's ground,
//! with a spring in the middle of the tile and a brook from it that runs east off the tile, where
//! the landscape has no river: the tile beside it will not carry it on. `laws::meets_the_landscape`
//! refuses it, and a world in world mode with it is not opened (`engine/tests/landscape.rs`).
//! A brook a tile adds must end inside it, or follow a course of the landscape.

use plateau_sdk::*;

struct Brook {
    land: Option<Land>,
    keep: f32,
    channel: Channel,
}

impl Brook {
    fn height(&self, x: f32, z: f32) -> f32 {
        self.land.as_ref().map_or(0.0, |l| l.height(x, z))
    }
}

impl Area for Brook {
    fn new(_seed: u64) -> Brook {
        let land = land();
        let keep = land.as_ref().map_or(1.0, |l| 1.0 / (1.0 + l.steepest() * l.steepest()).sqrt());
        let height = |x: f32, z: f32| land.as_ref().map_or(0.0, |l| l.height(x, z));
        // From the spring at the middle, east and out of the tile, half a metre below the ground.
        let mut course: Vec<Point> = (0..6)
            .map(|i| {
                let x = 32.0 + 8.0 * i as f32;
                let z = 32.0 + 2.0 * sin(i as f32);
                point(x, height(x, z) - 0.5, z)
            })
            .collect();
        for i in 1..course.len() {
            course[i].y = min(course[i].y, course[i - 1].y);
        }
        Brook { land, keep, channel: Channel::along(2.0, 0.6, 2.0, course) }
    }

    fn describe(&self) -> Description {
        Description { name: "A brook off the edge".into(), places: Vec::new(), borders: Borders::of_ground(|x, z| self.height(x, z)) }
    }

    fn sample(&self, p: Point, _view: &View) -> Answer {
        let surface = self.height(p.x, p.z);
        let coat = self.land.as_ref().map_or(Material::Grass, |l| l.cover(p.x, p.z));
        let ground = Answer::new((p.y - surface) * self.keep, strata(surface - p.y, &[(coat, 0.08), (Material::Soil, 0.7), (Material::Stone, 0.0)]));
        let (open, water, sand) = self.channel.at(p);
        ground.smooth_cut(open, land::CHANNEL_BLEND).or(Answer::new(sand, Material::Sand)).or(Answer::new(water, Material::Water))
    }
}

area!(Brook);
