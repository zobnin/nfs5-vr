//! E13 for tracked LDR views. Keep the MSAA scene pass shared and resolve
//! colour normally. At 4x the scene also resolves a byte of coverage per
//! pixel. Other sample counts and independent eyes use depth directly.
use super::{stereo, Core};
use crate::{gfx, quest_pose::View, Shafts};
use wgpu::{TextureFormat, TextureView, TextureViewDimension};

const MASK: TextureFormat = TextureFormat::R8Unorm;

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub(super) struct Params {
    // Screen point, gain, depth of the cockpit cut in this eye.
    sun: [[f32; 4]; 2],
    // RGB and direction of the depth test (+1 for ordinary Z).
    colour: [f32; 4],
}

fn project(eye: View, sun: Shafts, gain: f32, reversed: bool) -> [f32; 4] {
    let Some(s) = sun.for_view(eye.view_projection(reversed)) else { return [0.0; 4] };
    let cut = crate::shafts::cut_depth(eye.camera.near, eye.camera.far);
    [s.uv[0], s.uv[1], gain * s.strength, if reversed { 1.0 - cut } else { cut }]
}

#[derive(Clone)]
pub(super) struct Coverage {
    samples: TextureView,
    pub(super) resolved: TextureView,
    visible: bool,
}

impl Coverage {
    pub(super) fn attachment(&self, main: bool) -> wgpu::RenderPassColorAttachment<'_> {
        wgpu::RenderPassColorAttachment {
            view: &self.samples,
            resolve_target: (main && self.visible).then_some(&self.resolved),
            depth_slice: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Discard,
            },
        }
    }
}

impl Core {
    // R8Unorm guarantees 4x resolve. Do not limit the scene's sample count
    // when another MSAA level is available or selected.
    pub(super) fn shaft_mask_enabled(&self, samples: u32) -> bool {
        samples == 4 && self.enhancements.is_on(crate::E13)
    }

    pub(super) fn shaft_coverage(&mut self, target: &wgpu::Texture, visible: bool) -> Coverage {
        let size = target.size();
        let mask = self.quest_shafts.coverage.get(size, || {
            let make = |sample_count, usage| {
                self.device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("Quest sun coverage"),
                        size,
                        mip_level_count: 1,
                        sample_count,
                        dimension: wgpu::TextureDimension::D2,
                        format: MASK,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            Coverage {
                // wgpu restricts TRANSIENT_ATTACHMENT to a single layer.
                // Discard both layers of the MSAA attachment after resolve.
                samples: make(4, wgpu::TextureUsages::empty()),
                resolved: make(1, wgpu::TextureUsages::TEXTURE_BINDING),
                visible,
            }
        });
        Coverage { visible, ..mask.clone() }
    }

    pub(super) fn tracked_shafts(&self, sun: Shafts) -> Option<Params> {
        let left = self.eye?;
        let right = self.stereo.as_ref().and_then(|s| s.right).unwrap_or(left);
        let reversed = self.reverse_z();
        let gain = crate::shaft_strength(self.enhancements.level(crate::E13));
        let points = [left, right].map(|eye| project(eye, sun, gain, reversed));
        if points.iter().all(|p| p[2] == 0.0) {
            return None;
        }
        let [r, g, b] = sun.tint;
        Some(Params { sun: points, colour: [r, g, b, if reversed { -1.0 } else { 1.0 }] })
    }

    /// Allocate the mask and compile the three pipelines with the first
    /// daytime frame, even if the sun starts out behind the driver.
    pub(super) fn prepare_tracked_shafts(&mut self, depth: &TextureView, format: TextureFormat) {
        let multiview = self.is_multiview();
        let key = (depth.clone(), format, multiview);
        self.quest_shafts.passes.get(key, || Passes::new(&self.device, depth, format, multiview));
    }

    pub(super) fn draw_tracked_shafts(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        params: Params,
        depth: &TextureView,
        target: &TextureView,
        format: TextureFormat,
    ) {
        let multiview = self.is_multiview();
        let key = (depth.clone(), format, multiview);
        let state = self.quest_shafts.passes.get(key, || Passes::new(&self.device, depth, format, multiview));
        gfx::belt_write(&mut self.belt, encoder, &state.uniform, bytemuck::bytes_of(&params));
        let mut draw = |label, out, pipe, input: Option<&wgpu::BindGroup>, load| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: out,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: gfx::load_or_clear(load), store: wgpu::StoreOp::Store },
                })],
                multiview_mask: stereo::mask(multiview),
                timestamp_writes: crate::prof::rp(label),
                ..Default::default()
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &state.scene, &[]);
            if let Some(bg) = input {
                pass.set_bind_group(1, bg, &[]);
            }
            pass.draw(0..3, 0..1);
        };
        draw("Quest sky mask", &state.sky.view, &state.mask, None, false);
        draw("Quest sun rays", &state.rays.view, &state.scatter, Some(&state.sky.input), false);
        draw("Quest sun composite", target, &state.composite, Some(&state.rays.input), true);
    }
}

