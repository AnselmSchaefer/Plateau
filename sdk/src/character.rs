//! Player-made characters (`WORLD_PLAN.md`, phase L): a sandboxed `.wasm` module
//! (`plateau:character@0.3.0`) declaring its body, bounded capabilities, and abilities as data.

pub use crate::character_bindings::plateau::character::types::{
    Ability, Ball, BodySpec, Capabilities, Hand, Joint as CharacterJoint, Material as CharacterMaterial, MeshData as CharacterMeshData,
    Part as CharacterPart, Point as CharacterPoint, Shape, Verb, Vertex as CharacterVertex,
};

/// A player-made character: made once on load with its seed (and optional `character_params()`),
/// returning bounded data the engine checks and runs physics with.
pub trait Character: 'static {
    fn new(seed: u64) -> Self;
    /// Physical body (name, height, mass, eye height fraction, collision shape, visual mesh).
    fn body(&self) -> BodySpec;
    /// Bounded movement, carry strength, reach, and grip capabilities.
    fn capabilities(&self) -> Capabilities;
    /// Named abilities built from the engine's verbs (optional, default empty).
    fn abilities(&self) -> Vec<Ability> {
        Vec::new()
    }
    /// Its hands (ISLAND_PLAN.md, I5): where it holds what has a grip, to work with it. None by
    /// default: it carries things, and works with none.
    fn hands(&self) -> Vec<Hand> {
        Vec::new()
    }
}

impl Hand {
    /// The hand `id` on arm `limb`, its palm at `at` as the arm hangs: a handle in it runs `along`
    /// out of its thumb side, its knuckles look `front`. It closes about a handle up to `opening`
    /// metres thick and holds up to `lifts` kg.
    pub fn new(id: u16, limb: u32, at: [f32; 3], along: [f32; 3], front: [f32; 3], opening: f32, lifts: f32) -> Hand {
        let p = |v: [f32; 3]| CharacterPoint { x: v[0], y: v[1], z: v[2] };
        Hand { id, limb, at: p(at), along: p(along), front: p(front), opening, lifts }
    }
}

/// Pure-data customisation parameters passed to a character (`plateau:character/host@0.3.0`).
pub fn character_params() -> Vec<f32> {
    #[cfg(target_arch = "wasm32")]
    {
        crate::character_bindings::plateau::character::host::params()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::native::PARAMS.with(|p| p.borrow().clone())
    }
}

/// Converts a `MeshBuilder`-produced `crate::MeshData` into `plateau:character`'s `MeshData`
/// as a single `root` part: a static character that turns with the whole body only.
pub fn to_character_mesh(m: crate::MeshData) -> CharacterMeshData {
    to_character_parts(Vec::from([(CharacterJoint::Root, [0.0; 3], m)]))
}

/// Converts `(joint, pivot, mesh)` parts into `plateau:character`'s `MeshData`. Each part hangs
/// from `joint` at `pivot` (character-local metres, feet at y = 0); its vertices stay in
/// character-local coordinates and the renderer rotates them about the pivot.
pub fn to_character_parts(parts: Vec<(CharacterJoint, [f32; 3], crate::MeshData)>) -> CharacterMeshData {
    let mat = |k: crate::Material| match k {
        crate::Material::Soil => CharacterMaterial::Soil,
        crate::Material::Grass => CharacterMaterial::Grass,
        crate::Material::Sand => CharacterMaterial::Sand,
        crate::Material::Mud => CharacterMaterial::Mud,
        crate::Material::Stone => CharacterMaterial::Stone,
        crate::Material::Wood => CharacterMaterial::Wood,
        crate::Material::Leaf => CharacterMaterial::Leaf,
        crate::Material::Moss => CharacterMaterial::Moss,
        crate::Material::Water => CharacterMaterial::Water,
        // A character has no cloud of its own: drawn as water is, pale and soft.
        crate::Material::Cloud | crate::Material::Mist => CharacterMaterial::Water,
    };
    let vertex = |v: crate::Vertex| CharacterVertex {
        pos: CharacterPoint { x: v.pos.x, y: v.pos.y, z: v.pos.z },
        normal: CharacterPoint { x: v.normal.x, y: v.normal.y, z: v.normal.z },
        material: mat(v.material),
        tint_r: v.tint_r,
        tint_g: v.tint_g,
        tint_b: v.tint_b,
    };
    CharacterMeshData {
        parts: parts
            .into_iter()
            .map(|(joint, pivot, m)| CharacterPart {
                joint,
                pivot: CharacterPoint { x: pivot[0], y: pivot[1], z: pivot[2] },
                vertices: m.vertices.into_iter().map(vertex).collect(),
                indices: m.indices,
            })
            .collect(),
    }
}

/// Builds an articulated character mesh part by part, so its legs and arms move like the built-in
/// figure's: `part(joint, pivot)` closes the part being built and starts a new one hanging from
/// `joint` at `pivot` (character-local metres, feet at y = 0). Every primitive added after goes
/// into that part, still in character-local coordinates. All `MeshBuilder` calls work unchanged
/// through `Deref`. Finish with `to_character_parts(pb.finish())` or use `pb.build()`.
pub struct PartsBuilder {
    parts: Vec<(CharacterJoint, [f32; 3], crate::MeshData)>,
    mb: crate::MeshBuilder,
    joint: CharacterJoint,
    pivot: [f32; 3],
}

