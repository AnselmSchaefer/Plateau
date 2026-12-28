import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    mesh_functions,
    view_transformations::position_world_to_clip,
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
    // The bodies that bow blades (`bent`): xyz = feet, w = height, in renderer units.
    pushers: array<vec4<f32>, 4>,
    // What the nearest hulls keep dry (`plateau_engine::hull::Dry`), 43 each: three rows that take a
    // point (renderer units) to how far along, up and across it is, then where its walls are across,
    // two to each: 16 along at each of 5 heights.
    hulls: array<vec4<f32>, 172>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> surface: SurfaceParams;

// A scattered blade's point `p` (renderer units), `h` above the blade's foot, bowed away from each
// body near it (`surface.pushers`: feet, and height; none where the height is nought): tipped about
// its foot by up to 1.3 radians, wholly within the body's width (`body::RADIUS`) and less out to two and a
// half of it, and only where its foot is about the body's feet. Bodies push only what grows about their own feet: a tiny
// among the person's blades bows the stems it passes, and a person on the tiny's lawn the lawn.
fn bent(p: vec3<f32>, h: f32) -> vec3<f32> {
    var q = p;
    for (var i = 0u; i < 4u; i++) {
        let b = surface.pushers[i];
        let tall = b.w;
        if tall <= 0.0 {
            continue;
        }
        if abs(p.y - h - b.y) > 0.5 * tall {
            continue;
        }
        let d = p.xz - b.xz;
        let far = length(d);
        let wide = 0.15 * tall;
        let near = 1.0 - smoothstep(wide, 2.5 * wide, far);
        if near <= 0.0 {
            continue;
        }
        let way = select(vec2<f32>(1.0, 0.0), d / max(far, 1e-6), far > 1e-6);
        let tip = 1.3 * near;
        let out = h * sin(tip);
        q = vec3<f32>(q.x + way.x * out, q.y - h * (1.0 - cos(tip)), q.z + way.y * out);
    }
    return q;
}

// Bevy's own vertex stage (`bevy_pbr`'s `mesh.wesl`, without morphs and skins, which the surface
// is never drawn with), but that a scattered blade's vertex, which carries its height above its
// foot in metres as its colour's alpha below nought (`chunks.rs`), is bowed away from the bodies
// near it (phase W). Every other vertex's alpha is 1.
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
@if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
@if(VERTEX_COLORS) {
    out.color = vertex.color;
    if vertex.color.a < 0.0 {
        out.world_position = vec4<f32>(bent(out.world_position.xyz, -vertex.color.a * surface.fade_mode.w), 1.0);
        out.color.a = 1.0;
    }
}
    out.position = position_world_to_clip(out.world_position.xyz);
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(vertex_in.instance_index, world_from_local[3]);
    return out;
}

// Whether `p` (renderer units) is within what a hull keeps dry: no water is drawn there, as none
// stands there (`scene::Combined`; hand test, G15). As `hull::Dry::within`.
fn dry(p: vec3<f32>) -> bool {
    for (var h = 0u; h < 4u; h++) {
        let first = h * 43u;
        let up = dot(surface.hulls[first + 1u], vec4<f32>(p, 1.0));
        if up < 0.0 || up > 4.0 {
            continue;
        }
        let along = dot(surface.hulls[first], vec4<f32>(p, 1.0));
        if along < 0.0 || along > 15.0 {
            continue;
        }
        let across = dot(surface.hulls[first + 2u], vec4<f32>(p, 1.0));
        let i = min(u32(along), 14u);
        let j = min(u32(up), 3u);
        let u = along - f32(i);
        let low = mix(walls(first, j * 16u + i), walls(first, j * 16u + i + 1u), u);
        let high = mix(walls(first, j * 16u + i + 16u), walls(first, j * 16u + i + 17u), u);
        let sides = mix(low, high, up - f32(j));
        if across > sides.x && across < sides.y {
            return true;
        }
    }
    return false;
}

fn walls(first: u32, k: u32) -> vec2<f32> {
    let pair = surface.hulls[first + 3u + k / 2u];
    return select(pair.zw, pair.xy, k % 2u == 0u);
}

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

