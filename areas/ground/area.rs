//! Open ground (WORLD_PLAN.md, phase S): what a new area is before anything is made on it, made by
//! the engine from data, not by an agent each time. Gently rolling, a few metres of relief, grass
//! over soil over stone, grass and daisies scattered on it, and nothing else: lakes, rivers and
//! hills are features placed on it (`elements/lake`, `elements/river`, `elements/hill`), and the
//! players' edits go over both.
//!
//! The ground is made from where it lies in the world (`tile()`: its corner at x = 64 gx,
//! z = 64 gz) and the world's seed, not from where it lies in its own square: two tiles of it side
//! by side with one seed are one ground, and meet at every edge without being told each other's.
//!
//! In a world with a landscape (`land()`, WORLD_PLAN.md phase T) it is the landscape's ground: its
//! large shape the landscape's, with the smaller swell and the roughness on it; its coat as the
//! landscape covers it (sand by the sea and its lakes, stone where steep or high, moss below that,
//! grass); the landscape's rivers carved through it, water in them; the sea where it lies lower
//! than the sea, and the landscape's lakes where it lies lower than them; and its paths and roads
//! on it, the ground brought to each across its width and back to its own over its shoulder,
//! worn earth on a path, stone on a road; and where a road crosses a river, a stone bridge over it,
//! the river's banks running under it.
//! Wilderness is made of it: every tile of a world no one has made.

use plateau_sdk::*;

struct Ground {
    seed: u32,
    /// Where its corner is in the world.
    west: f32,
    north: f32,
    /// The landscape it lies in, if any, and what a distance from its height is multiplied by to
    /// stay never too long (its steepest, and the swell's and roughness's on it).
    land: Option<Land>,
    keep: f32,
}

impl Area for Ground {
    fn new(seed: u64) -> Ground {
        let [gx, gz] = tile();
        let land = land();
        // The swell's and roughness's slopes add up to about one where they line up, as the
        // garden's lawn's do: the distance made shorter to stay never too long.
        // On a landscape with ways, they can make it steeper still over their shoulders.
        let keep = match &land {
            Some(l) => {
                let s = l.steepest() + 1.0 + l.ways_steep();
                1.0 / (1.0 + s * s).sqrt()
            }
            None => 0.7,
        };
        Ground { seed: (seed ^ (seed >> 32)) as u32, west: WIDTH * gx as f32, north: WIDTH * gz as f32, land, keep }
    }

    fn describe(&self) -> Description {
        Description { name: "Open ground".into(), places: Vec::new(), borders: Borders::of_ground(|x, z| self.height(x, z)) }
    }

    fn sample(&self, p: Point, view: &View) -> Answer {
        let (x, z) = (p.x + self.west, p.z + self.north);
        let surface = self.height(p.x, p.z) + detail(point(x, 0.0, z), view, 1.5, 0.04, self.seed ^ 0x9e37);
        // The paths and roads: the ground brought to them, roughness and all.
        let surface = match &self.land {
            Some(land) => land.ways_at(p.x, p.z, surface).height,
            None => surface,
        };
        let depth = surface - p.y;
        let Some(land) = &self.land else {
            let material = strata(depth, &[(Material::Grass, 0.08), (Material::Soil, 0.7), (Material::Stone, 0.0)]);
            return Answer::new((p.y - surface) * self.keep, material);
        };
        // The landscape's rivers: their channels carved out of it, then their sand and water in
        // them. Its strata are as deep as under the surface as carved, so a river's banks keep the
        // coat the ground has about them: a bank is not cut bare.
        let rivers = land.rivers_at(p);
        let carved = smooth_cut((p.y - surface) * self.keep, rivers.open, land::CHANNEL_BLEND);
        let depth = min(depth, -carved / self.keep);
        let material = match land.cover(p.x, p.z) {
            Material::Stone => Material::Stone,
            Material::Sand => strata(depth, &[(Material::Sand, 0.6), (Material::Soil, 0.7), (Material::Stone, 0.0)]),
            coat => strata(depth, &[(coat, 0.08), (Material::Soil, 0.7), (Material::Stone, 0.0)]),
        };
        let mut ground = Answer::new(carved, material);
        ground = ground.or(Answer::new(rivers.sand, Material::Sand)).or(Answer::new(rivers.water, Material::Water));
        // The sea, where the ground is lower than it; a lake of the landscape, where the ground is
        // lower than it in its region.
        let sea = max(p.y - land.sea, -ground.distance);
        let lake = land.lakes_at(p, ground.distance);
        // Where a road crosses a river: its bridge, over the water.
        ground.or(Answer::new(min(sea, lake), Material::Water)).or(Answer::new(land.bridges_at(p), Material::Stone))
    }

