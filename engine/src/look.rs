//! Pictures of a made character (`WORLD_PLAN.md`, phase L): its mesh parts turned on their joints
//! as `pose` turns them while it stands, walks, runs, jumps and sits, drawn on the CPU from the
//! side, the front and three-quarters, so whoever makes a character (Claude, a player) sees how it
//! will look and move before playing it. Coloured as `play` colours a character: each vertex its
//! tint (sRGB), lit by one sun and the sky.

use crate::character::{BodySpec, Joint};
use crate::math;
use crate::pose::{self, Build, Motion, Pose};
use crate::math::Exact;

/// One triangle posed: its corners, their normals, and their tints.
#[derive(Clone, Copy, Debug)]
pub struct Tri {
    pub p: [[f32; 3]; 3],
    pub n: [[f32; 3]; 3],
    pub tint: [[u8; 3]; 3],
}

/// A turn and a shift: `x -> r x + t`.
#[derive(Clone, Copy, Debug)]
struct Frame {
    r: [f32; 4],
    t: [f32; 3],
}

fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let u = [q[0], q[1], q[2]];
    let s = q[3];
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let uv = cross(u, v);
    let uuv = cross(u, uv);
    [0, 1, 2].map(|a| v[a] + 2.0 * (s * uv[a] + uuv[a]))
}

impl Frame {
    fn apply(&self, v: [f32; 3]) -> [f32; 3] {
        let r = rotate(self.r, v);
        [r[0] + self.t[0], r[1] + self.t[1], r[2] + self.t[2]]
    }

    /// This frame, then a child's: shifted by `by` in this frame and turned by `r` there.
    fn then(&self, by: [f32; 3], r: [f32; 4]) -> Frame {
        Frame { r: pose::quat_mul(self.r, r), t: self.apply(by) }
    }
}

/// `body`'s triangles as `pose` holds it (feet at y = 0 at rest, facing -z), in metres.
pub fn posed(body: &BodySpec, pose: &Pose) -> Vec<Tri> {
    let root = Frame { r: pose::turn(Joint::Root, pose), t: [0.0, pose.lift * body.height, 0.0] };
    let mut frames: Vec<(Joint, Frame, [f32; 3])> = Vec::new();
    for j in body.rig() {
        let (parent, from) = j.parent.and_then(|p| frames.iter().find(|f| f.0 == p).map(|f| (f.1, f.2))).unwrap_or((root, [0.0; 3]));
        let by = [0, 1, 2].map(|a| j.pivot[a] - from[a]);
        frames.push((j.joint, parent.then(by, pose::turn(j.joint, pose)), j.pivot));
    }
    let mut out = Vec::new();
    for part in &body.parts {
        let (frame, pivot) = frames.iter().find(|f| f.0 == part.joint).map_or((root, [0.0; 3]), |f| (f.1, f.2));
        let m = &part.mesh;
        let at = |i: u32| {
            let v = &m.vertices[i as usize];
            (frame.apply([v.pos[0] - pivot[0], v.pos[1] - pivot[1], v.pos[2] - pivot[2]]), rotate(frame.r, v.normal), v.tint)
        };
        for tri in m.indices.as_chunks::<3>().0 {
            let [a, b, c] = [at(tri[0]), at(tri[1]), at(tri[2])];
            out.push(Tri { p: [a.0, b.0, c.0], n: [a.1, b.1, c.1], tint: [a.2, b.2, c.2] });
        }
    }
    out
}

/// What each column of a character's sheet shows, and how it moves there.
pub fn frames() -> Vec<(&'static str, Motion)> {
    use std::f32::consts::PI;
    let walk = |p: f32| Motion::going(p, 0.0);
    let run = |p: f32| Motion::going(p, 1.0);
    vec![
        ("standing", Motion::default()),
        ("walking, left foot landing", walk(0.0)),
        ("walking, a quarter on", walk(0.5 * PI)),
        ("walking, right foot landing", walk(PI)),
        ("walking, three quarters on", walk(1.5 * PI)),
        ("running, left foot landing", run(0.0)),
        ("running, a quarter on", run(0.5 * PI)),
        ("running, right foot landing", run(PI)),
        ("jumping", Motion { air: 1.0, up: true, ..Motion::default() }),
        ("sitting", Motion { sitting: 1.0, ..Motion::default() }),
    ]
}

/// The views of a sheet's rows: how far the camera is turned about the figure (radians, 0 looking at
/// its left side, the figure facing left), and how far it looks down.
pub const VIEWS: [(&str, f32, f32); 3] = [("from its left side", 0.0, 0.12), ("from the front", -std::f32::consts::FRAC_PI_2, 0.12), ("three-quarters, from in front and its left", -0.7, 0.3)];

