//! Stereo race frames share the draw list and render pass. Both projections
//! still transform each model in f64 before uploading, including cockpit meshes.
use super::*;
#[cfg(feature = "quest")]
use crate::quest_pose::View;
use std::num::NonZeroU32;

pub(super) fn features(adapter: &wgpu::Adapter) -> wgpu::Features {
    let need = wgpu::Features::MULTIVIEW | wgpu::Features::MULTISAMPLE_ARRAY;
    if crate::quest_active()
        && adapter.get_info().backend == wgpu::Backend::Vulkan
        && adapter.features().contains(need)
        && adapter.limits().max_multiview_view_count >= 2
        && std::env::var("NFS5_MULTIVIEW").as_deref() != Ok("0")
    {
        need
    } else {
        wgpu::Features::empty()
    }
}

pub(super) fn mask(enabled: bool) -> Option<NonZeroU32> {
    NonZeroU32::new(if enabled { 0b11 } else { 0 })
}

impl Core {
    /// Only the tracked race pass. Depth-reading effects and the low-resolution
    /// lamp pass expect the original depth encoding.
    pub(super) fn reverse_z(&self) -> bool {
        #[cfg(feature = "quest")]
        return self.eye.is_some() && self.stereo_compatible() && self.supports_reversed_depth();
        #[cfg(not(feature = "quest"))]
        false
    }

    /// The rear view can reuse the stereo index stream, material rules and
    /// culling optimizations. Its own attachment and projection stay mono.
    pub(super) fn quest_mesh_pass(&self) -> bool {
        #[cfg(feature = "quest")]
        return self.is_multiview() || (self.modes.no_reflections && !self.env.building
            && self.eye.is_none() && self.stereo.is_some() && self.stereo_compatible());
        #[cfg(not(feature = "quest"))]
        false
    }

    pub(super) fn is_multiview(&self) -> bool {
        #[cfg(feature = "quest")]
        return self.stereo.as_ref().is_some_and(|s| s.right.is_some());
        #[cfg(not(feature = "quest"))]
        false
    }
}

#[cfg(feature = "quest")]
pub(super) struct Stereo {
    pub(super) layout: wgpu::PipelineLayout,
    pub(super) objects: wgpu::BindGroup,
    pub(super) matrices: wgpu::Buffer,
    pub(super) batches: quest_batch::Stream,
    pub(super) right: Option<View>,
    depth: Option<wgpu::TextureView>,
    pub(super) prelit: bool,
    pub(super) track_lights: bool,
    pub(super) cull: bool,
}

#[cfg(feature = "quest")]
impl Stereo {
    fn new(core: &mut Core) -> Self {
        let device = &core.device;
        let storage = |binding, visibility, min| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(min),
            },
            count: None,
        };
        let object_layout = crate::gfx::bgl(
            device,
            "stereo objects",
            &[
                storage(
                    0,
                    wgpu::ShaderStages::VERTEX_FRAGMENT,
                    size_of::<ObjectUniform>() as u64,
                ),
                storage(
                    1,
                    wgpu::ShaderStages::VERTEX,
                    size_of::<glam::Mat4>() as u64,
                ),
            ],
        );
        let layout = crate::gfx::pipeline_layout(
            device,
            "stereo mesh",
            &[
                &core.layouts.globals,
                &object_layout,
                &core.layouts.sky,
                &core.layouts.material,
            ],
        );
        let matrices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("right eye clip transforms"),
            size: MAX_OBJECTS * size_of::<glam::Mat4>() as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let objects = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stereo objects"),
            layout: &object_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: core.object_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: matrices.as_entire_binding(),
                },
            ],
        });
        Self {
            layout,
            objects,
            matrices,
            batches: quest_batch::Stream::new(device, &mut core.res.buffer_serial),
            right: None,
            depth: None,
            prelit: std::env::var("NFS5_PRELIT").as_deref() != Ok("0"),
            track_lights: std::env::var("NFS5_TRACK_LIGHTS").as_deref() != Ok("0"),
            cull: cull_enabled(),
        }
    }
}