// Value noise in [-1, 1], repeating every `tile` (per-axis integer period so it meets itself
// seamlessly where the world-locked coordinates wrap).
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
// `detail_w` attenuates high-frequency octaves at distance to prevent shimmering and save ALU.
fn pattern(m: u32, uv: vec2<f32>, period: f32, detail_w: f32) -> f32 {
    switch m {
        // Soil and mud: specks, in clods.
        case 0u, 3u: {
            let coarse = noise2(uv * 2.0, vec2<f32>(period * 2.0));
            if detail_w > 0.01 {
                let fine = noise2(uv * 9.0, vec2<f32>(period * 9.0));
                return 1.0 + 0.10 * detail_w * fine * (0.6 + 0.4 * coarse) + 0.03 * coarse;
            }
            return 1.0 + 0.04 * coarse;
        }
        // Grass: natural multi-scale meadow tufts and crossed blade grain (zero directional stripes).
        case 1u: {
            let broad = noise2(uv * 2.0, vec2<f32>(period * 2.0));
            let tufts = noise2(uv * 7.0, vec2<f32>(period * 7.0));
            var v = 1.0 + 0.045 * broad + 0.04 * tufts;
            if detail_w > 0.01 {
                let b1 = noise2(vec2<f32>(uv.x * 22.0, uv.y * 14.0), vec2<f32>(period * 22.0, period * 14.0));
                let b2 = noise2(vec2<f32>(uv.x * 14.0, uv.y * 22.0), vec2<f32>(period * 14.0, period * 22.0));
                v += 0.065 * detail_w * (0.5 * (b1 + b2));
            }
            return v;
        }
        // Sand: a fine grain.
        case 2u: {
            if detail_w > 0.01 {
                return 1.0 + 0.05 * detail_w * noise2(uv * 30.0, vec2<f32>(period * 30.0));
            }
            return 1.0;
        }
        // Stone: natural multi-scale rock mottle and mineral grain (integer wrap periods, no contour seams).
        case 4u: {
            let broad = noise2(uv * 2.0, vec2<f32>(period * 2.0));
            let mid = noise2(uv * 6.0, vec2<f32>(period * 6.0));
            var v = 1.0 + 0.055 * broad + 0.045 * mid;
            if detail_w > 0.01 {
                let speckle = noise2(uv * 18.0, vec2<f32>(period * 18.0));
                v += 0.035 * detail_w * speckle;
            }
            return v;
        }
        // Wood: grain, wavering (integer per-axis period so zero wrap seams).
        case 5u: {
            if detail_w > 0.01 {
                let warp = noise2(vec2<f32>(uv.x * 2.0, uv.y * 1.0), vec2<f32>(period * 2.0, period * 1.0));
                // 76 waves a period, so they meet where it wraps.
                return 1.0 + 0.07 * detail_w * sin(uv.x * (76.0 * 6.2831853 / period) + 5.0 * warp);
            }
            return 1.0;
        }
        // Leaf and moss: organic blotches (integer periods).
        case 6u, 7u: {
            let broad = noise2(uv * 3.0, vec2<f32>(period * 3.0));
            if detail_w > 0.01 {
                let fine = noise2(uv * 11.0, vec2<f32>(period * 11.0));
                return 1.0 + 0.10 * broad + 0.05 * detail_w * fine;
            }
            return 1.0 + 0.10 * broad;
        }
        default: {
            return 1.0;
        }
    }
}

