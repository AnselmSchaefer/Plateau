import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
    mesh_view_bindings::lights,
};

struct SurfaceParams {
    // x = fade (0..1), y = mode (0 opaque, +1 fade in, -1 fade out), z = unused,
    // w = renderer units a metre
    fade_mode: vec4<f32>,
    // xyz = world-locked offset in renderer units (eye * scale mod period), w = period
    eye_mod: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> surface: SurfaceParams;

fn bayer4(xy: vec2<f32>) -> f32 {
    let p = vec2<u32>(floor(xy)) & vec2<u32>(3u);
    let idx = p.y * 4u + p.x;
    var m = array<f32, 16>(
         0.5,  8.5,  2.5, 10.5,
        12.5,  4.5, 14.5,  6.5,
         3.5, 11.5,  1.5,  9.5,
        15.5,  7.5, 13.5,  5.5,
    );
    return m[idx] / 16.0;
}

fn hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yzx + 33.33);
    return fract((r.x + r.y) * r.z);
}

fn wrap3(p: vec3<f32>, tile: f32) -> vec3<f32> {
    return p - floor(p / tile) * tile;
}

fn noise3(p: vec3<f32>, tile: f32) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let i0 = wrap3(i, tile);
    let i1 = wrap3(i + vec3<f32>(1.0), tile);
    let n000 = hash3(vec3<f32>(i0.x, i0.y, i0.z));
    let n100 = hash3(vec3<f32>(i1.x, i0.y, i0.z));
    let n010 = hash3(vec3<f32>(i0.x, i1.y, i0.z));
    let n110 = hash3(vec3<f32>(i1.x, i1.y, i0.z));
    let n001 = hash3(vec3<f32>(i0.x, i0.y, i1.z));
    let n101 = hash3(vec3<f32>(i1.x, i0.y, i1.z));
    let n011 = hash3(vec3<f32>(i0.x, i1.y, i1.z));
    let n111 = hash3(vec3<f32>(i1.x, i1.y, i1.z));
    let nx00 = mix(n000, n100, u.x);
    let nx10 = mix(n010, n110, u.x);
    let nx01 = mix(n001, n101, u.x);
    let nx11 = mix(n011, n111, u.x);
    let nxy0 = mix(nx00, nx10, u.y);
    let nxy1 = mix(nx01, nx11, u.y);
    return mix(nxy0, nxy1, u.z) * 2.0 - 1.0;
}

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

fn wrap2(p: vec2<f32>, tile: vec2<f32>) -> vec2<f32> {
    return p - floor(p / tile) * tile;
}

// Value noise in [-1, 1], repeating every `tile` (so it meets itself where the world-locked
// coordinates wrap).
fn noise2(p: vec2<f32>, tile: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let i0 = wrap2(i, tile);
    let i1 = wrap2(i + vec2<f32>(1.0), tile);
    let a = hash2(vec2<f32>(i0.x, i0.y));
    let b = hash2(vec2<f32>(i1.x, i0.y));
    let c = hash2(vec2<f32>(i0.x, i1.y));
    let d = hash2(vec2<f32>(i1.x, i1.y));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y) * 2.0 - 1.0;
}

