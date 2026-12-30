struct Globals {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir: vec4<f32>,
    light_color: vec4<f32>,
    ambient: vec4<f32>,
    light_view_proj: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

struct Instance {
    @location(0) pos: vec3<f32>,
    @location(1) size: vec2<f32>,
    @location(2) rot: f32,
    @location(3) color: vec4<f32>,
    @location(4) uv_rect: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-0.5, -0.5), vec2<f32>(0.5, -0.5), vec2<f32>(0.5, 0.5),
        vec2<f32>(-0.5, -0.5), vec2<f32>(0.5, 0.5), vec2<f32>(-0.5, 0.5),
    );
    let c = corners[vi];
    let p = c * inst.size;
    let s = sin(inst.rot);
    let co = cos(inst.rot);
    let rotated = vec2<f32>(p.x * co - p.y * s, p.x * s + p.y * co);
    var out: VsOut;
    out.clip = globals.view_proj * vec4<f32>(inst.pos.xy + rotated, inst.pos.z, 1.0);
    // World Y points up, texture V points down.
    out.uv = inst.uv_rect.xy + vec2<f32>(c.x + 0.5, 0.5 - c.y) * inst.uv_rect.zw;
    // Colours are authored in sRGB; blending happens in linear space.
    out.color = vec4<f32>(srgb_to_linear(inst.color.rgb), inst.color.a);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(tex, samp, in.uv) * in.color;
}
