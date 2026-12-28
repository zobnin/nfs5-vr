//! Ask the runtime to create both Vulkan handles (XR_KHR_vulkan_enable2).
//! wgpu owns them after import. The runtime owns all swapchain images.
use anyhow::{ensure, Context, Result};
use ash::vk::{self, Handle};
use openxr as xr;
use std::sync::Arc;
use wgpu::hal::{self, api::Vulkan};

pub struct Bootstrap {
    pub instance: xr::Instance,
    pub system: xr::SystemId,
}

#[link(name = "android")]
unsafe extern "C" {
    fn android_get_device_api_level() -> i32;
}

impl Bootstrap {
    pub fn new() -> Result<Option<Self>> {
        if std::env::var("NFS5_VR").as_deref() != Ok("1") {
            return Ok(None);
        }
        // SDL_main sets ndk-context to the VM and a global activity reference before starting the game.
        let ctx = ndk_context::android_context();
        let platform = unsafe { xr::AndroidPlatformInfo::new(ctx.vm(), ctx.context()) };
        // The APK contains the SHA-256 pinned Khronos loader.
        let entry = unsafe { xr::Entry::load(&platform)? };
        let mut extensions = xr::ExtensionSet::default();
        extensions.khr_android_create_instance = true;
        extensions.khr_vulkan_enable2 = true;
        let available = entry.enumerate_extensions()?;
        extensions.fb_display_refresh_rate = available.fb_display_refresh_rate;
        extensions.ext_performance_settings = available.ext_performance_settings;
        extensions.khr_android_thread_settings = available.khr_android_thread_settings;
        let instance = entry.create_instance(
            &xr::ApplicationInfo {
                application_name: "NFS5 VR",
                application_version: 1,
                engine_name: "OpenUnleashed",
                engine_version: 400,
                api_version: xr::Version::new(1, 0, 0),
            },
            &extensions,
            &[],
            &platform,
        )?;
        let system = instance.system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)?;
        tracing::info!("OpenXR runtime {}", instance.properties()?.runtime_name);
        Ok(Some(Self { instance, system }))
    }

    pub fn adapter(
        &self,
        window: Arc<nfs_window::Window>,
    ) -> Result<(wgpu::Instance, wgpu::Surface<'static>, wgpu::Adapter)> {
        let requirements = self.instance.graphics_requirements::<xr::Vulkan>(self.system)?;
        let flags = wgpu::InstanceFlags::empty();
        // SAFETY: use the system Vulkan loader, the runtime-selected GPU and wgpu's
        // exact instance extensions. The HAL takes ownership of the VkInstance.
        unsafe {
            let entry = ash::Entry::load()?;
            let version = entry
                .try_enumerate_instance_version()?
                .unwrap_or(vk::API_VERSION_1_0)
                .min(vk::API_VERSION_1_3);
            let requested = xr::Version::new(vk::api_version_major(version) as _, vk::api_version_minor(version) as _, 0);
            ensure!(
                requested >= requirements.min_api_version_supported
                    && requested.major() <= requirements.max_api_version_supported.major(),
                "unsupported Vulkan API {requested}"
            );
            let ext = hal::vulkan::Instance::desired_extensions(&entry, version, flags)?;
            let names = ext.iter().map(|name| name.as_ptr()).collect::<Vec<_>>();
            let app = vk::ApplicationInfo::default()
                .application_name(c"NFS5 VR")
                .api_version(version);
            let info = vk::InstanceCreateInfo::default()
                .application_info(&app)
                .enabled_extension_names(&names);
            let raw = self
                .instance
                .create_vulkan_instance(
                    self.system,
                    std::mem::transmute::<vk::PFN_vkGetInstanceProcAddr, xr::sys::platform::VkGetInstanceProcAddr>(
                        entry.static_fn().get_instance_proc_addr,
                    ),
                    (&info as *const vk::InstanceCreateInfo).cast(),
                )?
                .map_err(vk::Result::from_raw)?;
            let instance = ash::Instance::load(entry.static_fn(), vk::Instance::from_raw(raw as _));
            let hal = hal::vulkan::Instance::from_raw(
                entry,
                instance,
                version,
                android_get_device_api_level() as _,
                None,
                ext,
                flags,
                Default::default(),
                false,
                None,
            )?;
            let gpu = self.instance.vulkan_graphics_device(self.system, raw)?;
            let gpu = hal
                .expose_adapter(vk::PhysicalDevice::from_raw(gpu as _))
                .context("OpenXR GPU unsupported by wgpu")?;
            let instance = wgpu::Instance::from_hal::<Vulkan>(hal);
            let adapter = instance.create_adapter_from_hal::<Vulkan>(gpu);
            // SDL retains its surface for Android window events. The headset owns presentation.
            let surface = instance.create_surface(window)?;
            Ok((instance, surface, adapter))
        }
    }

    pub fn device(&self, adapter: &wgpu::Adapter, desc: &wgpu::DeviceDescriptor<'_>) -> Result<(wgpu::Device, wgpu::Queue)> {
        // SAFETY: use the same adapter, capabilities and queue both to create and import the device.
        let open = unsafe {
            let a = adapter.as_hal::<Vulkan>().context("missing Vulkan adapter")?;
            let shared = a.shared_instance();
            let inst = shared.raw_instance();
            let gpu = a.raw_physical_device();
            let family = inst
                .get_physical_device_queue_family_properties(gpu)
                .iter()
                .position(|p| p.queue_flags.contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE))
                .context("no graphics/compute queue")? as u32;
            let q = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(family)
                .queue_priorities(&[1.0])];
            let extensions = a.required_device_extensions(desc.required_features);
            let names = extensions.iter().map(|s| s.as_ptr()).collect::<Vec<_>>();
            let mut features = a.physical_device_features(&extensions, desc.required_features);
            let info = features.add_to_device_create(
                vk::DeviceCreateInfo::default()
                    .queue_create_infos(&q)
                    .enabled_extension_names(&names),
            );
            let raw = self
                .instance
                .create_vulkan_device(
                    self.system,
                    std::mem::transmute::<vk::PFN_vkGetInstanceProcAddr, xr::sys::platform::VkGetInstanceProcAddr>(
                        shared.entry().static_fn().get_instance_proc_addr,
                    ),
                    gpu.as_raw() as _,
                    (&info as *const vk::DeviceCreateInfo).cast(),
                )?
                .map_err(vk::Result::from_raw)?;
            let handle = ash::Device::load(inst.fp_v1_0(), vk::Device::from_raw(raw as _));
            a.device_from_raw(
                handle,
                None,
                &extensions,
                desc.required_features,
                &desc.required_limits,
                &desc.memory_hints,
                family,
                0,
            )?
        };
        // Drop the HAL adapter guard before taking the wgpu adapter lock again.
        Ok(unsafe { adapter.create_device_from_hal::<Vulkan>(open, desc)? })
    }

    pub fn binding(&self, device: &wgpu::Device) -> Result<xr::vulkan::SessionCreateInfo> {
        let hal = unsafe { device.as_hal::<Vulkan>() }.context("missing Vulkan device")?;
        Ok(xr::vulkan::SessionCreateInfo {
            instance: hal.shared_instance().raw_instance().handle().as_raw() as _,
            physical_device: hal.raw_physical_device().as_raw() as _,
            device: hal.raw_device().handle().as_raw() as _,
            queue_family_index: hal.queue_family_index(),
            queue_index: hal.queue_index(),
        })
    }
}

pub fn import(device: &wgpu::Device, raw: u64, size: wgpu::Extent3d, format: wgpu::TextureFormat) -> Result<wgpu::Texture> {
    let descriptor = wgpu::TextureDescriptor {
        label: Some("XR colour"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    };
    // SAFETY: OpenXR supplied this VkImage on our device, with matching dimensions
    // and usage. A no-op callback keeps Vulkan from destroying the runtime's image.
    // The session waits for GPU work and drops the wrappers before the swapchain.
    unsafe {
        let image = device.as_hal::<Vulkan>().context("missing Vulkan device")?.texture_from_raw(
            vk::Image::from_raw(raw),
            &hal::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: descriptor.dimension,
                format,
                usage: wgpu::TextureUses::COLOR_TARGET,
                memory_flags: hal::MemoryFlags::empty(),
                view_formats: vec![],
            },
            Some(Box::new(|| {})),
            hal::vulkan::TextureMemory::External,
        );
        Ok(device.create_texture_from_hal::<Vulkan>(image, &descriptor, wgpu::TextureUses::UNINITIALIZED))
    }
}