// A material's pattern on one face of the projection: a factor on its colour about 1. Its scale is
// in the renderer's units, so it is the same to every viewer: the world is drawn at their size.
// Every frequency multiplied by `period` (16.0) is an integer so tiling has no wrap seams.
fn pattern(m: u32, uv: vec2<f32>, period: f32) -> f32 {
    switch m {
        // Soil and mud: specks, in clods.
        case 0u, 3u: {
            return 1.0 + 0.10 * noise2(uv * 9.0, vec2<f32>(period * 9.0)) * (0.6 + 0.4 * noise2(uv * 2.0, vec2<f32>(period * 2.0)));
        }
        // Grass: blades, drawn out across the face.
        case 1u: {
            let s = vec2<f32>(26.0, 5.0);
            return 1.0 + 0.08 * noise2(uv * s, period * s) + 0.04 * noise2(uv * 3.0, vec2<f32>(period * 3.0));
        }
        // Sand: a fine grain.
        case 2u: {
            return 1.0 + 0.05 * noise2(uv * 30.0, vec2<f32>(period * 30.0));
        }
        // Stone: cracks between blocks, and a mottle (`1.25 * 16 = 20`, exact integer period).
        case 4u: {
            let crack = 1.0 - smoothstep(0.0, 0.07, abs(noise2(uv * 1.25, vec2<f32>(period * 1.25))));
            return 1.0 - 0.18 * crack + 0.05 * noise2(uv * 5.0, vec2<f32>(period * 5.0));
        }
        // Wood: grain, wavering (integer wave count over `period` + exact integer noise period).
        case 5u: {
            let ws = vec2<f32>(2.0, 0.5);
            let wave = uv.x * (76.0 * 6.2831853 / period);
            return 1.0 + 0.07 * sin(wave + 5.0 * noise2(uv * ws, period * ws));
        }
        // Leaf and moss: blotches (`2.5 * 16 = 40`, exact integer period).
        case 6u, 7u: {
            return 1.0 + 0.12 * noise2(uv * 2.5, vec2<f32>(period * 2.5)) + 0.05 * noise2(uv * 11.0, vec2<f32>(period * 11.0));
        }
        default: {
            return 1.0;
        }
    }
}

// The pattern projected from the three sides, each as much as the surface faces it.
fn triplanar(m: u32, p: vec3<f32>, n: vec3<f32>, period: f32) -> f32 {
    var w = pow(abs(n), vec3<f32>(4.0));
    w = w / max(w.x + w.y + w.z, 1e-5);
    return w.x * pattern(m, p.zy, period) + w.y * pattern(m, p.xz, period) + w.z * pattern(m, p.xy, period);
}

@fragment
fn fragment(
    vertex_output: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    let mode = surface.fade_mode.y;
    if mode > 0.5 {
        if bayer4(vertex_output.position.xy) >= surface.fade_mode.x {
            discard;
        }
    } else if mode < -0.5 {
        if bayer4(vertex_output.position.xy) < surface.fade_mode.x {
            discard;
        }
    }

    var in = vertex_output;
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    // A chunk of a cross-fade asks the sun's shadow one of its voxels nearer the sun
    // (`ATTRIBUTE_UV_1`'s second: its voxel, in metres). Both levels cast shadows while they fade,
    // and the one lies inside the other by up to the coarser one's voxel, a pebble's height for the
    // tiny: in the other's shadow, stones and the grass about them went dark while one walked
    // (played by hand, 2026-11-29).
    @if(VERTEX_UVS_B) {
        if abs(mode) > 0.5 && lights.n_directional_lights > 0u {
            let lift = in.uv_b.y * surface.fade_mode.w;
            let to_sun = normalize(lights.directional_lights[0].direction_to_light);
            pbr_input.world_position = vec4<f32>(pbr_input.world_position.xyz + to_sun * lift, pbr_input.world_position.w);
        }
    }

    let period = max(surface.eye_mod.w, 1.0);
    let wp = in.world_position.xyz + surface.eye_mod.xyz;
    let p_mod = wrap3(wp, period);
    let g1 = noise3(p_mod * 6.0, period * 6.0);
    let g2 = noise3(p_mod * 19.0, period * 19.0);
    let grain = g1 * 0.65 + g2 * 0.35;

    let rough = clamp(in.uv.x, 0.06, 0.98);
    let amp = in.uv.y;

    var shade = clamp(1.0 + grain * amp, 0.80, 1.20);
    // Each material's pattern (`ATTRIBUTE_UV_1`: which material).
    @if(VERTEX_UVS_B) {
        shade = shade * triplanar(u32(round(in.uv_b.x)), p_mod, normalize(in.world_normal), period);
    }
    pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * shade, pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = clamp(rough + grain * amp * 0.6, 0.05, 0.98);
    if rough < 0.2 {
        pbr_input.material.reflectance = vec3<f32>(0.65);
        let r1 = noise3(p_mod * 4.0 + vec3<f32>(0.0, 1.7, 0.0), period * 4.0);
        let r2 = noise3(p_mod * 4.0 + vec3<f32>(3.1, 0.0, 2.3), period * 4.0);
        pbr_input.N = normalize(pbr_input.N + vec3<f32>(r1, 0.0, r2) * 0.035);
    }

    var out: FragmentOutput;
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
