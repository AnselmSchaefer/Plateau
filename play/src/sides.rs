//! Which sides of a scene's or a scatter's mesh are drawn. The surface material draws only the
//! front of a triangle (`surface`), so a mesh whose back can be seen is given back twins: a blade
//! of grass, a petal, a sail, and the inside of a pot, a bell or a boat's hull. What is closed (a
//! box, an ellipsoid, a plank) is not, nor is a stalk whose open ends are nothing beside its length.

use std::collections::HashMap;

use plateau_engine::{Material, MeshData, Vertex};

/// How wide a part's opening must be beside the part itself for its inside to be drawn: a pot's
/// mouth is as wide as the pot, a stalk's open foot a hundredth of its length.
const OPENING: f32 = 0.25;

/// Which of a mesh's triangles are wound the wrong way round and which need a back twin, and the
/// vertices those twins need.
pub struct Sides {
    /// For each triangle: whether its winding opposes its vertices' normals, and whether it has a
    /// back twin.
    pub triangles: Vec<(bool, bool)>,
    /// For each vertex: which of the back twins' vertices is its, or `u32::MAX`.
    pub back: Vec<u32>,
    pub backs: u32,
    /// For each vertex: whether it is a thin leaf's, which the sun shines through (`surface.wesl`).
    pub leaf: Vec<bool>,
}

impl Sides {
    /// The sides of `m`, all its back twins drawn.
    pub fn of(m: &MeshData) -> Sides {
        Sides::seen(m, |_| true)
    }

    /// The sides of `m`, with back twins only for those triangles with two sides for which `seen`,
    /// given the sum of their vertices' normals, says their back may be seen.
    pub fn seen(m: &MeshData, seen: impl Fn([f32; 3]) -> bool) -> Sides {
        let two_sided = two_sided(m);
        let mut triangles = Vec::with_capacity(two_sided.len());
        let mut back = vec![u32::MAX; m.vertices.len()];
        let mut backs = 0;
        let mut leaf = vec![false; m.vertices.len()];
        for (tri, &open) in m.indices.as_chunks::<3>().0.iter().zip(&two_sided) {
            let [a, b, c] = tri.map(|i| &m.vertices[i as usize]);
            let up = [0, 1, 2].map(|k| a.normal[k] + b.normal[k] + c.normal[k]);
            let twin = open && seen(up);
            triangles.push((dot(across(a, b, c), up) < 0.0, twin));
            if !twin {
                continue;
            }
            for i in tri.map(|i| i as usize) {
                if back[i] == u32::MAX {
                    back[i] = backs;
                    backs += 1;
                }
                leaf[i] = leafy(m.vertices[i].material);
            }
        }
        Sides { triangles, back, backs, leaf }
    }

    /// The vertices that have back twins, in the twins' order.
    pub fn twinned(&self) -> Vec<usize> {
        let mut of = vec![0; self.backs as usize];
        for (i, &b) in self.back.iter().enumerate() {
            if b != u32::MAX {
                of[b as usize] = i;
            }
        }
        of
    }

    /// Adds the indices of the mesh's triangles, its vertices beginning at `front` and their twins
    /// at `behind`, each wound the other way if `mirrored` (placed at a mirroring scale).
    pub fn indices(&self, m: &MeshData, front: u32, behind: u32, mirrored: bool, out: &mut Vec<u32>) {
        for (tri, &(flip, twin)) in m.indices.as_chunks::<3>().0.iter().zip(&self.triangles) {
            let [a, b, c] = if flip ^ mirrored { [tri[0], tri[2], tri[1]] } else { *tri };
            out.extend([front + a, front + b, front + c]);
            if twin {
                out.extend([a, c, b].map(|i| behind + self.back[i as usize]));
            }
        }
    }
}

/// Whether the sun shines through a thin sheet of it: leaves, blades, and petals (made of sand,
/// tinted, as the garden's daisies are); not a sheet of wood or stone.
fn leafy(m: Material) -> bool {
    matches!(m, Material::Grass | Material::Leaf | Material::Moss | Material::Sand)
}

