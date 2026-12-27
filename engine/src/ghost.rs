//! A design as it would look, before anything of it is there: its strokes alone, without the ground
//! they go into. What they put down, less what they dig out of that again; and the open space they
//! leave in the ground, which is what one is asked about when one is asked about a house in a hill.
//!
//! It is of the design alone, turned as it is to lie and about its origin, so it is made once and shown
//! wherever one points. It is not what the engine will build: the ground is not in it, and what is
//! fitted to an opening is measured only once there is one (`blueprint::estimate`).

use wasmtime::Result;

use crate::blueprint::{Designs, Site, Work};
use crate::chunk::{self, CELLS, Key, Making, Mesh};
use crate::compose::{PlacementTransform, euler_quat};
use crate::edit::{Edit, Op};
use crate::math::Exact;
use crate::{Answer, DRY, Description, Material, Region, SIZES};

/// The most chunks either of its two surfaces is made of.
const MOST_CHUNKS: usize = 600;
/// How far off anything is where no stroke says otherwise, in metres.
const FAR: f32 = 100.0;

/// A design seen, in metres about its origin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ghost {
    /// What is put down.
    pub put: Mesh,
    /// The open space that is dug.
    pub dug: Mesh,
    /// What is set down where the design says.
    pub set: Vec<Stood>,
}

/// An element set down.
#[derive(Clone, Debug, PartialEq)]
pub struct Stood {
    /// Which step of the design it is.
    pub step: usize,
    pub module: String,
    pub sha256: String,
    pub at: PlacementTransform,
    pub params: Vec<f32>,
}

/// Nothing but strokes, in the open air or in solid ground.
struct Strokes<'a> {
    of: &'a [Edit],
    ground: bool,
}

impl Region for Strokes<'_> {
    fn sample(&mut self, points: &[[f32; 3]], _: f32, out: &mut Vec<Answer>) -> Result<()> {
        let start = Answer { distance: if self.ground { -FAR } else { FAR }, material: Material::Soil, water: DRY };
        out.clear();
        out.extend(points.iter().map(|&p| self.of.iter().fold(start, |a, e| e.apply(p, a))));
        Ok(())
    }

    fn describe(&mut self) -> Result<Description> {
        wasmtime::bail!("a design is no area")
    }
}

/// The surface of `of`, about the box from `lo` to `hi`.
fn surface(of: &mut Strokes<'_>, lo: [f32; 3], hi: [f32; 3], size: f32) -> Result<Mesh> {
    // The cells a person is drawn in near by, or as fine as so many chunks allow.
    let mut level = (-12..).find(|&l| 2f32.powi(l) * std::f32::consts::SQRT_2 > size / 25.0).unwrap_or_default();
    let within = |level: i32| {
        let side = 2f32.powi(level) * CELLS as f32;
        (lo.map(|c| (c / side).floor() as i32), hi.map(|c| (c / side).floor() as i32))
    };
    let count = |level: i32| {
        let (a, b) = within(level);
        (0..3).map(|k| (b[k] - a[k] + 1) as usize).product::<usize>()
    };
    while count(level) > MOST_CHUNKS {
        level += 1;
    }
    let (a, b) = within(level);
    let making = Making { coarse: false, skirts: false, shading: false, finer: false, ..Making::default() };
    let mut out = Mesh::default();
    for x in a[0]..=b[0] {
        for y in a[1]..=b[1] {
            for z in a[2]..=b[2] {
                let key = Key::new(level, [x, y, z]);
                let made = chunk::make_with(of, key, making)?;
                if let Some(mesh) = &made.mesh {
                    out.append_at(mesh, key.origin().map(|c| c as f32));
                }
            }
        }
    }
    Ok(out)
}

/// The design `sha256`, turned so many quarters, seen by whoever builds it.
pub fn of(designs: &Designs, sha256: &str, turn: u8) -> std::result::Result<Ghost, String> {
    let size = designs.get(sha256).map_or(SIZES[1].1, |d| d.builder as f32 / 1000.0);
    let site = Site { origin: [0; 3], turn };
    let steps = designs.at(sha256, site)?;
    let edits: Vec<Edit> = steps.iter().filter_map(|(_, e)| *e).collect();
    let mut out = Ghost::default();
    let about = |op: Op| {
        let boxes = edits.iter().filter(|e| e.op == op).map(Edit::influence_bounds);
        boxes.reduce(|(alo, ahi), (blo, bhi)| ([0, 1, 2].map(|k| alo[k].least(blo[k])), [0, 1, 2].map(|k| ahi[k].most(bhi[k]))))
    };
    for (op, mesh) in [(Op::Add, &mut out.put), (Op::Carve, &mut out.dug)] {
        if let Some((lo, hi)) = about(op) {
            *mesh = surface(&mut Strokes { of: &edits, ground: op == Op::Carve }, lo, hi, size).map_err(|e| format!("{e:#}"))?;
        }
    }
    for (i, (work, _)) in steps.iter().enumerate() {
        if let Work::Place { module, sha256, at, turn, rot, scale, params, .. } = work {
            let at = PlacementTransform::with_rot(at.map(|c| c as f32 / 1000.0), rot.unwrap_or_else(|| euler_quat(turn.rem_euclid(360.0).to_radians(), 0.0, 0.0)), *scale);
            out.set.push(Stood { step: i, module: module.clone(), sha256: sha256.clone(), at, params: params.clone() });
        }
    }
    Ok(out)
}
