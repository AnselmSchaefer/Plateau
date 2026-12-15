//! Chunk and prop surface material (POC_PLAN.md, step 7): extends Bevy's `StandardMaterial` with
//! a 4×4 Bayer dithered LOD cross-fade and world-locked procedural micro-grain + glossy water.

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Face, ShaderType};
use bevy::shader::ShaderRef;
use plateau_engine::Material as AreaMaterial;

pub const FADE_STEPS: usize = 15;
pub const FADE_SECONDS: f32 = 0.28;
const GRAIN_PERIOD: f64 = 16.0;

pub type SurfaceMaterial = ExtendedMaterial<StandardMaterial, SurfaceExt>;

#[derive(Clone, Copy, Debug, Default, Reflect, ShaderType)]
pub struct SurfaceParams {
    /// x = fade (0..1), y = mode (0 opaque, +1 fade in, -1 fade out),
    /// z = 0.0 solid (backface-culled) / 1.0 thin double-sided foliage,
    /// w = renderer units per metre (`scale`).
    pub fade_mode: Vec4,
    /// xyz = world-locked offset in renderer units (`origin * scale mod period`), w = period.
    pub eye_mod: Vec4,
    /// The bodies that bow scattered blades near their feet (`surface.wesl`, `bent`): xyz = feet,
    /// w = height, in renderer units; a height of nought is none (phase W).
    pub pushers: [Vec4; PUSHERS],
}

/// How many bodies bow blades at once: the viewer's own and the nearest others'.
pub const PUSHERS: usize = 4;

#[derive(Asset, AsBindGroup, Reflect, Clone, Debug, Default)]
pub struct SurfaceExt {
    #[uniform(100)]
    pub params: SurfaceParams,
}

impl MaterialExtension for SurfaceExt {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Path("embedded://plateau_play/surface.wesl".into())
    }

    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path("embedded://plateau_play/surface.wesl".into())
    }

    fn prepass_vertex_shader() -> ShaderRef {
        ShaderRef::Path("embedded://plateau_play/surface_prepass.wesl".into())
    }

    // The prepass and shadows drop the cross-fade's pixels too (`surface_prepass.wesl`).
    fn prepass_fragment_shader() -> ShaderRef {
        ShaderRef::Path("embedded://plateau_play/surface_prepass.wesl".into())
    }
}

#[derive(Clone)]
pub struct Materials {
    /// Backface-culled surface material for all chunks and scene geometry, whose meshes have back
    /// twins where both their sides are seen (`sides`).
    pub opaque: Handle<SurfaceMaterial>,
    /// The same for what is placed at a mirroring scale, whose triangles are wound the other way.
    pub mirrored: Handle<SurfaceMaterial>,
    pub fade_in: [Handle<SurfaceMaterial>; FADE_STEPS],
    pub fade_out: [Handle<SurfaceMaterial>; FADE_STEPS],
    last_eye_mod: Vec4,
    last_scale: f32,
    last_pushers: [Vec4; PUSHERS],
}

impl Materials {
    pub fn new(assets: &mut Assets<SurfaceMaterial>) -> Materials {
        let base = StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.92,
            reflectance: 0.3,
            double_sided: false,
            ..default()
        };
        let mut make = |threshold: f32, mode: f32, culled: Face| {
            assets.add(ExtendedMaterial {
                base: StandardMaterial { cull_mode: Some(culled), ..base.clone() },
                extension: SurfaceExt {
                    params: SurfaceParams {
                        fade_mode: Vec4::new(threshold, mode, 0.0, 0.0),
                        eye_mod: Vec4::new(0.0, 0.0, 0.0, GRAIN_PERIOD as f32),
                        pushers: [Vec4::ZERO; PUSHERS],
                    },
                },
            })
        };
        let opaque = make(1.0, 0.0, Face::Back);
        let mirrored = make(1.0, 0.0, Face::Front);
        let fade_in = std::array::from_fn(|k| make((k + 1) as f32 / (FADE_STEPS + 1) as f32, 1.0, Face::Back));
        let fade_out = std::array::from_fn(|k| make((k + 1) as f32 / (FADE_STEPS + 1) as f32, -1.0, Face::Back));
        Materials {
            opaque,
            mirrored,
            fade_in,
            fade_out,
            last_eye_mod: Vec4::splat(f32::NAN),
            last_scale: f32::NAN,
            last_pushers: [Vec4::ZERO; PUSHERS],
        }
    }

    pub fn sync_eye(&mut self, assets: &mut Assets<SurfaceMaterial>, eye: [f64; 3], scale: f64) {
        let m = |c: f64| (c * scale).rem_euclid(GRAIN_PERIOD) as f32;
        let eye_mod = Vec4::new(m(eye[0]), m(eye[1]), m(eye[2]), GRAIN_PERIOD as f32);
        let s = scale as f32;
        if eye_mod == self.last_eye_mod && s == self.last_scale {
            return;
        }
        self.last_eye_mod = eye_mod;
        self.last_scale = s;
        for handle in [&self.opaque, &self.mirrored].into_iter().chain(&self.fade_in).chain(&self.fade_out) {
            if let Some(mut mat) = assets.get_mut(handle) {
                mat.extension.params.eye_mod = eye_mod;
                mat.extension.params.fade_mode.w = s;
            }
        }
    }

    /// The bodies that bow blades, each its feet and height in metres, drawn about `origin` at
    /// `scale` (the nearest `PUSHERS` of them; the rest left out).
    pub fn sync_pushers(&mut self, assets: &mut Assets<SurfaceMaterial>, bodies: &[([f64; 3], f32)], origin: [f64; 3], scale: f64) {
        let mut pushers = [Vec4::ZERO; PUSHERS];
        for (p, &(feet, tall)) in pushers.iter_mut().zip(bodies) {
            let at = |a: usize| ((feet[a] - origin[a]) * scale) as f32;
            *p = Vec4::new(at(0), at(1), at(2), tall * scale as f32);
        }
        if pushers == self.last_pushers {
            return;
        }
        self.last_pushers = pushers;
        for handle in [&self.opaque, &self.mirrored].into_iter().chain(&self.fade_in).chain(&self.fade_out) {
            if let Some(mut mat) = assets.get_mut(handle) {
                mat.extension.params.pushers = pushers;
            }
        }
    }

    pub fn incoming(&self, t: f32) -> &Handle<SurfaceMaterial> {
        let idx = ((t * FADE_STEPS as f32) as usize).min(FADE_STEPS - 1);
        &self.fade_in[idx]
    }

    pub fn outgoing(&self, t: f32) -> &Handle<SurfaceMaterial> {
        let idx = ((t * FADE_STEPS as f32) as usize).min(FADE_STEPS - 1);
        &self.fade_out[idx]
    }
}

/// Per-material `(perceptual_roughness, micro_grain_amplitude)` packed into `ATTRIBUTE_UV_0`.
pub fn properties(m: AreaMaterial) -> [f32; 2] {
    match m {
        AreaMaterial::Water => [0.08, 0.0],
        AreaMaterial::Stone => [0.76, 0.09],
        AreaMaterial::Wood => [0.80, 0.09],
        AreaMaterial::Sand => [0.88, 0.08],
        AreaMaterial::Soil => [0.84, 0.08],
        AreaMaterial::Mud => [0.48, 0.06],
        AreaMaterial::Grass => [0.92, 0.07],
        AreaMaterial::Leaf => [0.88, 0.07],
        AreaMaterial::Moss => [0.94, 0.08],
        AreaMaterial::Cloud => [0.98, 0.0],
        AreaMaterial::Mist => [0.98, 0.0],
    }
}
