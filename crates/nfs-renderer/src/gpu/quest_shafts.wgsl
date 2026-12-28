// E13 in display space. Only the final blend is full resolution.
struct Params {
    sun: array<vec4<f32>, 2>,
    colour: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: Params;
@group(1) @binding(0) var img: texture_2d_array<f32>;
@group(1) @binding(1) var bilinear: sampler;

struct Varyings {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) layer: u32,
}

@vertex fn vs(@builtin(vertex_index) i: u32, @builtin(view_index) eye: u32) -> Varyings {
    let xy = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return Varyings(vec4<f32>(xy * 2.0 - 1.0, 0.0, 1.0), vec2<f32>(xy.x, 1.0 - xy.y), eye);
}

// Average four spatial samples
// so narrow branches cast partial shadows even with the reduced mask.
fn sky(p: vec2<i32>, layer: u32) -> f32 {
    return 0.25 * sky_fraction(p, layer);
}

@fragment fn sky_mask(v: Varyings) -> @location(0) f32 {
    let dims = vec2<i32>(screen_size());
    let p = clamp(vec2<i32>(v.uv * vec2<f32>(dims)), vec2<i32>(1), dims - 2);
    return sky(p + vec2<i32>(-1,-1), v.layer) + sky(p + vec2<i32>(1,-1), v.layer)
         + sky(p + vec2<i32>(-1, 1), v.layer) + sky(p + vec2<i32>(1, 1), v.layer);
}

// E13's radial integration, with 24 filtered taps. Weight the sample by
// distance along the ray. The decay matches 40 steps at 0.975 per step.
@fragment fn sun_rays(v: Varyings) -> @location(0) f32 {
    let sun = u.sun[v.layer];
    if sun.z <= 0.0 { return 0.0; }
    let size = vec2<f32>(textureDimensions(img));
    let delta = sun.xy - v.uv;
    let dp = delta * vec2<f32>(size.x / size.y, 1.0);
    let d2 = dot(dp, dp);
    let jitter = fract(52.982 * fract(dot(v.pos.xy, vec2<f32>(0.06711056, 0.00583715))));
    var t = jitter * (0.95 / 24.0);
    var w = 1.0;
    var sum = 0.0;
    for (var i = 0; i < 24; i++) {
        let p = v.uv + delta * t;
        if any(p < vec2<f32>(0.0)) || any(p >= vec2<f32>(1.0)) { break; }
        let open = textureSampleLevel(img, bilinear, p, v.layer, 0.0).r;
        sum += open * w / (1.0 + d2 * (1.0 - t) * (1.0 - t) * (3.0 / 0.09));
        w *= 0.959;
        t += 0.95 / 24.0;
    }
    return sum / (24.0 * (1.0 + d2 * 8.0));
}

@fragment fn sun_composite(v: Varyings) -> @location(0) vec4<f32> {
    let sun = u.sun[v.layer];
    // Use the actual eye depth at the cockpit boundary, before the HUD.
    if cockpit(vec2<i32>(v.pos.xy), v.layer) {
        return vec4<f32>(0.0);
    }
    let rays = textureSampleLevel(img, bilinear, v.uv, v.layer, 0.0).r;
    return vec4<f32>(u.colour.rgb * (rays * 0.42 * sun.z), 0.0);
}