fn to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { math::pow((c + 0.055) / 1.055, 2.4) }
}

fn to_srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 { 12.92 * c } else { 1.055 * math::pow(c, 1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u8
}

const SKY: [u8; 3] = [186, 204, 222];
const SEAT: [u8; 3] = [150, 112, 74];

/// A box's faces, centred at `c` with half-sizes `half`, as triangles facing out.
fn cuboid(c: [f32; 3], half: [f32; 3], tint: [u8; 3]) -> Vec<Tri> {
    let mut out = Vec::new();
    for axis in 0..3 {
        for sign in [-1.0f32, 1.0] {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let corner = |a: f32, b: f32| {
                let mut p = c;
                p[axis] += sign * half[axis];
                p[u] += a * half[u];
                p[v] += b * half[v];
                p
            };
            let mut n = [0.0; 3];
            n[axis] = sign;
            let q = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
            out.push(Tri { p: [q[0], q[1], q[2]], n: [n; 3], tint: [tint; 3] });
            out.push(Tri { p: [q[0], q[2], q[3]], n: [n; 3], tint: [tint; 3] });
        }
    }
    out
}
const GROUND: [u8; 3] = [128, 140, 112];

/// One cell of a sheet: `tris` seen as `view` says, in a `w` by `h` square of pixels framing the box
/// `lo`..`hi` (metres) about the figure.
#[allow(clippy::too_many_arguments)]
fn draw(tris: &[Tri], floor_y: f32, yaw: f32, down: f32, lo: [f32; 3], hi: [f32; 3], w: usize, h: usize, pixels: &mut [[u8; 3]], stride: usize, at: (usize, usize)) {
    // The camera's right, up and toward-it axes: turned `yaw` about the figure (0 on its left side,
    // looking along +x), then raised to look `down`.
    let (sy, cy) = (math::sin(yaw), math::cos(yaw));
    let (sd, cd) = (math::sin(down), math::cos(down));
    let right = [sy, 0.0, cy];
    let toward = [-cy, 0.0, sy];
    let up = [-toward[0] * sd, cd, -toward[2] * sd];
    let near = [toward[0] * cd, sd, toward[2] * cd];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let view = |p: [f32; 3]| [dot(p, right), dot(p, up), dot(p, near)];
    // The frame: every corner of the box as seen, fitted into the cell with a margin.
    let (mut vlo, mut vhi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for k in 0..8 {
        let c = [if k & 1 == 0 { lo[0] } else { hi[0] }, if k & 2 == 0 { lo[1] } else { hi[1] }, if k & 4 == 0 { lo[2] } else { hi[2] }];
        let v = view(c);
        for a in 0..2 {
            vlo[a] = vlo[a].least(v[a]);
            vhi[a] = vhi[a].most(v[a]);
        }
    }
    let scale = (0.9 * w as f32 / (vhi[0] - vlo[0]).most(1e-6)).least(0.9 * h as f32 / (vhi[1] - vlo[1]).most(1e-6));
    let mid = [0.5 * (vlo[0] + vhi[0]), 0.5 * (vlo[1] + vhi[1])];
    let to_px = |v: [f32; 3]| [0.5 * w as f32 + (v[0] - mid[0]) * scale, 0.5 * h as f32 - (v[1] - mid[1]) * scale, v[2]];
    let mut depth = vec![f32::NEG_INFINITY; w * h];
    for y in 0..h {
        for x in 0..w {
            pixels[(at.1 + y) * stride + at.0 + x] = SKY;
        }
    }
    // The ground (y = 0) under the figure, drawn as the figure is.
    let (gx, gz) = (0.6 * (hi[0] - lo[0]).most(hi[1] - lo[1]), 0.6 * (hi[2] - lo[2]).most(hi[1] - lo[1]));
    let (mx, mz) = (0.5 * (lo[0] + hi[0]), 0.5 * (lo[2] + hi[2]));
    let corner = |a: f32, b: f32| [mx + a * gx, floor_y, mz + b * gz];
    let floor = [[corner(-1.0, -1.0), corner(1.0, 1.0), corner(1.0, -1.0)], [corner(-1.0, -1.0), corner(-1.0, 1.0), corner(1.0, 1.0)]];
    let mut ground: Vec<Tri> = floor.iter().map(|p| Tri { p: *p, n: [[0.0, 1.0, 0.0]; 3], tint: [GROUND; 3] }).collect();
    if floor_y < 0.0 {
        // A seat under the one sitting: its top where the body's feet are while seated (y = 0).
        let half = [0.22 * (hi[1] - lo[1]), 0.0, 0.16 * (hi[1] - lo[1])];
        ground.extend(cuboid([0.0, 0.5 * floor_y, 0.0], [half[0], -0.5 * floor_y, half[2]], SEAT));
    }
    let sun = {
        let s = [0.45f32, 0.75, -0.5];
        let l = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
        s.map(|c| c / l)
    };
    for t in ground.iter().chain(tris) {
        let v = t.p.map(|p| to_px(view(p)));
        let area = (v[1][0] - v[0][0]) * (v[2][1] - v[0][1]) - (v[2][0] - v[0][0]) * (v[1][1] - v[0][1]);
        if area.abs() < 1e-9 {
            continue;
        }
        let x0 = v.iter().map(|p| p[0]).fold(f32::INFINITY, f32::least).floor().most(0.0) as usize;
        let x1 = (v.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::most).ceil() as usize).min(w.saturating_sub(1));
        let y0 = v.iter().map(|p| p[1]).fold(f32::INFINITY, f32::least).floor().most(0.0) as usize;
        let y1 = (v.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::most).ceil() as usize).min(h.saturating_sub(1));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((v[1][0] - px) * (v[2][1] - py) - (v[2][0] - px) * (v[1][1] - py)) / area;
                let w1 = ((v[2][0] - px) * (v[0][1] - py) - (v[0][0] - px) * (v[2][1] - py)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * v[0][2] + w1 * v[1][2] + w2 * v[2][2];
                let k = y * w + x;
                if z <= depth[k] {
                    continue;
                }
                depth[k] = z;
                let bary = [w0, w1, w2];
                let mut n = [0.0f32; 3];
                let mut c = [0.0f32; 3];
                for (i, w) in bary.iter().enumerate() {
                    for a in 0..3 {
                        n[a] += w * t.n[i][a];
                        c[a] += w * to_linear(t.tint[i][a]);
                    }
                }
                let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().most(1e-6);
                let lit = ((n[0] * sun[0] + n[1] * sun[1] + n[2] * sun[2]) / l).most(0.0);
                let sky = 0.5 + 0.5 * n[1] / l;
                let shade = 0.25 + 0.2 * sky + 0.75 * lit;
                pixels[(at.1 + y) * stride + at.0 + x] = c.map(|c| to_srgb(c * shade));
            }
        }
    }
}

