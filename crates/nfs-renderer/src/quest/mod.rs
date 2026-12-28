//! The stereo race uses the normal game scene, two Vulkan array layers, one OpenXR frame.
mod touch;
mod vulkan;

use super::Camera;
use crate::quest_pose::{Eye, Panel, Seat, View};
use anyhow::{ensure, Context, Result};
use glam::{Quat, Vec3};
use openxr as xr;
pub use touch::Input;
pub(crate) use vulkan::Bootstrap;

const STEREO: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;
const OPAQUE: xr::EnvironmentBlendMode = xr::EnvironmentBlendMode::OPAQUE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Menu,
    Race,
    Replay,
    Photo,
}

struct Image {
    texture: wgpu::Texture,
    layers: [wgpu::TextureView; 2],
}

struct Frame {
    time: xr::Time,
    views: [xr::View; 2],
    projected: Option<[View; 2]>,
    panel: Panel,
}

struct Target {
    images: Vec<Image>,
    chain: xr::Swapchain<xr::Vulkan>,
    rect: xr::Rect2Di,
    depth: wgpu::TextureView,
}
impl Target {
    fn new(device: &wgpu::Device, session: &xr::Session<xr::Vulkan>, (width, height): (u32, u32)) -> Result<Self> {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 2,
        };
        let rect = xr::Rect2Di {
            offset: xr::Offset2Di { x: 0, y: 0 },
            extent: xr::Extent2Di {
                width: width as _,
                height: height as _,
            },
        };
        let format = ash::vk::Format::R8G8B8A8_UNORM.as_raw() as u32;
        let formats = session.enumerate_swapchain_formats()?;
        ensure!(formats.contains(&format), "Quest requires RGBA8, runtime formats {formats:?}");
        let chain = session.create_swapchain(&xr::SwapchainCreateInfo {
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT,
            format,
            sample_count: 1,
            width,
            height,
            face_count: 1,
            array_size: 2,
            mip_count: 1,
        })?;
        let depth = crate::gpu::Core::make_depth_sized(device, width, height);
        let mut images = Vec::new();
        for image in chain.enumerate_images()? {
            let texture = vulkan::import(device, image, size, wgpu::TextureFormat::Rgba8Unorm)?;
            let layers = [0, 1].map(|i| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: i,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            });
            images.push(Image { texture, layers });
        }
        tracing::info!("Quest stereo {width}x{height} per eye, {} swapchain images", images.len());
        Ok(Self {
            images,
            chain,
            rect,
            depth,
        })
    }
}

pub(crate) struct Race {
    target: Target,
    pub(crate) modes: crate::QuestModes,
    pub(crate) clock: crate::quest_display::FrameClock,
    rate_request: crate::quest_display::Rate,
    session: xr::Session<xr::Vulkan>,
    space: xr::Space,
    stream: xr::FrameStream<xr::Vulkan>,
    waiter: xr::FrameWaiter,
    touch: touch::Touch,
    running: bool,
    focused: bool,
    frame: Option<Frame>,
    seat: Option<Seat>,
    fixed_ai_driver: bool,
    mode: ViewMode,
    submitted: bool,
    waiting: Option<&'static str>,
    device: wgpu::Device,
}

fn eye(view: xr::View) -> Eye {
    let q = view.pose.orientation;
    let p = view.pose.position;
    let f = view.fov;
    Eye {
        position: Vec3::new(p.x, p.y, p.z),
        orientation: Quat::from_xyzw(q.x, q.y, q.z, q.w).normalize(),
        tangents: [f.angle_left, f.angle_right, f.angle_down, f.angle_up].map(f32::tan),
    }
}

impl Race {
    pub(crate) fn eye_size(&self) -> (u32, u32) {
        (self.target.rect.extent.width as u32, self.target.rect.extent.height as u32)
    }

