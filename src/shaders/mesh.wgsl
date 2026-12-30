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
@group(2) @binding(0) var shadow_map: texture_depth_2d;
@group(2) @binding(1) var shadow_samp: sampler_comparison;

const SHADOW_TEXEL: f32 = 1.0 / 2048.0;

// 1.0 = fully lit, 0.0 = fully in shadow. 3x3 hardware-filtered PCF.
fn shadow_factor(world: vec3<f32>, n: vec3<f32>) -> f32 {
    let lp = globals.light_view_proj * vec4<f32>(world + n * 0.04, 1.0);
    let ndc = lp.xyz / lp.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 1.0 - (ndc.y * 0.5 + 0.5));
    var sum = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let o = vec2<f32>(f32(dx), f32(dy)) * SHADOW_TEXEL;
            sum += textureSampleCompare(shadow_map, shadow_samp, uv + o, ndc.z - 0.0015);
        }
    }
    let visible = sum / 9.0;
    let inside = ndc.z <= 1.0 && uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0;
    return select(1.0, visible, inside);
}

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

struct Instance {
    @location(3) m0: vec4<f32>,
    @location(4) m1: vec4<f32>,
    @location(5) m2: vec4<f32>,
    @location(6) m3: vec4<f32>,
    @location(7) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) world_pos: vec3<f32>,
};

@vertex
fn vs_main(v: Vertex, inst: Instance) -> VsOut {
    let model = mat4x4<f32>(inst.m0, inst.m1, inst.m2, inst.m3);
    let world = model * vec4<f32>(v.position, 1.0);
    var out: VsOut;
    out.clip = globals.view_proj * world;
    out.uv = v.uv;
    // Correct for rotation and uniform scale (non-uniform scale skews lighting slightly).
    out.normal = (model * vec4<f32>(v.normal, 0.0)).xyz;
    out.color = vec4<f32>(srgb_to_linear(inst.color.rgb), inst.color.a);
    out.world_pos = world.xyz;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let l = normalize(-globals.light_dir.xyz);
    let diffuse = max(dot(n, l), 0.0);
    // Cheap Blinn-Phong highlight.
    let view_dir = normalize(globals.camera_pos.xyz - in.world_pos);
    let h = normalize(l + view_dir);
    let spec = pow(max(dot(n, h), 0.0), 32.0) * 0.15 * step(0.0, diffuse);
    let lit = shadow_factor(in.world_pos, n);
    let light = globals.ambient.rgb + globals.light_color.rgb * (diffuse + spec) * lit;
    let base = textureSample(tex, samp, in.uv) * in.color;
    return vec4<f32>(base.rgb * light, base.a);
}