#[cfg(feature = "quest")]
impl Core {
    pub(super) fn supports_reversed_depth(&self) -> bool {
        self.enhancements.level(crate::E23) < crate::classes::LAMP_LOW_LEVEL
    }

    pub(super) fn prepare_stereo(&mut self) -> bool {
        if !self
            .device
            .features()
            .contains(wgpu::Features::MULTIVIEW | wgpu::Features::MULTISAMPLE_ARRAY)
        {
            return false;
        }
        if self.stereo.is_none() {
            self.stereo = Some(Stereo::new(self));
        }
        true
    }

    pub(super) fn stereo_compatible(&self) -> bool {
        // Sampled single-layer depth, separate colour passes and post effects
        // still need independent targets. Keep the normal path for these.
        self.modes.gamma == 1.0
            && ![
                crate::E7,
                crate::E9,
                crate::E12,
                crate::E14,
                crate::E35,
                crate::E50,
            ]
            .into_iter()
            .any(|e| self.enhancements.is_on(e))
    }

    pub(super) fn encode_pair(
        &mut self,
        scene: &Scene,
        eyes: [View; 2],
        tex: &wgpu::Texture,
        layers: &[wgpu::TextureView; 2],
        depth: &wgpu::TextureView,
    ) {
        let multiview = self.stereo_compatible() && scene.lens_probe.is_none() && self.prepare_stereo();
        crate::quest_trace::change(|f| {
            f.multiview = multiview;
            f.width = tex.width();
            f.height = tex.height();
            f.samples = self.enh_samples(false);
        });
        if !multiview {
            for (index, (eye, layer)) in eyes.into_iter().zip(layers).enumerate() {
                crate::quest_trace::change(|f| f.left_eye = index == 0);
                self.encode_eye(scene, eye, tex, layer, depth);
            }
            return;
        }
        let (width, height) = (tex.width(), tex.height());
        let samples = self.enh_samples(false);
        let state = self.stereo.as_mut().unwrap();
        // With MSAA the existing multisampled depth attachment is used.
        let z = if samples == 1 {
            if state
                .depth
                .as_ref()
                .is_none_or(|v| v.texture().size() != tex.size())
            {
                state.depth = Some(
                    self.device
                        .create_texture(&wgpu::TextureDescriptor {
                            label: Some("stereo depth"),
                            size: tex.size(),
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: DEPTH_FORMAT,
                            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                            view_formats: &[],
                        })
                        .create_view(&Default::default()),
                );
            }
            state.depth.clone().unwrap()
        } else {
            depth.clone()
        };
        static LOG: std::sync::Once = std::sync::Once::new();
        LOG.call_once(|| tracing::info!(width, height, samples, "Quest multiview stereo pass"));
        let target = tex.create_view(&Default::default());
        self.eye = Some(View {
            lens_source: false,
            ..eyes[0]
        });
        state.right = Some(eyes[1]);
        self.encode_with_gamma(
            scene,
            &eyes[0].camera,
            FrameOut {
                view: &target,
                tex,
                depth: &z,
                can_copy: false,
                width,
                height,
                aspect: self.aspect(),
            },
        );
        self.stereo.as_mut().unwrap().right = None;
        self.eye = None;
    }
}

// The track variant can add masked headlights and street lights to baked
// lighting. Keep the general shader for car receivers, projectors, reflections,
// probes, effects and the reduced-resolution lamp path.
#[cfg(feature = "quest")]
pub(super) fn prelit(o: &ObjectUniform, var: fill::ItemVariant, lights: bool, decal: bool, track_lights: bool) -> bool {
    (var.0 & !12 == 0)
        && (!lights || var.0 & 12 == 0 || (track_lights && o.soft[2] > crate::classes::RECV_CAR + 0.5))
        && o.lit_a[3] > 0.5
        && o.refl[2] <= 0.5
        && o.env_mix[0] <= 0.0
        && o.sky_on[0] <= 0.5
        && o.sky_on[3] <= 0.5
        && o.shadow_on[0] <= 0.5
        && (!decal || o.shadow_on[1] == 0.0)
}

#[cfg(feature = "quest")]
pub(super) fn cull_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("NFS5_CULL").as_deref() != Ok("0"))
}

