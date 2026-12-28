// The depth prepass and the shadow pass for the surface material: they drop the same pixels the
// dithered cross-fade between levels drops in `surface.wesl`. Bevy's own prepass wrote every pixel
// of both chunks of a fade, and where the one was nearer the other's pixels were refused behind
// it: the sky showed through in blotches the shape of where the two levels differ (played by hand,
// 2026-11-29). In the shadow pass the two levels together cast one shadow.
import bevy_pbr::{
    prepass::io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    render::{pbr_prepass_functions, mesh_functions, view_transformations::position_world_to_clip},
};

struct SurfaceParams {
    fade_mode: vec4<f32>,
    eye_mod: vec4<f32>,
    pushers: array<vec4<f32>, 4>,
    // What the nearest hulls keep dry (`plateau_engine::hull::Dry`), 43 each: three rows that take a
    // point (renderer units) to how far along, up and across it is, then where its walls are across,
    // two to each: 16 along at each of 5 heights.
    hulls: array<vec4<f32>, 172>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> surface: SurfaceParams;

// As in `surface.wesl`: the depth and the shadows must have the blades where they are drawn.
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

// Bevy's prepass vertex stage (`bevy_pbr`'s `prepass.wesl`, without morphs and skins), the blades
// bowed as in `surface.wesl`.
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    var h = 0.0;
@if(VERTEX_COLORS) {
    out.color = vertex.color;
    if vertex.color.a < 0.0 {
        h = -vertex.color.a * surface.fade_mode.w;
        out.world_position = vec4<f32>(bent(out.world_position.xyz, h), 1.0);
        out.color.a = 1.0;
    }
}
    out.position = position_world_to_clip(out.world_position.xyz);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
@if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
@if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);
}
@if(MOTION_VECTOR_PREPASS) {
    let prev_model = mesh_functions::get_previous_world_from_local(vertex_in.instance_index);
    out.previous_world_position = mesh_functions::mesh_position_local_to_world(prev_model, vec4<f32>(vertex.position, 1.0));
    if h > 0.0 {
        out.previous_world_position = vec4<f32>(bent(out.previous_world_position.xyz, h), 1.0);
    }
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(vertex_in.instance_index, world_from_local[3]);
    return out;
}

// As in `surface.wesl`: the two must drop the same pixels.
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

// As in `surface.wesl`, too.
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

fn faded_out(position: vec4<f32>) {
    let mode = surface.fade_mode.y;
    if mode > 0.5 {
        if bayer4(position.xy) >= surface.fade_mode.x {
            discard;
        }
    } else if mode < -0.5 {
        if bayer4(position.xy) < surface.fade_mode.x {
            discard;
        }
    }
}

@if(PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    faded_out(in.position);
@if(VERTEX_UVS_B) {
    if abs(in.uv_b.x - 8.0) < 0.5 && dry(in.world_position.xyz) {
        discard;
    }
}
    var out: FragmentOutput;

@if(NORMAL_PREPASS)
    out.normal = vec4(normalize(in.world_normal) * 0.5 + vec3(0.5), 1.0);

@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;

@if(MOTION_VECTOR_PREPASS)
    out.motion_vector = pbr_prepass_functions::calculate_motion_vector(in.world_position, in.previous_world_position);

    return out;
}
@else
@fragment
fn fragment(in: VertexOutput) {
    // Shadow pass: only the incoming / active level casts shadows during a cross-fade so the two
    // overlapping levels never double-cast or self-shadow each other with Bayer shadow holes.
    if surface.fade_mode.y < -0.5 {
        discard;
    }
}