// The pattern projected from the three sides, skipping axes with negligible weight (saves 50-66%
// of pattern evaluations on flat ground and vertical walls).
fn triplanar(m: u32, p: vec3<f32>, n: vec3<f32>, period: f32, detail_w: f32) -> f32 {
    var w = pow(abs(n), vec3<f32>(4.0));
    w = w / max(w.x + w.y + w.z, 1e-5);
    var acc = 0.0;
    var wsum = 0.0;
    if w.x > 0.02 {
        acc += w.x * pattern(m, p.zy, period, detail_w);
        wsum += w.x;
    }
    if w.y > 0.02 {
        acc += w.y * pattern(m, p.xz, period, detail_w);
        wsum += w.y;
    }
    if w.z > 0.02 {
        acc += w.z * pattern(m, p.xy, period, detail_w);
        wsum += w.z;
    }
    return select(1.0, acc / wsum, wsum > 0.0);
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

    // `Material::Water`.
    @if(VERTEX_UVS_B) {
        if abs(vertex_output.uv_b.x - 8.0) < 0.5 && dry(vertex_output.world_position.xyz) {
            discard;
        }
    }

    var in = vertex_output;
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let orig_world_pos = pbr_input.world_position;
    @if(VERTEX_UVS_B) {
        // The last shadow cascade leaves dark contour lines across coarse, sunlit ground
        // seen from above. Bevy scales the shadow bias by world_normal and the cascade's
        // texel size. Keep the lighting normal (N) and the bias on walls and props intact.
        let coarse = smoothstep(0.25, 1.0, in.uv_b.y * surface.fade_mode.w);
        let ground = smoothstep(0.7, 0.95, in.world_normal.y);
        pbr_input.world_normal *= 1.0 + 2.0 * coarse * ground;

        // While a chunk fades out (`mode < -0.5`), `NotShadowCaster` excludes it from the shadow map
        // (`chunks.rs`) so only the incoming chunk casts shadows. Lift the outgoing mesh toward the
        // sun: by `1.25 * voxel` on flat terrain (clearing 3-6 cm LOD ground-detail height differences
        // so incoming bumps never cast dark stippled shadows onto outgoing grass), and capped to 4 cm
        // on vertical walls (so shadows under overhangs like wall copings never flash off during a fade).
        if mode < -0.5 && lights.n_directional_lights > 0u {
            let flat_w = smoothstep(0.3, 0.7, abs(in.world_normal.y));
            let lift = mix(min(abs(in.uv_b.y), 0.04), abs(in.uv_b.y) * 1.25, flat_w) * surface.fade_mode.w;
            let to_sun = normalize(lights.directional_lights[0].direction_to_light);
            pbr_input.world_position = vec4<f32>(pbr_input.world_position.xyz + to_sun * lift, pbr_input.world_position.w);
        }
    }

    let period = max(surface.eye_mod.w, 1.0);
    let wp = in.world_position.xyz + surface.eye_mod.xyz;
    // Screen-space footprint in renderer units: fade and skip high-frequency procedural noise at
    // distance so distant terrain never shimmers and skips unnecessary 3D/2D noise octaves.
    let fw = max(length(fwidth(wp)), 1e-4);
    let w_fine = 1.0 - smoothstep(0.03, 0.14, fw);
    let w_med = 1.0 - smoothstep(0.12, 0.48, fw);
    let w_pat = 1.0 - smoothstep(0.18, 0.75, fw);

    let p_mod = wrap3(wp, period);
    let rough = clamp(in.uv.x, 0.06, 0.98);
    let amp = in.uv.y;

    var grain = 0.0;
    if amp > 0.001 && w_med > 0.01 {
        let g1 = noise3(p_mod * 6.0, period * 6.0);
        if w_fine > 0.01 {
            let g2 = noise3(p_mod * 19.0, period * 19.0);
            grain = g1 * 0.65 * w_med + g2 * 0.35 * w_fine;
        } else {
            grain = g1 * 0.65 * w_med;
        }
    }

    var shade = clamp(1.0 + grain * amp, 0.80, 1.20);
    // Each material's pattern (`ATTRIBUTE_UV_1`: which material). Attenuate across mixed-material
    // triangles so linear interpolation between two enum IDs never triggers an unrelated pattern.
    @if(VERTEX_UVS_B) {
        let mat_raw = in.uv_b.x;
        let mat_err = abs(mat_raw - round(mat_raw)) + fwidth(mat_raw) * 1.5;
        let mat_w = w_pat * (1.0 - smoothstep(0.01, 0.08, mat_err));
        if mat_w > 0.01 {
            let pat = triplanar(u32(round(mat_raw)), p_mod, normalize(in.world_normal), period, w_fine);
            shade = shade * mix(1.0, pat, mat_w);
        }
    }
    pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * shade, pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = clamp(rough + grain * amp * 0.6, 0.05, 0.98);

    // Thin foliage ribbons (scattered grass blades, reeds, petals: marked by negative `uv_b.y`):
    // soften grazing normals slightly upward and add gentle backlit sun translucency so shaded
    // blade backs look lush and natural instead of pitch dark.
    var is_foliage = false;
    @if(VERTEX_UVS_B) {
        is_foliage = in.uv_b.y < 0.0;
    }
    var foliage_trans = vec3<f32>(0.0);
    if is_foliage {
        pbr_input.N = normalize(mix(pbr_input.N, vec3<f32>(0.0, 1.0, 0.0), 0.25));
        if lights.n_directional_lights > 0u {
            let to_sun = normalize(lights.directional_lights[0].direction_to_light);
            let back = max(dot(-pbr_input.N, to_sun), 0.0);
            let wrap = 0.22 + 0.35 * back;
            foliage_trans = pbr_input.material.base_color.rgb * vec3<f32>(1.05, 1.12, 0.85) * wrap * 0.35;
        }
    }

    // A crown, a stone or a hull of few flat faces is lit as the round thing it stands for, but its
    // flat faces cast its shadow. Where one turns from the sun it lies in that shadow, or just at it,
    // while the round thing there is still lit: stripes, and dark steps along the faces' edges (hand
    // test, S5). So there its shadow is asked where the round thing's skin would be: out along the
    // normal by the most a face of a thing so round lies within it, how round it is told by how fast
    // its normal turns from pixel to pixel.
    @if(VERTEX_UVS_B) {
        if in.uv_b.y == 0.0 && lights.n_directional_lights > 0u {
            let to_sun = normalize(lights.directional_lights[0].direction_to_light);
            let px = dpdx(in.world_position.xyz);
            let py = dpdy(in.world_position.xyz);
            let n = normalize(in.world_normal);
            var face = normalize(cross(px, py));
            face = select(-face, face, dot(face, n) >= 0.0);
            let turns = max(length(dpdx(n)) / max(length(px), 1e-6), length(dpdy(n)) / max(length(py), 1e-6));
            let away = 1.0 - smoothstep(0.25, 0.6, dot(face, to_sun));
            let within = min(0.06 / max(turns, 0.05), 0.25);
            let round = smoothstep(0.05, 0.1, turns);
            pbr_input.world_position = vec4<f32>(pbr_input.world_position.xyz + n * (within * away * round), pbr_input.world_position.w);
            pbr_input.world_normal *= 1.0 + 2.0 * away;
        }
    }

    // Water: subtle distance-attenuated surface ripples; the sky in it is laid on once it is lit.
    let is_water = rough < 0.2;
    var open_sky = 1.0;
    @if(VERTEX_COLORS) {
        open_sky = clamp(in.color.b / 0.22, 0.0, 1.0);
    }
    if is_water {
        pbr_input.material.reflectance = vec3<f32>(0.65);
        if w_med > 0.01 {
            let r1 = noise3(p_mod * 4.0 + vec3<f32>(0.0, 1.7, 0.0), period * 4.0);
            let r2 = noise3(p_mod * 4.0 + vec3<f32>(3.1, 0.0, 2.3), period * 4.0);
            pbr_input.N = normalize(pbr_input.N + vec3<f32>(r1, 0.0, r2) * (0.035 * w_med));
        }
    }

    var out: FragmentOutput;
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
        out.color = vec4<f32>(out.color.rgb + foliage_trans, out.color.a);
        // What water mirrors of the sky, more the flatter it is looked along. At the horizon that is
        // the sky's colour there (`SKY`, the fog's too), so no bright edge stands where the sea meets
        // the sky; but not all of it, for its waves turn it from the eye, and the sea is told from the
        // sky. Less where little sky is seen (the vertex's colour, darkened by what stands about it),
        // and none from below.
        if is_water && in.world_normal.y > -0.1 {
            let ndotv = clamp(dot(pbr_input.N, pbr_input.V), 0.0, 1.0);
            let mirrored = 0.02 + 0.73 * pow(1.0 - ndotv, 5.0);
            out.color = vec4<f32>(mix(out.color.rgb, vec3<f32>(0.342, 0.477, 0.674) * open_sky, mirrored), out.color.a);
        }
    } else {
        out.color = pbr_input.material.base_color;
    }
    pbr_input.world_position = orig_world_pos;
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
