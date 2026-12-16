//! Luma's retained RGB8 scanout behind the original display-only GPU interface.
use alloc::{string::ToString, vec, vec::Vec};

use ax_sync::PreemptIrqSaveGuard;
use dma_api::{DmaConstraints, DmaDeviceInfo, DmaDomainId};
use rdif_display::{
    Completion, CompletionStatus, DisplayController, DisplayError, DisplayEvent, DisplayState,
    Mode, OutputId, OutputInfo, OutputKind, PixelFormat, ScanoutBuffer,
};
use rdif_gpu::{
    Backing, BufferDescriptor, BufferHandle, BusIdentity, DriverVersion, GpuCapabilities,
    GpuDevice, GpuError, GpuIdentity,
};
use rdrive::{DriverGeneric, probe::OnProbeError, register::ProbeFdt};

use super::PlatformDeviceGpu;
use crate::BindingInfo;

crate::model_register!(
    name: "Luma retained framebuffer", level: ProbeLevel::PostKernel,
    priority: ProbePriority::DEFAULT,
    probe_kinds: &[ProbeKind::Fdt { compatibles: &["nintendo,luma-firm-framebuffer"], on_probe: probe }],
);
struct LumaDisplay {
    resources: someboot::console::luma_framebuffer::DisplayResources,
    current: Option<DisplayState>,
    staging: Vec<u8>,
    previous: Vec<u8>,
    cache_valid: bool,
}
fn probe(probe: ProbeFdt<'_>) -> Result<(), OnProbeError> {
    let (info, platform) = probe.into_parts();
    let resources = someboot::console::luma_framebuffer::display_resources()
        .ok_or_else(|| OnProbeError::other("Luma early display resources are unavailable"))?;
    if info.node.regs().first().map(|reg| reg.address as usize) != Some(resources.mailbox) {
        return Err(OnProbeError::other(
            "Luma display does not match the retained boot owner",
        ));
    }
    let size = resources
        .width
        .checked_mul(resources.height)
        .and_then(|n| n.checked_mul(3))
        .ok_or_else(|| OnProbeError::other("Luma framebuffer size overflow"))?;
    let dma = axklib::dma::device(DmaDeviceInfo::new(
        DmaDomainId::Direct,
        crate::binding_resolver::platform_default_dma_coherency(),
        DmaConstraints::new(u32::MAX as u64),
    ));
    platform.register_gpu_display_with_info(
        LumaDisplay {
            resources,
            current: None,
            staging: vec![0; size],
            previous: vec![0; size],
            cache_valid: false,
        },
        dma,
        BindingInfo::empty(),
    );
    log::info!("Luma framebuffer registered through rdif-display (fixed RGB888, CPU presentation)");
    Ok(())
}
impl LumaDisplay {
    fn mode(&self) -> Mode {
        Mode {
            width: self.resources.width as u32,
            height: self.resources.height as u32,
            refresh_millihz: 0,
        }
    }
    fn present(&mut self) {
        let width = self.resources.width;
        let height = self.resources.height;
        let stride = width * 3;
        let runtime_owns = someboot::console::luma_framebuffer::runtime_owns_display();
        for y in 0..height {
            let row = y * stride..(y + 1) * stride;
            if self.cache_valid
                && runtime_owns
                && self.staging[row.clone()] == self.previous[row.clone()]
            {
                continue;
            }
            // The boot console shares only the preparation interval. On this
            // single-CPU backend IRQ exclusion prevents concurrent VRAM stores;
            // after handoff this display driver is the sole physical writer.
            let _guard = PreemptIrqSaveGuard::new();
            for x in 0..width {
                let source = y * stride + x * 3;
                let target = (x * height + height - 1 - y) * 3;
                for &base in &self.resources.buffers[..self.resources.count] {
                    for channel in 0..3 {
                        // SAFETY: the boot owner validated and permanently mapped
                        // every buffer. Checked fixed geometry bounds this pixel.
                        unsafe {
                            core::ptr::write_volatile(
                                (base + target + channel) as *mut u8,
                                self.staging[source + channel],
                            );
                        }
                    }
                }
            }
        }
        self.previous.copy_from_slice(&self.staging);
        self.cache_valid = runtime_owns;
    }
}
impl DriverGeneric for LumaDisplay {
    fn name(&self) -> &str {
        "luma-framebuffer"
    }
}
impl GpuDevice for LumaDisplay {
    fn identity(&self) -> GpuIdentity {
        GpuIdentity {
            driver_name: "luma-framebuffer".to_string(),
            device_name: "luma-framebuffer0".to_string(),
            driver_version: DriverVersion {
                major: 0,
                minor: 1,
                patch: 0,
            },
            description: "Fixed firmware scanout with CPU presentation".to_string(),
            bus: BusIdentity::Platform {
                name: "luma-framebuffer".to_string(),
                compatible: Some("nintendo,luma-firm-framebuffer".to_string()),
            },
            modalias: None,
        }
    }
    fn capabilities(&self) -> GpuCapabilities {
        GpuCapabilities {
            dma_domain: DmaDomainId::Direct,
            supports_image_2d: false,
            supports_3d: false,
            supports_blob: false,
            supports_context_init: false,
        }
    }
    fn create_buffer(
        &mut self,
        _desc: BufferDescriptor,
        _backing: alloc::sync::Arc<dyn Backing>,
    ) -> Result<BufferHandle, GpuError> {
        Err(GpuError::Unsupported)
    }
    fn buffer_backing(
        &self,
        _buffer: BufferHandle,
    ) -> Result<Option<alloc::sync::Arc<dyn Backing>>, GpuError> {
        Err(GpuError::InvalidHandle)
    }
    fn release_buffer(&mut self, _buffer: BufferHandle) -> Result<Completion, GpuError> {
        Err(GpuError::InvalidHandle)
    }
    fn completion_status(&mut self, completion: Completion) -> Result<CompletionStatus, GpuError> {
        match completion {
            Completion::Complete => Ok(CompletionStatus::Complete),
            _ => Err(GpuError::InvalidHandle),
        }
    }
}
impl DisplayController for LumaDisplay {
    fn output_count(&self) -> u32 {
        1
    }
    fn output(&self, id: OutputId) -> Result<OutputInfo, DisplayError> {
        if id.id() != 0 {
            return Err(DisplayError::InvalidOutput);
        }
        Ok(OutputInfo {
            id,
            name: "3DS top screen".to_string(),
            kind: OutputKind::Internal,
            connected: true,
            physical_size_mm: None,
            modes: vec![self.mode()],
            preferred_mode: Some(self.mode()),
            formats: vec![PixelFormat::Rgb888],
        })
    }
    fn current_state(&self, id: OutputId) -> Result<Option<DisplayState>, DisplayError> {
        if id.id() != 0 {
            return Err(DisplayError::InvalidOutput);
        }
        Ok(self.current.clone())
    }
    fn check(&self, state: &DisplayState) -> Result<(), DisplayError> {
        if state.output.id() != 0 {
            return Err(DisplayError::InvalidOutput);
        }
        let Some(framebuffer) = &state.framebuffer else {
            return Ok(());
        };
        if state.mode != Some(self.mode())
            || framebuffer.width != self.mode().width
            || framebuffer.height != self.mode().height
            || framebuffer.stride as usize != self.resources.width * 3
            || framebuffer.offset != 0
            || framebuffer.format != PixelFormat::Rgb888
        {
            return Err(DisplayError::Unsupported);
        }
        let ScanoutBuffer::Backing(backing) = &framebuffer.buffer else {
            return Err(DisplayError::Unsupported);
        };
        if backing.domain_id() != DmaDomainId::Direct || backing.len() < self.staging.len() {
            return Err(DisplayError::InvalidState);
        }
        for damage in &state.damage {
            if damage
                .x
                .checked_add(damage.width)
                .is_none_or(|end| end > framebuffer.width)
                || damage
                    .y
                    .checked_add(damage.height)
                    .is_none_or(|end| end > framebuffer.height)
            {
                return Err(DisplayError::InvalidState);
            }
        }
        Ok(())
    }
    fn commit(&mut self, state: &DisplayState) -> Result<Completion, DisplayError> {
        self.check(state)?;
        if let Some(framebuffer) = &state.framebuffer {
            let ScanoutBuffer::Backing(backing) = &framebuffer.buffer else {
                return Err(DisplayError::Unsupported);
            };
            // Stage the complete CPU snapshot before the first hardware write:
            // an unsupported copy or short read leaves the previous scanout intact.
            let count = backing.copy_to_cpu(0, &mut self.staging)?;
            if count != self.staging.len() {
                return Err(DisplayError::InvalidState);
            }
        } else {
            self.staging.fill(0);
        }
        self.present();
        self.current = Some(state.clone());
        Ok(Completion::Complete)
    }
    fn commit_status(&mut self, completion: Completion) -> Result<CompletionStatus, DisplayError> {
        self.completion_status(completion)
            .map_err(DisplayError::from)
    }
    fn poll_event(&mut self) -> Option<DisplayEvent> {
        None
    }
}