    /// To the tiny, tufts of blades a forest about them; to the tiny and a person, daisies.
    fn scatter(&self) -> Vec<Scatter> {
        vec![
            Scatter::of(blades(self.seed), 300.0, &[Material::Grass], 0.005, 0.12).lean(0.3, 0.35).sway(0.15),
            Scatter::of(daisy(), 1.2, &[Material::Grass], 0.005, 4.0).lean(0.2, 0.25).upright(0.8).sway(0.1),
        ]
    }
}

area!(Ground);

impl Ground {
    /// The ground's height at `(x, z)` of its own square, without its roughness: three sizes of
    /// swell, from about fifty metres across to six, a few metres from lowest to highest; on a
    /// landscape, the landscape's height there and the two smaller sizes of swell, half as tall,
    /// calmed on a lake's bed and shore (`Land::lake_calm`).
    fn height(&self, x: f32, z: f32) -> f32 {
        let w = point(x + self.west, 0.0, z + self.north);
        match &self.land {
            Some(land) => land.height(x, z) + land.lake_calm(x, z) * (0.45 * noise(w / 17.0, self.seed ^ 0x51) + 0.125 * noise(w / 6.0, self.seed ^ 0xa3)),
            None => 2.4 * noise(w / 48.0, self.seed) + 0.9 * noise(w / 17.0, self.seed ^ 0x51) + 0.25 * noise(w / 6.0, self.seed ^ 0xa3),
        }
    }
}

/// A tuft of three blades of grass, two to four centimetres: a forest to the tiny (scattered).
fn blades(seed: u32) -> MeshData {
    let mut s = Seeds::of(seed as u64, 0x8b);
    let mut m = MeshBuilder::new();
    for i in 0..3 {
        let a = i as f32 * TAU / 3.0 + s.next(-0.5, 0.5);
        let (c, sn) = (cos(a), sin(a));
        let h = s.next(0.02, 0.04);
        let bend = s.next(0.003, 0.012);
        let (bx, bz) = (c * 0.004, sn * 0.004);
        let n = point(-sn, 0.25, c);
        let shade = s.next(0.0, 1.0);
        m.tint((190.0 + 40.0 * shade) as u8, 245, (180.0 + 30.0 * shade) as u8);
        m.ribbon(
            &[
                (point(bx, -0.004, bz), 0.002, n),
                (point(bx + c * bend * 0.4, h * 0.55, bz + sn * bend * 0.4), 0.0016, n),
                (point(bx + c * bend, h, bz + sn * bend), 0.0003, n),
            ],
            Material::Grass,
        );
    }
    m.build()
}

/// A daisy, seven centimetres: a stem, a golden heart, eight white petals.
fn daisy() -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(210, 240, 190);
    m.sweep_tube(&[(point(0.0, -0.01, 0.0), 0.0025), (point(0.004, 0.035, 0.002), 0.002), (point(0.008, 0.068, 0.004), 0.0015)], 4, false, Material::Grass);
    let head = point(0.008, 0.07, 0.004);
    m.tint(250, 205, 70);
    m.ellipsoid(head, point(0.0045, 0.003, 0.0045), 6, 3, Material::Sand);
    m.tint(255, 255, 250);
    for i in 0..8 {
        let a = i as f32 * TAU / 8.0;
        let (c, sn) = (cos(a), sin(a));
        let n = point(-c * 0.15, 1.0, -sn * 0.15);
        m.ribbon(&[(head + point(c * 0.003, 0.0, sn * 0.003), 0.0018, n), (head + point(c * 0.011, 0.001, sn * 0.011), 0.0022, n), (head + point(c * 0.016, -0.001, sn * 0.016), 0.0006, n)], Material::Sand);
    }
    m.build()
}