/// For each triangle, whether both its sides can be seen: whether the part it belongs to (the
/// triangles joined to it along edges) has an opening at least `OPENING` as wide as itself. Edges
/// are told by where their ends are, not by which vertices: a box has its own vertices on each face.
fn two_sided(m: &MeshData) -> Vec<bool> {
    let tris = m.indices.as_chunks::<3>().0;
    let mut places: HashMap<[u32; 3], u32> = HashMap::with_capacity(m.vertices.len());
    let place: Vec<u32> = m
        .vertices
        .iter()
        .map(|v| {
            let next = places.len() as u32;
            // Nought and minus nought are one place.
            *places.entry(v.pos.map(|c| (c + 0.0).to_bits())).or_insert(next)
        })
        .collect();
    let mut at = vec![[0.0; 3]; places.len()];
    for (v, &p) in m.vertices.iter().zip(&place) {
        at[p as usize] = v.pos;
    }

    // The first triangle at each edge, and how many there are; triangles that share one are joined.
    let mut edges: HashMap<(u32, u32), (u32, u32)> = HashMap::with_capacity(tris.len() * 2);
    let mut parts: Vec<u32> = (0..tris.len() as u32).collect();
    for (t, tri) in tris.iter().enumerate() {
        let [a, b, c] = tri.map(|i| place[i as usize]);
        // A triangle with no area (a lathe's at its axis) has no sides.
        if a == b || b == c || c == a {
            continue;
        }
        for (a, b) in [(a, b), (b, c), (c, a)] {
            let edge = edges.entry((a.min(b), a.max(b))).or_insert((t as u32, 0));
            edge.1 += 1;
            join(&mut parts, t as u32, edge.0);
        }
    }

    // Each opening: the edges with one triangle only, joined where they meet.
    let mut rims: Vec<u32> = (0..at.len() as u32).collect();
    for (&(a, b), &(_, n)) in &edges {
        if n == 1 {
            join(&mut rims, a, b);
        }
    }
    let mut part_size: HashMap<u32, ([f32; 3], [f32; 3])> = HashMap::new();
    let mut rim_size: HashMap<(u32, u32), ([f32; 3], [f32; 3])> = HashMap::new();
    for (&(a, b), &(t, n)) in &edges {
        let part = root(&mut parts, t);
        for p in [a, b] {
            grow(part_size.entry(part).or_insert(([f32::INFINITY; 3], [f32::NEG_INFINITY; 3])), at[p as usize]);
            if n == 1 {
                let rim = root(&mut rims, p);
                grow(rim_size.entry((part, rim)).or_insert(([f32::INFINITY; 3], [f32::NEG_INFINITY; 3])), at[p as usize]);
            }
        }
    }
    let mut open: HashMap<u32, f32> = HashMap::new();
    for (&(part, _), &size) in &rim_size {
        let widest = open.entry(part).or_insert(0.0);
        *widest = widest.max(extent(size));
    }
    (0..tris.len() as u32)
        .map(|t| {
            let part = root(&mut parts, t);
            open.get(&part).is_some_and(|&o| o >= OPENING * extent(part_size[&part]))
        })
        .collect()
}

fn root(of: &mut [u32], mut i: u32) -> u32 {
    while of[i as usize] != i {
        of[i as usize] = of[of[i as usize] as usize];
        i = of[i as usize];
    }
    i
}

fn join(of: &mut [u32], a: u32, b: u32) {
    let (a, b) = (root(of, a), root(of, b));
    of[a.max(b) as usize] = a.min(b);
}

fn grow((lo, hi): &mut ([f32; 3], [f32; 3]), p: [f32; 3]) {
    for k in 0..3 {
        lo[k] = lo[k].min(p[k]);
        hi[k] = hi[k].max(p[k]);
    }
}

fn extent((lo, hi): ([f32; 3], [f32; 3])) -> f32 {
    [0, 1, 2].iter().map(|&k| (hi[k] - lo[k]).powi(2)).sum::<f32>().sqrt()
}