#[derive(Default)]
pub(super) struct Cache {
    coverage: gfx::Keyed<wgpu::Extent3d, Coverage>,
    passes: gfx::Keyed<(TextureView, TextureFormat, bool), Passes>,
}

struct Image {
    view: TextureView,
    input: wgpu::BindGroup,
}

struct Passes {
    uniform: wgpu::Buffer,
    scene: wgpu::BindGroup,
    sky: Image,
    rays: Image,
    mask: wgpu::RenderPipeline,
    scatter: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
}

fn source(coverage: bool, ms: bool, stereo: bool) -> String {
    let read = if coverage { COVERAGE_READ } else { DEPTH_READ };
    let mut source = format!("{read}\n{}", include_str!("quest_shafts.wgsl"));
    if !ms {
        // textureLoad's last argument is sample 0 or mip 0 respectively.
        source = source.replace("texture_depth_multisampled_2d", "texture_depth_2d");
    }
    if !stereo {
        source = source.replace(", @builtin(view_index) eye: u32", "");
        source.insert_str(0, "const eye: u32 = 0u;\n");
    }
    source
}

impl Passes {
    fn new(device: &wgpu::Device, depth: &TextureView, format: TextureFormat, stereo: bool) -> Self {
        let z = depth.texture();
        let ms = z.sample_count() > 1;
        let coverage = z.format() == MASK;
        let shader = gfx::wgsl_module(device, "Quest shafts", &source(coverage, ms, stereo));
        let params = gfx::bgl_uniform(0, wgpu::ShaderStages::FRAGMENT);
        let (globals, scene);
        let uniform = gfx::uniform_buf::<Params>(device, "Quest sun");
        if coverage {
            globals = gfx::bgl(device, "Quest sun", &[params, gfx::bgl_float_array(1, true)]);
            scene = gfx::bind_group(device, "Quest sun", &globals, &[gfx::bg_buf(0, &uniform), gfx::bg_view(1, depth)]);
        } else {
            globals = gfx::bgl(device, "Quest sun", &[params, gfx::bgl_depth(1, ms), gfx::bgl_depth(2, ms)]);
            // There is no multisampled depth-array binding in WGSL.
            let layer = |i| {
                z.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(TextureViewDimension::D2),
                    base_array_layer: i,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            };
            scene = gfx::bind_group(
                device,
                "Quest sun",
                &globals,
                &[gfx::bg_buf(0, &uniform), gfx::bg_view(1, &layer(0)), gfx::bg_view(2, &layer(u32::from(stereo)))],
            );
        }
        let image = gfx::bgl(
            device,
            "Quest sun image",
            &[gfx::bgl_float_array(0, true), gfx::bgl_sampler(1, wgpu::SamplerBindingType::Filtering)],
        );
        let sampler = gfx::linear_clamp_sampler(device, Some("Quest shafts"));
        let make_image = |label, div| {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: z.width().div_ceil(div),
                    height: z.height().div_ceil(div),
                    depth_or_array_layers: if stereo { 2 } else { 1 },
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: MASK,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let array = tex.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(TextureViewDimension::D2Array),
                ..Default::default()
            });
            Image {
                view: tex.create_view(&Default::default()),
                input: gfx::tex_sampler_bg(device, label, &image, &array, &sampler),
            }
        };
        let make = |name, layout, fmt, blend| {
            gfx::Fullscreen::new(name, layout, &shader).fs(name).build_for_views(
                device,
                &[gfx::target(fmt, blend)],
                stereo::mask(stereo),
            )
        };
        let first = gfx::pipeline_layout(device, "Quest sky mask", &[&globals]);
        let rest = gfx::pipeline_layout(device, "Quest sun rays", &[&globals, &image]);
        // Screen blend rolls off on bright LDR surfaces. Preserve swapchain alpha.
        let blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::OneMinusDst,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        Self {
            uniform,
            scene,
            sky: make_image("Quest sky mask", 4),
            rays: make_image("Quest sun rays", 6),
            mask: make("sky_mask", &first, MASK, None),
            scatter: make("sun_rays", &rest, MASK, None),
            composite: make("sun_composite", &rest, format, Some(blend)),
        }
    }
}