impl PartsBuilder {
    pub fn new() -> Self {
        Self { parts: Vec::new(), mb: crate::MeshBuilder::new(), joint: CharacterJoint::Root, pivot: [0.0; 3] }
    }

    /// Closes the current part (if it has any geometry) and starts a new one hanging from `joint`
    /// at `pivot`. The tint stays as it was set, as it does within a part.
    pub fn part(&mut self, joint: CharacterJoint, pivot: [f32; 3]) -> &mut Self {
        let mesh = self.mb.take();
        let closed = (std::mem::replace(&mut self.joint, joint), std::mem::replace(&mut self.pivot, pivot));
        if !mesh.vertices.is_empty() {
            self.parts.push((closed.0, closed.1, mesh));
        }
        self
    }

    /// The finished parts: `(joint, pivot, mesh)` each.
    pub fn finish(mut self) -> Vec<(CharacterJoint, [f32; 3], crate::MeshData)> {
        let mesh = self.mb.take();
        if !mesh.vertices.is_empty() {
            self.parts.push((self.joint, self.pivot, mesh));
        }
        self.parts
    }

    /// The finished `plateau:character` mesh.
    pub fn build(self) -> CharacterMeshData {
        to_character_parts(self.finish())
    }
}

impl Default for PartsBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl std::ops::Deref for PartsBuilder {
    type Target = crate::MeshBuilder;
    fn deref(&self) -> &Self::Target {
        &self.mb
    }
}

impl std::ops::DerefMut for PartsBuilder {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.mb
    }
}

/// Exports a type implementing `Character` as a standalone sandboxed `plateau:character@0.3.0`
/// `.wasm` module (`character!(NimbleTiny);`).
#[macro_export]
macro_rules! character {
    ($ty:ty) => {
        #[cfg(target_arch = "wasm32")]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn cabi_realloc(old: *mut u8, old_len: usize, align: usize, new_len: usize) -> *mut u8 {
            unsafe { $crate::rt::realloc(old, old_len, align, new_len) }
        }

        #[cfg(target_arch = "wasm32")]
        const _: () = {
            thread_local!(static CHAR: ::std::cell::RefCell<Option<$ty>> = const { ::std::cell::RefCell::new(None) });

            fn with<R>(f: impl FnOnce(&$ty) -> R) -> R {
                CHAR.with(|cell| {
                    let mut guard = cell.borrow_mut();
                    let c = guard.get_or_insert_with(|| <$ty as $crate::character::Character>::new($crate::character_bindings::plateau::character::host::seed()));
                    f(c)
                })
            }

            struct Exports;

            impl $crate::character_bindings::Guest for Exports {
                fn body() -> $crate::character::BodySpec {
                    with(|c| $crate::character::Character::body(c))
                }

                fn capabilities() -> $crate::character::Capabilities {
                    with(|c| $crate::character::Character::capabilities(c))
                }

                fn abilities() -> ::std::vec::Vec<$crate::character::Ability> {
                    with(|c| $crate::character::Character::abilities(c))
                }

                fn hands() -> ::std::vec::Vec<$crate::character::Hand> {
                    with(|c| $crate::character::Character::hands(c))
                }
            }

            $crate::__export_character_impl!(Exports with_types_in $crate::character_bindings);
        };
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_builder_and_material_conversion_preserve_joints_and_fallbacks() {
        let mut pb = PartsBuilder::new();
        pb.cuboid(crate::point(0.0, 0.5, 0.0), crate::point(0.3, 0.4, 0.2), crate::Material::Cloud);
        pb.part(CharacterJoint::Neck, [0.0, 1.5, 0.0]);
        pb.cuboid(crate::point(0.0, 1.6, 0.0), crate::point(0.2, 0.2, 0.2), crate::Material::Wood);
        pb.part(CharacterJoint::Shoulder(0), [0.25, 1.3, 0.0]);
        // Empty part at the end should be dropped.
        let mesh = pb.build();
        assert_eq!(mesh.parts.len(), 2);
        assert!(matches!(mesh.parts[0].joint, CharacterJoint::Root));
        assert!(matches!(mesh.parts[1].joint, CharacterJoint::Neck));
        assert!(mesh.parts[0].vertices.iter().all(|v| matches!(v.material, CharacterMaterial::Water)));
        assert!(mesh.parts[1].vertices.iter().all(|v| matches!(v.material, CharacterMaterial::Wood)));

        let mut mb = crate::MeshBuilder::new();
        mb.cuboid(crate::point(0.0, 0.5, 0.0), crate::point(0.2, 0.2, 0.2), crate::Material::Stone);
        let single = to_character_mesh(mb.build());
        assert_eq!(single.parts.len(), 1);
        assert!(matches!(single.parts[0].joint, CharacterJoint::Root));
    }
}