fn across(a: &Vertex, b: &Vertex, c: &Vertex) -> [f32; 3] {
    let e1 = [0, 1, 2].map(|k| b.pos[k] - a.pos[k]);
    let e2 = [0, 1, 2].map(|k| c.pos[k] - a.pos[k]);
    [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mesh from flat faces, each with its own vertices and its normal as it is wound.
    fn faces(quads: &[[[f32; 3]; 4]], material: Material) -> MeshData {
        let mut m = MeshData { vertices: Vec::new(), indices: Vec::new() };
        for q in quads {
            let base = m.vertices.len() as u32;
            let corner = |pos| Vertex { pos, normal: [0.0; 3], material, tint: [255; 3] };
            let normal = across(&corner(q[0]), &corner(q[1]), &corner(q[2]));
            m.vertices.extend(q.map(|pos| Vertex { normal, ..corner(pos) }));
            m.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
        }
        m
    }

    /// A square tube standing on the ground, `wide` across and `tall`, its walls facing out.
    fn tube(wide: f32, tall: f32) -> Vec<[[f32; 3]; 4]> {
        let w = wide;
        let foot = [[0.0, 0.0], [0.0, w], [w, w], [w, 0.0]];
        (0..4)
            .map(|i| {
                let ([ax, az], [bx, bz]) = (foot[i], foot[(i + 1) % 4]);
                [[ax, 0.0, az], [bx, 0.0, bz], [bx, tall, bz], [ax, tall, az]]
            })
            .collect()
    }

    fn lid(wide: f32, y: f32) -> [[f32; 3]; 4] {
        [[0.0, y, 0.0], [0.0, y, wide], [wide, y, wide], [wide, y, 0.0]]
    }

    fn floor(wide: f32) -> [[f32; 3]; 4] {
        [[0.0, 0.0, 0.0], [wide, 0.0, 0.0], [wide, 0.0, wide], [0.0, 0.0, wide]]
    }

    #[test]
    fn a_closed_box_has_no_back_twins() {
        let mut quads = tube(1.0, 0.1);
        quads.extend([lid(1.0, 0.1), floor(1.0)]);
        let s = Sides::of(&faces(&quads, Material::Wood));
        assert_eq!(s.backs, 0, "every face has its own vertices, and they meet all the same");
        assert!(s.triangles.iter().all(|&(flip, twin)| !flip && !twin));
    }

    #[test]
    fn a_blade_is_seen_from_both_sides_and_lit_through() {
        let blade = [[[0.0, 0.0, 0.0], [0.01, 0.0, 0.0], [0.01, 0.3, 0.0], [0.0, 0.3, 0.0]]];
        let s = Sides::of(&faces(&blade, Material::Grass));
        assert!(s.triangles.iter().all(|&(_, twin)| twin));
        assert!(s.leaf.iter().all(|&l| l));
        // A plank as thin is seen from both sides too, but the sun does not shine through it.
        let s = Sides::of(&faces(&blade, Material::Wood));
        assert!(s.triangles.iter().all(|&(_, twin)| twin));
        assert!(s.leaf.iter().all(|&l| !l));
    }

    #[test]
    fn the_inside_of_a_pot_is_drawn_and_of_a_stalk_is_not() {
        let mut pot = tube(0.2, 0.3);
        pot.push(floor(0.2));
        let s = Sides::of(&faces(&pot, Material::Stone));
        assert!(s.triangles.iter().all(|&(_, twin)| twin), "one looks in at its mouth and sees its far wall");
        let s = Sides::of(&faces(&tube(0.02, 1.5), Material::Grass));
        assert_eq!(s.backs, 0, "open at both ends, and no one sees in");
    }

    #[test]
    fn back_twins_face_the_other_way() {
        let m = faces(&[lid(1.0, 0.0)], Material::Leaf);
        let s = Sides::of(&m);
        let mut idx = Vec::new();
        s.indices(&m, 0, 4, false, &mut idx);
        let of = s.twinned();
        let up = |t: &[u32]| {
            let v = |i: u32| &m.vertices[if i < 4 { i as usize } else { of[i as usize - 4] }];
            across(v(t[0]), v(t[1]), v(t[2]))[1]
        };
        let ups: Vec<f32> = idx.chunks(3).map(up).collect();
        assert_eq!(ups.iter().filter(|&&u| u > 0.0).count(), 2);
        assert_eq!(ups.iter().filter(|&&u| u < 0.0).count(), 2);
        // Placed at a mirroring scale, each the other way about.
        let mut mirrored = Vec::new();
        s.indices(&m, 0, 4, true, &mut mirrored);
        assert!(mirrored.chunks(3).map(up).zip(ups).all(|(a, b)| a * b < 0.0));
    }
}