    pub fn new(boot: Bootstrap, device: &wgpu::Device) -> Result<Self> {
        let views = boot.instance.enumerate_view_configuration_views(boot.system, STEREO)?;
        ensure!(views.len() == 2, "expected two headset views");
        // Both eyes must fit one array. The runtime recommendation is the XR
        // preset and the fallback when the panel size cannot be used.
        let width = views[0].recommended_image_rect_width;
        let height = views[0].recommended_image_rect_height;
        ensure!(
            views
                .iter()
                .all(|v| v.recommended_image_rect_width == width && v.recommended_image_rect_height == height),
            "asymmetric eye sizes require separate swapchains"
        );
        // SAFETY: Vulkan was created through this runtime. Race retains the device
        // until all session resources have been destroyed.
        let (session, waiter, stream) = unsafe {
            boot.instance
                .create_session::<xr::Vulkan>(boot.system, &boot.binding(device)?)?
        };
        let touch = touch::Touch::new(&session)?;
        let space = session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY)?;
        let model = std::env::var("NFS5_HEADSET").unwrap_or_default();
        let rates = if session.instance().exts().fb_display_refresh_rate.is_some() {
            session.enumerate_display_refresh_rates().unwrap_or_default()
        } else {
            Vec::new()
        };
        let max = views.iter().fold((u32::MAX, u32::MAX), |(w, h), v| {
            (w.min(v.max_image_rect_width), h.min(v.max_image_rect_height))
        });
        let modes = crate::QuestModes::new(&model, (width, height), max, &rates);
        tracing::info!(model, ?modes, ?max, "Quest display modes");
        let target = Target::new(device, &session, modes.native).or_else(|err| {
            tracing::warn!(%err, "Could not allocate the native eye targets, using OpenXR recommendation");
            Target::new(device, &session, modes.recommended)
        })?;
        let fixed_ai_driver = std::env::var("NFS5_AI_FORWARD").as_deref() == Ok("1")
            && std::env::var("NFS_AUTOPILOT").as_deref() == Ok("ai")
            && std::env::var("NFS_ARGS").is_ok_and(|args| args.split_whitespace().any(|s| s == "--follow"));
        if fixed_ai_driver {
            tracing::info!("Quest fixed AI cockpit enabled");
        }
        Ok(Self {
            fixed_ai_driver,
            target,
            modes,
            clock: Default::default(),
            rate_request: Default::default(),
            session,
            space,
            stream,
            waiter,
            touch,
            running: false,
            focused: false,
            frame: None,
            seat: None,
            mode: ViewMode::Race,
            submitted: false,
            waiting: None,
            device: device.clone(),
        })
    }

    fn configure(&mut self, requested: &mut crate::QuestDisplay) {
        let selected = self.modes.resolve(*requested);
        if selected.size != self.eye_size() {
            // Between frames, after closing any abandoned frame. Retain the
            // current swapchain until its replacement is complete.
            match Target::new(&self.device, &self.session, selected.size) {
                Ok(next) => {
                    let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
                    let mut old = std::mem::replace(&mut self.target, next);
                    old.images.clear();
                    let _ = self.device.poll(wgpu::PollType::Poll);
                    self.clock = Default::default();
                    self.submitted = false;
                }
                Err(err) => {
                    tracing::warn!(%err, size=?self.eye_size(), "Keeping the previous Quest eye targets");
                }
            }
        }
        requested.confirm_size(self.modes.native, self.eye_size());
        if self.focused {
            requested.hz = if self.modes.rates.len() > 1 {
                self.rate_request.apply(selected.hz, |hz| {
                    let result = self.session.request_display_refresh_rate(hz as f32);
                    match result {
                        Ok(()) => {
                            tracing::info!(request_hz=hz, current_hz=?self.session.get_display_refresh_rate().ok(), "Quest display rate");
                            true
                        }
                        Err(err) => {
                            tracing::warn!(%err, request_hz=hz, "Quest refresh rate request failed");
                            false
                        }
                    }
                }, || {
                    let hz = self.session.get_display_refresh_rate().ok()?.round() as u32;
                    (hz != 0 && self.modes.rates.contains(&hz)).then_some(hz)
                })
            } else {
                0
            };
        }
    }

    pub fn pulse(&mut self, hands: [f32; 2], ms: u32, impact: bool) {
        if self.focused && self.mode == ViewMode::Race {
            self.touch.pulse(&self.session, hands, ms, impact);
        }
    }

    pub fn stop_feedback(&mut self) {
        self.touch.stop_feedback(&self.session);
    }

    pub fn begin(&mut self, mode: ViewMode, aspect: f32, settings: &mut crate::QuestDisplay) -> Result<Input> {
        if mode != self.mode {
            self.clock = Default::default();
            let leaving_photo = self.mode == ViewMode::Photo;
            self.mode = mode;
            self.submitted = false;
            // Keep the driver's recenter point when opening or closing the photo panel.
            if !matches!(mode, ViewMode::Photo) && !leaving_photo {
                self.seat = None;
            }
            self.touch.deactivate(&self.session);
            tracing::info!(?mode, "Quest view transition");
        }
        if let Some(frame) = self.frame.take() {
            // A redraw interrupted by a game state change still owes the compositor an end.
            self.stream.end(frame.time, OPAQUE, &[])?;
        }
        let mut events = xr::EventDataBuffer::new();
        while let Some(event) = self.session.instance().poll_event(&mut events)? {
            match event {
                xr::Event::SessionStateChanged(e) => {
                    self.focused = e.state() == xr::SessionState::FOCUSED;
                    if !self.focused {
                        self.clock = Default::default();
                        self.rate_request = Default::default();
                        self.touch.deactivate(&self.session);
                    }
                    if e.state() == xr::SessionState::READY {
                        self.seat = None;
                        self.submitted = false;
                        self.waiting = None;
                    }
                    tracing::info!("Quest {:?}", e.state());
                    match e.state() {
                        xr::SessionState::READY => {
                            self.session.begin(STEREO)?;
                            // The Quest race loop submits both eyes on this thread. Register
                            // it again whenever the runtime starts a new session interval.
                            if let Some(threads) = &self.session.instance().exts().khr_android_thread_settings {
                                // SAFETY: gettid identifies the calling Android thread. The
                                // extension belongs to this live session's instance.
                                let result = unsafe {
                                    (threads.set_android_application_thread)(
                                        self.session.as_raw(),
                                        xr::sys::AndroidThreadTypeKHR::RENDERER_MAIN,
                                        libc::gettid() as u32,
                                    )
                                };
                                if result != xr::sys::Result::SUCCESS {
                                    tracing::warn!(?result, "Quest render thread registration failed");
                                } else {
                                    tracing::info!("Quest render thread registered");
                                }
                            }
                            if let Some(perf) = &self.session.instance().exts().ext_performance_settings {
                                for domain in [xr::PerfSettingsDomainEXT::GPU, xr::PerfSettingsDomainEXT::CPU] {
                                    // SAFETY: the session has started and owns this extension.
                                    let result = unsafe {
                                        (perf.perf_settings_set_performance_level)(
                                            self.session.as_raw(), domain, xr::PerfSettingsLevelEXT::SUSTAINED_HIGH,
                                        )
                                    };
                                    if result != xr::sys::Result::SUCCESS {
                                        tracing::warn!(?domain, ?result, "Quest sustained performance request failed");
                                    }
                                }
                            }
                            self.running = true;
                        }
                        xr::SessionState::STOPPING => {
                            self.session.end()?;
                            self.running = false;
                        }
                        xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => {
                            return Ok(Input {
                                exit: true,
                                ..Default::default()
                            })
                        }
                        _ => {}
                    }
                }
                xr::Event::DisplayRefreshRateChangedFB(e) => {
                    tracing::info!(hz = e.to_display_refresh_rate(), "Quest display rate changed");
                }
                xr::Event::InstanceLossPending(_) => {
                    return Ok(Input {
                        exit: true,
                        ..Default::default()
                    })
                }
                xr::Event::ReferenceSpaceChangePending(_) => self.seat = None,
                _ => {}
            }
        }
        if !self.running {
            std::thread::sleep(std::time::Duration::from_millis(8));
            return Ok(Input::default());
        }
        self.configure(settings);
        let start = crate::quest_trace::timer();
        let state = self.waiter.wait()?;
        if let Some(t) = start {
            crate::quest_trace::change(|f| {
                f.xr_wait_us = t.elapsed().as_micros() as u64;
                f.xr_ns = state.predicted_display_time.as_nanos();
                f.period_ns = state.predicted_display_period.as_nanos();
                f.focused = self.focused;
            });
        }
        self.stream.begin()?;
        let time = state.predicted_display_time;
        if !state.should_render {
            self.clock = Default::default();
            self.wait_for("runtime render request");
            self.stream.end(time, OPAQUE, &[])?;
            return Ok(Input::default());
        }
        let result = self.locate(time, aspect);
        if self.focused && self.frame.is_some() {
            self.clock.begin(time.as_nanos(), state.predicted_display_period.as_nanos());
        } else {
            self.clock = Default::default();
        }
        if self.frame.is_none() {
            self.stream.end(time, OPAQUE, &[])?;
        }
        result
    }

    fn wait_for(&mut self, reason: &'static str) {
        if self.waiting != Some(reason) {
            tracing::info!(reason, "Quest frame waiting");
            self.waiting = Some(reason);
        }
    }

    fn submitted_layer(&mut self, layer: &'static str) {
        if !self.submitted || self.waiting.is_some() {
            tracing::info!(layer, "Quest layer submitted");
            if layer == "stereo race" {
                let target = &self.target.images[0].texture;
                tracing::info!(width=target.width(), height=target.height(), layers=target.depth_or_array_layers(), rect=?self.eye_size(), "Quest submitted eye textures");
            }
            self.submitted = true;
            self.waiting = None;
        }
    }

    fn locate(&mut self, time: xr::Time, aspect: f32) -> Result<Input> {
        let (flags, views) = self.session.locate_views(STEREO, time, &self.space)?;
        if !flags.contains(xr::ViewStateFlags::POSITION_VALID | xr::ViewStateFlags::ORIENTATION_VALID) {
            self.wait_for("valid tracked views");
            return Ok(Input::default());
        }
        let views: [xr::View; 2] = views.try_into().ok().context("expected two eye poses")?;
        let seat = self.seat.get_or_insert_with(|| Seat::recenter(views.map(eye)));
        let mut panel = seat.panel(aspect);
        let input = if self.focused {
            self.touch
                .sample(&self.session, &self.space, time, self.mode, panel)?
        } else {
            Input::default()
        };
        if input.recenter {
            *seat = Seat::recenter(views.map(eye));
            panel = seat.panel(aspect);
        }
        self.frame = Some(Frame {
            time,
            views,
            projected: None,
            panel,
        });
        Ok(input)
    }

    pub fn camera(&mut self, origin: Vec3, body: Quat, far: f32, aspect: f32, mirror: bool) -> Option<Camera> {
        let frame = self.frame.as_mut()?;
        // Change only the race camera. Keep the real XR views for submission
        // and the tracked recenter point for panels, controller rays and replays.
        let eyes = frame.views.map(eye);
        let seat = if self.fixed_ai_driver && self.mode == ViewMode::Race {
            Seat::fixed_driver(eyes)
        } else {
            self.seat?
        };
        let pair = seat.project(eyes, origin, body, far, aspect, mirror);
        frame.projected = Some(pair.views);
        Some(pair.centre)
    }

    pub(crate) fn projected_views(&self) -> Option<[View; 2]> {
        self.frame.as_ref()?.projected
    }

    pub fn sun_point(&self, centre: Vec3) -> Option<[f32; 2]> {
        self.frame.as_ref()?.projected?[0].sun_point(centre)
    }

    pub fn has_frame(&self) -> bool {
        self.frame.is_some()
    }

    pub fn present(
        &mut self,
        draw: impl FnOnce(&wgpu::Texture, &[wgpu::TextureView; 2], &wgpu::TextureView, Option<[View; 2]>),
    ) -> Result<()> {
        let Some(frame) = self.frame.take() else { return Ok(()) };
        let submit = (|| -> Result<()> {
            let start = crate::quest_trace::timer();
            let index = self.target.chain.acquire_image()? as usize;
            self.target.chain.wait_image(xr::Duration::INFINITE)?;
            if let Some(t) = start {
                crate::quest_trace::change(|f| f.acquire_us = t.elapsed().as_micros() as u64);
            }
            let image = &self.target.images[index];
            draw(&image.texture, &image.layers, &self.target.depth, frame.projected);
            // wgpu submits the stereo frame to the graphics queue supplied to xrCreateSession.
            self.target.chain.release_image()?;
            Ok(())
        })();
        if let Err(error) = submit {
            let _ = self.stream.end(frame.time, OPAQUE, &[]);
            return Err(error);
        }
        if frame.projected.is_none() {
            let p = frame.panel.position;
            let q = frame.panel.orientation;
            let [width, height] = frame.panel.size;
            let panel = xr::CompositionLayerQuad::new()
                .space(&self.space)
                .eye_visibility(xr::EyeVisibility::BOTH)
                .sub_image(
                    xr::SwapchainSubImage::new()
                        .swapchain(&self.target.chain)
                        .image_array_index(0)
                        .image_rect(self.target.rect),
                )
                .pose(xr::Posef {
                    orientation: xr::Quaternionf {
                        x: q.x,
                        y: q.y,
                        z: q.z,
                        w: q.w,
                    },
                    position: xr::Vector3f { x: p.x, y: p.y, z: p.z },
                })
                .size(xr::Extent2Df { width, height });
            self.stream.end(frame.time, OPAQUE, &[&panel])?;
            if self.focused && self.mode == ViewMode::Replay {
                self.clock.submitted(std::time::Instant::now());
            }
            self.submitted_layer(match self.mode {
                ViewMode::Replay => "replay quad",
                ViewMode::Photo => "photo quad",
                _ => "menu quad",
            });
            return Ok(());
        }
        let projection = [0, 1].map(|i| {
            xr::CompositionLayerProjectionView::new()
                .pose(frame.views[i].pose)
                .fov(frame.views[i].fov)
                .sub_image(
                    xr::SwapchainSubImage::new()
                        .swapchain(&self.target.chain)
                        .image_array_index(i as u32)
                        .image_rect(self.target.rect),
                )
        });
        let start = crate::quest_trace::timer();
        self.stream.end(
            frame.time,
            OPAQUE,
            &[&xr::CompositionLayerProjection::new().space(&self.space).views(&projection)],
        )?;
        if let Some(t) = start {
            crate::quest_trace::change(|f| {
                f.end_us = t.elapsed().as_micros() as u64;
                f.presented = true;
            });
        }
        if self.focused {
            self.clock.submitted(std::time::Instant::now());
        }
        self.submitted_layer("stereo race");
        Ok(())
    }
}

impl Drop for Race {
    fn drop(&mut self) {
        self.stop_feedback();
        if let Some(frame) = self.frame.take() {
            let _ = self.stream.end(frame.time, OPAQUE, &[]);
        }
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        self.target.images.clear();
        let _ = self.device.poll(wgpu::PollType::Poll);
    }
}