// Map the mirror scissor to the full clip rectangle for rejection only.
// The actual projection, viewport and rear-view texture stay unchanged.
#[cfg(feature = "quest")]
pub(super) fn mirror_clip(vp: glam::Mat4, size: [u32; 2], rect: [u32; 4]) -> glam::Mat4 {
    let [width, height] = size.map(|n| n as f32);
    let [x, y, w, h] = rect.map(|n| n as f32);
    // WGPU pixel Y points down. Keep an extra pixel for MSAA and rounding.
    let mut crop = glam::Mat4::IDENTITY;
    crop.x_axis.x = width / (w + 2.0);
    crop.y_axis.y = height / (h + 2.0);
    crop.w_axis.x = (width - 2.0 * x - w) / (w + 2.0);
    crop.w_axis.y = (2.0 * y + h - height) / (h + 2.0);
    crop * vp
}

// Transform the six clip planes into mesh space. Both the box and the sphere
// enclose all uploaded vertices, even under mirrored or nonuniform scaling.
// A narrow road strip can miss a plane while its sphere still crosses it.
#[cfg(feature = "quest")]
pub(super) fn outside_views(
    views: &[glam::Mat4],
    model: glam::Mat4,
    bounds: ([f32; 3], f32),
    half: [f32; 3],
) -> bool {
    let center = glam::Vec3::from(bounds.0).extend(1.0);
    // Dynamic allocations only have the padded sphere until their first write.
    // A cube enclosing that sphere cannot tighten the rejection test.
    let half = if half == [0.; 3] { glam::Vec3::splat(bounds.1) } else { glam::Vec3::from(half) };
    !views.is_empty() && views.iter().all(|vp| {
        let clip = *vp * model;
        let [x, y, z, w] = clip.transpose().to_cols_array_2d().map(glam::Vec4::from);
        [w + x, w - x, w + y, w - y, z, w - z]
            .into_iter()
            .any(|plane| {
                let d = plane.dot(center);
                if d >= 0.0 {
                    return false;
                }
                let normal = plane.truncate();
                let length = normal.length();
                let radius = (bounds.1 * length).min(normal.abs().dot(half));
                d < -radius - 0.02 * length - 0.001
            })
    })
}

#[cfg(all(test, feature = "quest"))]
mod tests {
    use super::*;
    use glam::{Mat4, Vec3};
    #[test]
    fn keep_mesh_visible_to_either_eye() {
        let views = [Mat4::IDENTITY, Mat4::from_translation(Vec3::X * -0.1)];
        let bounds = ([0.0; 3], 0.05);
        let outside_both = |views: &[Mat4; 2], model, bounds| outside_views(views, model, bounds, [0.05; 3]);
        let at = |x, z| Mat4::from_translation(Vec3::new(x, 0.0, z));
        assert!(!outside_both(&views, at(1.13, 0.5), bounds));
        assert!(outside_both(&views, at(1.3, 0.5), bounds));
        assert!(outside_both(&views, at(0., -1.0), bounds));
        assert!(!outside_both(
            &views,
            at(1.3, 0.5) * Mat4::from_scale(Vec3::new(-6., 1., 1.)),
            bounds
        ));
    }

    #[test]
    fn thin_mesh_at_a_view_edge_uses_its_real_width() {
        let views = [Mat4::IDENTITY];
        let bounds = ([0.; 3], 10.1);
        let half = [0.1, 10., 0.1];
        let side = Mat4::from_translation(Vec3::new(1.3, 0., 0.5));
        assert!(outside_views(&views, side, bounds, half));
        assert!(!outside_views(&views, side, bounds, [0.; 3]));
        assert!(!outside_views(&views, side * Mat4::from_rotation_z(1.0), bounds, half));
        assert!(!outside_views(&[], side, bounds, half));
    }

    #[test]
    fn mirror_scissor_keeps_top_left_and_its_filtering_margin() {
        let views = [mirror_clip(Mat4::IDENTITY, [960, 336], [0, 0, 480, 168])];
        let culled = |x, y| outside_views(&views, Mat4::from_translation(Vec3::new(x, y, 0.5)), ([0.; 3], 0.1), [0.05; 3]);
        assert!(!culled(-0.5, 0.5));
        assert!(culled(0.5, 0.5));
        assert!(culled(-0.5, -0.5));
        assert!(!culled(0.05, -0.05));
    }