/// A character's sheet: a row for each of `VIEWS`, a column for each of `frames`, each cell
/// `cell` pixels square; its pixels (sRGB, row by row from the top), width and height.
pub fn sheet(body: &BodySpec, cell: usize) -> (Vec<[u8; 3]>, usize, usize) {
    let build = Build::of(body);
    let frames = frames();
    let posed_all: Vec<Vec<Tri>> = frames.iter().map(|(_, m)| posed(body, &pose::pose(&build, m))).collect();
    // One box for every frame, so the figure keeps its size from cell to cell.
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for t in posed_all.iter().flatten() {
        for p in t.p {
            for a in 0..3 {
                lo[a] = lo[a].least(p[a]);
                hi[a] = hi[a].most(p[a]);
            }
        }
    }
    // Seated, the body's feet are on the seat: the floor is a seat's height below them.
    let seat = 0.26 * body.height;
    lo[1] = lo[1].least(-seat);
    let (w, h) = (cell * frames.len(), cell * VIEWS.len());
    let mut pixels = vec![SKY; w * h];
    for (row, &(_, yaw, down)) in VIEWS.iter().enumerate() {
        for (col, tris) in posed_all.iter().enumerate() {
            let floor = if frames[col].1.sitting > 0.5 { -seat } else { 0.0 };
            draw(tris, floor, yaw, down, lo, hi, cell, cell, &mut pixels, w, (col * cell, row * cell));
        }
    }
    // Thin lines between the cells.
    for y in 0..h {
        for x in 0..w {
            if x % cell == 0 || y % cell == 0 {
                pixels[y * w + x] = [90, 96, 104];
            }
        }
    }
    (pixels, w, h)
}

/// What `sheet` shows, in words: for whoever reads the picture.
pub fn sheet_caption() -> String {
    let cols: Vec<&str> = frames().iter().map(|f| f.0).collect();
    let rows: Vec<&str> = VIEWS.iter().map(|v| v.0).collect();
    format!("columns, left to right: {}; rows, top to bottom: {}. The figure faces -z (left in the top row).", cols.join(", "), rows.join(", "))
}