// Resolve averages coverage over samples. Track pixels are 128/255,
// sky is zero and the near cockpit is one.
const COVERAGE_READ: &str = r#"
@group(0) @binding(1) var coverage: texture_2d_array<f32>;
fn screen_size() -> vec2<u32> { return textureDimensions(coverage); }
fn sky_fraction(p: vec2<i32>, layer: u32) -> f32 {
    return max(0.0, 1.0 - 2.0 * textureLoad(coverage, p, layer, 0).r);
}
fn cockpit(p: vec2<i32>, layer: u32) -> bool {
    return textureLoad(coverage, p, layer, 0).r > 0.51;
}
"#;

const DEPTH_READ: &str = r#"
@group(0) @binding(1) var left_z: texture_depth_multisampled_2d;
@group(0) @binding(2) var right_z: texture_depth_multisampled_2d;
fn depth(p: vec2<i32>, layer: u32) -> f32 {
    if layer == 0u { return textureLoad(left_z, p, 0); }
    return textureLoad(right_z, p, 0);
}

fn screen_size() -> vec2<u32> { return textureDimensions(left_z); }
fn sky_fraction(p: vec2<i32>, layer: u32) -> f32 {
    let clear = select(1.0, 0.0, u.colour.w < 0.0);
    return select(0.0, 1.0, depth(p, layer) == clear);
}
fn cockpit(p: vec2<i32>, layer: u32) -> bool {
    return (depth(p, layer) - u.sun[layer].w) * u.colour.w < 0.0;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quest_pose::{Eye, Seat};
    use glam::{Quat, Vec3};

    #[test]
    fn sun_tracks_the_disc_and_uses_the_correct_cockpit_cut_in_each_eye() {
        let eyes = [-1.0, 1.0].map(|s| Eye {
            position: Vec3::new(s * 0.032, 1.6, 0.0),
            orientation: Quat::IDENTITY,
            tangents: [-1.0 + s * 0.1, 1.0 + s * 0.1, -0.85, 1.15],
        });
        let seat = Seat::recenter(eyes);
        let moved = eyes.map(|e| Eye { orientation: Quat::from_rotation_z(0.26) * Quat::from_rotation_y(0.1), ..e });
        let centre = Vec3::new(10.0, 40.0, 400.0);
        let sun = Shafts { centre: Some(centre), uv: [0.0; 2], strength: 1.0, tint: [1.0; 3] };
        let pair = seat.project(moved, Vec3::ZERO, Quat::IDENTITY, 700.0, 1.0, false);
        assert_ne!(pair.views[0].sun_point(centre), pair.views[1].sun_point(centre));
        for eye in pair.views {
            let [x, y] = eye.sun_point(centre).unwrap();
            for reversed in [false, true] {
                let [u, v, gain, cut] = project(eye, sun, 0.8, reversed);
                assert!((u - x / 640.0).abs() < 1e-6 && (v - y / 480.0).abs() < 1e-6);
                assert_eq!(gain, 0.8);
                let forward = (eye.camera.target - eye.camera.position).normalize();
                let z = |metres| eye.view_projection(reversed).project_point3(eye.camera.position + forward * metres).z;
                assert_eq!(z(1.49) > cut, reversed);
                assert_eq!(z(1.51) < cut, reversed);
                for hidden in [-centre, Vec3::X * 400.0 + Vec3::Z] {
                    assert_eq!(project(eye, Shafts { centre: Some(hidden), ..sun }, 0.8, reversed)[2], 0.0);
                }
            }
        }
    }

    #[test]
    fn validate_resolved_mask_and_all_depth_variants() {
        for (mask, ms, pair) in [
            (true, false, true),
            (false, true, true),
            (false, false, true),
            (false, true, false),
            (false, false, false),
        ] {
            let src = source(mask, ms, pair);
            assert_eq!(src.contains("@builtin(view_index)"), pair);
            let module = naga::front::wgsl::parse_str(&src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&src)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&module)
                .unwrap();
        }
    }
}