    #[test]
    fn dynamic_lights_require_a_plain_track_receiver() {
        use bytemuck::Zeroable;
        let mut o = ObjectUniform::zeroed();
        o.lit_a[3] = 1.;
        for bits in [4, 8, 12] {
            let v = fill::ItemVariant(bits);
            o.soft[2] = 1.;
            assert!(!prelit(&o, v, true, false, true));
            o.soft[2] = 2.;
            assert!(prelit(&o, v, true, false, true));
            assert!(!prelit(&o, v, true, false, false));
            for extra in [1, 2, 16, 32] {
                assert!(!prelit(&o, fill::ItemVariant(bits | extra), true, false, true));
            }
        }
    }

    #[test]
    fn prelit_never_omits_material_effects() {
        use bytemuck::Zeroable;
        let mut o = ObjectUniform::zeroed();
        o.lit_a = [1.; 4];
        assert!(prelit(&o, fill::ItemVariant(0), true, true, false));
        for bit in [1, 2, 4, 8] {
            assert!(!prelit(&o, fill::ItemVariant(bit), true, true, false));
        }
        o.shadow_on[1] = 1.0;
        assert!(!prelit(&o, fill::ItemVariant(0), false, true, false));
        o.shadow_on[1] = 0.0;
        o.refl[2] = 1.0;
        assert!(!prelit(&o, fill::ItemVariant(0), false, false, false));
    }
}

#[cfg(feature = "quest")]
impl Core {
    /// Fixed stereo still only. No display timing, simulation, readback or
    /// reflection updates inside the measured batches. Alternate order to
    /// reduce the effect of clock ramp-up. The GPU is drained at both ends.
    pub(super) fn bench_pair(
        &mut self,
        scene: &Scene,
        eyes: [View; 2],
        tex: &wgpu::Texture,
        layers: &[wgpu::TextureView; 2],
        depth: &wgpu::TextureView,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.stereo_compatible() && scene.lens_probe.is_none() && self.prepare_stereo(),
            "stereo benchmark requires a multiview-compatible scene"
        );
        // Diagnostic A/B keeps multiview active for both variants. Alternate
        // only the specialization, preserving regular prelit materials.
        let light_test = std::env::var("NFS5_BENCH_TRACK_LIGHTS").as_deref() == Ok("1");
        let saved = self.stereo.as_ref().unwrap().track_lights;
        let run = |core: &mut Self, stereo: bool| {
            if light_test {
                core.stereo.as_mut().unwrap().track_lights = stereo;
            }
            if stereo || light_test {
                core.encode_pair(scene, eyes, tex, layers, depth);
            } else {
                for (eye, layer) in eyes.into_iter().zip(layers) {
                    core.encode_eye(scene, eye, tex, layer, depth);
                }
            }
        };
        for stereo in [true, false] {
            run(self, stereo);
        }
        let warmup = std::time::Instant::now();
        while self.bench_pipelines_pending() != 0 {
            anyhow::ensure!(
                warmup.elapsed().as_secs() < 90,
                "stereo benchmark shader warmup timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        const PAIRS: usize = 24;
        for (batch, stereo) in [false, true, true, false, true, false, false, true]
            .into_iter()
            .enumerate()
        {
            for _ in 0..4 {
                run(self, stereo);
            }
            self.device.poll(wgpu::PollType::wait_indefinitely())?;
            let start = std::time::Instant::now();
            for _ in 0..PAIRS {
                run(self, stereo);
            }
            self.device.poll(wgpu::PollType::wait_indefinitely())?;
            let ms = start.elapsed().as_secs_f64() * 1000.0 / PAIRS as f64;
            tracing::info!(
                batch,
                stereo,
                light_test,
                ms,
                pairs = PAIRS,
                width = tex.width(),
                height = tex.height(),
                "Quest fixed stereo benchmark"
            );
        }
        self.stereo.as_mut().unwrap().track_lights = saved;
        Ok(())
    }
}
