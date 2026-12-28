
// Baked colour, plus only the lights reaching this piece of track. Keep
// the original transformations, sampling, shadows, fog and alpha coverage.
// No per-fragment object buffer loads.
var<private> track_lights: vec2<u32>;
struct Prelit {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world: vec3<f32>,
    @location(3) light: vec3<f32>,
    @location(4) @interpolate(flat) params: vec4<f32>,
    @location(5) @interpolate(flat) sky: vec2<f32>,
    //@if SPOT|LAMPS
    @location(6) normal: vec3<f32>,
    @location(7) @interpolate(flat) masks: vec2<u32>,
    //@endif
};

@vertex
fn vs_prelit(in: VsIn, @builtin(instance_index) inst: u32,
    //@if MULTIVIEW
    @builtin(view_index) eye: u32,
    //@endif
) -> Prelit {
    let v = mesh_vertex(in, inst,
        //@if MULTIVIEW
        eye,
        //@endif
    );
    return Prelit(v.clip, v.uv, v.color, v.world, v.vlight,
        vec4<f32>(object.shadow_on.zw, object.light.a, 0.0), object.sky_on.yz,
        //@if SPOT|LAMPS
        v.normal, vec2<u32>(u32(object.shadow_v.x) | (u32(object.shadow_v.y) << 16u), u32(object.shadow_v.z)),
        //@endif
    );
}

fn sample_prelit(in: Prelit) -> vec4<f32> {
    let tex = textureSampleBias(t_diffuse, s_diffuse, in.uv, in.params.x);
    let base = tex * in.color;
    var lit = base.rgb * in.light;
    //@if SPOT|LAMPS
    track_lights = in.masks;
    let n = normalize(in.normal);
    //@endif
    //@if LAMPS
    let ll = lamp_light(in.world, n, FLOOR_TRACK);
    lit *= 1.0 - ll.w;
    //@endif
    //@if SPOT
    lit += tex.rgb * spot_light(in.world, n, FLOOR_TRACK) * SPOT_GAIN;
    //@endif
    //@if LAMPS
    lit += tex.rgb * ll.rgb;
    //@endif
    let c = vec4<f32>(lit, base.a * in.params.z);
    return scene_fog(in.world, in.sky, c);
}

@fragment
fn fs_prelit_solid(in: Prelit,
    //@if MULTIVIEW
    @builtin(view_index) eye: u32,
    //@endif
) -> ScenePixel {
    //@if MULTIVIEW
    right_eye = eye == 1u;
    //@endif
    let c = sample_prelit(in);
    return scene_pixel(vec4<f32>(saturate(c.rgb), 1.0), in.clip.w);
}

@fragment
fn fs_prelit_a2c(in: Prelit,
    //@if MULTIVIEW
    @builtin(view_index) eye: u32,
    //@endif
) -> ScenePixel {
    //@if MULTIVIEW
    right_eye = eye == 1u;
    //@endif
    let c = sample_prelit(in);
    let a = c.a * BYTE;
    let cov = (a - in.params.y) / max(fwidth(a), MIN_DIV) + 0.5;
    return scene_pixel(vec4<f32>(saturate(c.rgb), select(1.0, saturate(cov), in.params.y > 0.0)), in.clip.w);
}

fn prelit_tested(in: Prelit) -> vec4<f32> {
    let c = sample_prelit(in);
    if in.params.y > 0.0 && c.a * BYTE < in.params.y { discard; }
    return saturate(c);
}

@fragment
fn fs_prelit_test(in: Prelit,
    //@if MULTIVIEW
    @builtin(view_index) eye: u32,
    //@endif
) -> ScenePixel {
    //@if MULTIVIEW
    right_eye = eye == 1u;
    //@endif
    return scene_pixel(vec4<f32>(prelit_tested(in).rgb, 1.0), in.clip.w);
}

@fragment
fn fs_prelit_blend(in: Prelit,
    //@if MULTIVIEW
    @builtin(view_index) eye: u32,
    //@endif
) -> ScenePixel {
    //@if MULTIVIEW
    right_eye = eye == 1u;
    //@endif
    return scene_pixel(prelit_tested(in), in.clip.w);
}
