//! Player-made characters (`WORLD_PLAN.md`, phase L): a sandboxed `.wasm` module
//! (`plateau:character@0.1.0`) declaring its body, bounded capabilities, and abilities as data.

pub use crate::character_bindings::plateau::character::types::{
    Ability, Ball, BodySpec, Capabilities, Material as CharacterMaterial, MeshData as CharacterMeshData, Point as CharacterPoint, Shape, Verb,
    Vertex as CharacterVertex,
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
}

/// Pure-data customisation parameters passed to a character (`plateau:character/host@0.1.0`).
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

/// Converts a `MeshBuilder`-produced `crate::MeshData` into `plateau:character`'s `MeshData`.
pub fn to_character_mesh(m: crate::MeshData) -> CharacterMeshData {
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
    };
    CharacterMeshData {
        vertices: m
            .vertices
            .into_iter()
            .map(|v| CharacterVertex {
                pos: CharacterPoint { x: v.pos.x, y: v.pos.y, z: v.pos.z },
                normal: CharacterPoint { x: v.normal.x, y: v.normal.y, z: v.normal.z },
                material: mat(v.material),
                tint_r: v.tint_r,
                tint_g: v.tint_g,
                tint_b: v.tint_b,
            })
            .collect(),
        indices: m.indices,
    }
}

/// Exports a type implementing `Character` as a standalone sandboxed `plateau:character@0.1.0`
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
            }

            $crate::__export_character_impl!(Exports with_types_in $crate::character_bindings);
        };
    };
}
