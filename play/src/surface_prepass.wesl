// The depth prepass and the shadow pass for the surface material: they drop the same pixels the
// dithered cross-fade between levels drops in `surface.wesl`. Bevy's own prepass wrote every pixel
// of both chunks of a fade, and where the one was nearer the other's pixels were refused behind
// it: the sky showed through in blotches the shape of where the two levels differ (played by hand,
// 2026-11-29). In the shadow pass the two levels together cast one shadow.
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    render::pbr_prepass_functions,
};

struct SurfaceParams {
    fade_mode: vec4<f32>,
    eye_mod: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> surface: SurfaceParams;

// As in `surface.wesl`: the two must drop the same pixels.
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
