//! Luma's retained RGB8 scanout behind the original display-only GPU interface.
use alloc::{string::ToString, vec, vec::Vec};
use core::num::NonZeroU64;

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
struct LumaOutput {
    resources: someboot::console::luma_framebuffer::DisplayResources,
    current: Option<DisplayState>,
    staging: Vec<u8>,
    previous: Vec<u8>,
    rotated: Vec<u8>,
    cache_valid: bool,
}
struct LumaDisplay {
    outputs: Vec<LumaOutput>,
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
    let mut outputs = Vec::new();
    for index in 0..2 {
        let Some(resources) = someboot::console::luma_framebuffer::display_resources_at(index)
        else {
            continue;
        };
        let size = resources
            .width
            .checked_mul(resources.height)
            .and_then(|n| n.checked_mul(3))
            .ok_or_else(|| OnProbeError::other("Luma framebuffer size overflow"))?;
        outputs.push(LumaOutput {
            resources,
            current: None,
            staging: vec![0; size],
            previous: vec![0; size],
            rotated: vec![0; size],
            cache_valid: false,
        });
    }
    let dma = axklib::dma::device(DmaDeviceInfo::new(
        DmaDomainId::Direct,
        crate::binding_resolver::platform_default_dma_coherency(),
        DmaConstraints::new(u32::MAX as u64),
    ));
    platform.register_gpu_display_with_info(LumaDisplay { outputs }, dma, BindingInfo::empty());
    log::info!("Luma framebuffer registered through rdif-display (fixed RGB888, CPU presentation)");
    Ok(())
}
impl LumaOutput {
    fn mode(&self) -> Mode {
        Mode {
            width: self.resources.width as u32,
            height: self.resources.height as u32,
            refresh_millihz: 0,
        }
    }
    fn present(&mut self, runtime_owns: bool) {
        let width = self.resources.width;
        let height = self.resources.height;
        let stride = width * 3;
        // Top stays with the fast early renderer until an explicit handoff.
        // Bottom is independently owned by this display device.
        if !runtime_owns {
            return;
        }
        // An unchanged logical frame needs no transpose, VRAM traffic, or cache
        // copy. The shared fbdev refresh task can still observe userspace mmap.
        if self.cache_valid && runtime_owns && self.staging == self.previous {
            return;
        }
        for x in 0..width {
            for native_y in 0..height {
                let source = (height - 1 - native_y) * stride + x * 3;
                let target = (x * height + native_y) * 3;
                self.rotated[target..target + 3].copy_from_slice(&self.staging[source..source + 3]);
            }
            // A physical column is contiguous in the native scanout layout.
            // Limit IRQ exclusion to one column, retaining early-writer exclusion
            // before handoff. Runtime owns all physical buffers after retirement.
            let _guard = PreemptIrqSaveGuard::new();
            for native_y in (0..height).step_by(4) {
                let target = (x * height + native_y) * 3;
                let source_y = height - native_y - 4;
                let changed = !self.cache_valid
                    || !runtime_owns
                    || (0..4).any(|dy| {
                        let source = (source_y + dy) * stride + x * 3;
                        self.staging[source..source + 3] != self.previous[source..source + 3]
                    });
                if !changed {
                    continue;
                }
                for &base in &self.resources.buffers[..self.resources.count] {
                    let pixels = &self.rotated[target..target + 12];
                    if (base + target) & 3 == 0 {
                        for (index, bytes) in pixels.chunks_exact(4).enumerate() {
                            let value =
                                u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                            // SAFETY: retained buffers cover fixed 400x240 RGB8;
                            // aligned words lie inside this validated 12-byte run.
                            // No Rust references to device memory are created.
                            unsafe {
                                core::ptr::write_volatile(
                                    (base + target + index * 4) as *mut u32,
                                    value,
                                );
                            }
                        }
                    } else {
                        for (index, &value) in pixels.iter().enumerate() {
                            // SAFETY: byte stores support unaligned firmware buffers.
                            unsafe {
                                core::ptr::write_volatile(
                                    (base + target + index) as *mut u8,
                                    value,
                                );
                            }
                        }
                    }
                }
            }
        }
        // Publish all physical stores before reporting synchronous completion.
        // This ARM-only adapter retains the CPU backend's D-cache-off contract.
        ax_cpu::barrier::data_sync_system();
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
            Completion::Pending(fence) if fence.get() == 1 => {
                if self
                    .outputs
                    .first()
                    .is_some_and(|output| output.cache_valid)
                {
                    Ok(CompletionStatus::Complete)
                } else {
                    Ok(CompletionStatus::Pending)
                }
            }
            _ => Err(GpuError::InvalidHandle),
        }
    }
}
impl DisplayController for LumaDisplay {
    fn output_count(&self) -> u32 {
        self.outputs.len() as u32
    }
    fn output(&self, id: OutputId) -> Result<OutputInfo, DisplayError> {
        let output = self
            .outputs
            .get(id.id() as usize)
            .ok_or(DisplayError::InvalidOutput)?;
        Ok(OutputInfo {
            id,
            name: if id.id() == 0 {
                "3DS top screen"
            } else {
                "3DS bottom screen"
            }
            .to_string(),
            kind: OutputKind::Internal,
            connected: true,
            physical_size_mm: None,
            modes: vec![output.mode()],
            preferred_mode: Some(output.mode()),
            formats: vec![PixelFormat::Rgb888],
        })
    }
    fn current_state(&self, id: OutputId) -> Result<Option<DisplayState>, DisplayError> {
        let output = self
            .outputs
            .get(id.id() as usize)
            .ok_or(DisplayError::InvalidOutput)?;
        Ok(output.current.clone())
    }
    fn check(&self, state: &DisplayState) -> Result<(), DisplayError> {
        let output = self
            .outputs
            .get(state.output.id() as usize)
            .ok_or(DisplayError::InvalidOutput)?;
        let Some(framebuffer) = &state.framebuffer else {
            return Ok(());
        };
        if state.mode != Some(output.mode())
            || framebuffer.width != output.mode().width
            || framebuffer.height != output.mode().height
            || framebuffer.stride as usize != output.resources.width * 3
            || framebuffer.offset != 0
            || framebuffer.format != PixelFormat::Rgb888
        {
            return Err(DisplayError::Unsupported);
        }
        let ScanoutBuffer::Backing(backing) = &framebuffer.buffer else {
            return Err(DisplayError::Unsupported);
        };
        if backing.domain_id() != DmaDomainId::Direct || backing.len() < output.staging.len() {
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
        let output = &mut self.outputs[state.output.id() as usize];
        if state.output.id() == 0 && !someboot::console::luma_framebuffer::runtime_owns_display() {
            // The one-way console handoff owns this deferred presentation.
            // Retain only the prepared state, without a full-frame CPU snapshot
            // every refresh tick. The single token stays pending until the first
            // actual top-screen presentation, which subsumes deferred refreshes.
            output.current = Some(state.clone());
            return Ok(Completion::Pending(NonZeroU64::new(1).unwrap()));
        }

        if let Some(framebuffer) = &state.framebuffer {
            let ScanoutBuffer::Backing(backing) = &framebuffer.buffer else {
                return Err(DisplayError::Unsupported);
            };
            // Stage the complete CPU snapshot before the first hardware write:
            // an unsupported copy or short read leaves the previous scanout intact.
            let count = backing.copy_to_cpu(0, &mut output.staging)?;
            if count != output.staging.len() {
                return Err(DisplayError::InvalidState);
            }
        } else {
            output.staging.fill(0);
        }
        output.present(
            state.output.id() != 0 || someboot::console::luma_framebuffer::runtime_owns_display(),
        );
        output.current = Some(state.clone());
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
