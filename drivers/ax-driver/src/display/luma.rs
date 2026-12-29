//! Native firmware scanout through the original RDIF display/FB interfaces.
//! No RAM shadow, periodic pixel copy, transpose buffer or frame comparison.
use alloc::{string::ToString, sync::Arc, vec, vec::Vec};
use core::{num::NonZeroUsize, ops::Range};

use dma_api::{DmaAddr, DmaConstraints, DmaDeviceInfo, DmaDomainId, DmaSegment};
use rdif_display::{
    Completion, CompletionStatus, DisplayController, DisplayError, DisplayEvent, DisplayState,
    Framebuffer, Mode, OutputId, OutputInfo, OutputKind, PixelFormat, ScanoutBuffer,
};
use rdif_gpu::{
    Backing, BufferDescriptor, BufferHandle, BusIdentity, CpuMapping, DriverVersion,
    GpuCapabilities, GpuDevice, GpuError, GpuIdentity,
};
use rdrive::{DriverGeneric, probe::OnProbeError, register::ProbeFdt};

use super::PlatformDeviceGpu;
use crate::{BindingInfo, mmio::iomap};

crate::model_register!(
    name: "Luma native framebuffer", level: ProbeLevel::PostKernel,
    priority: ProbePriority::DEFAULT,
    probe_kinds: &[ProbeKind::Fdt { compatibles: &["nintendo,luma-firm-framebuffer"], on_probe: probe }],
);

struct NativeBacking {
    physical: usize,
    address: usize,
    length: usize,
    segments: [DmaSegment; 1],
}
impl NativeBacking {
    fn valid(&self, range: Range<usize>) -> bool {
        range.start <= range.end && range.end <= self.length
    }
    fn read(&self, offset: usize, out: &mut [u8]) -> usize {
        if offset >= self.length {
            return 0;
        }
        let count = out.len().min(self.length - offset);
        let mut index = 0;
        while index < count {
            let address = self.address + offset + index;
            if address & 3 == 0 && count - index >= 4 {
                // SAFETY: the permanent device-owned Normal-NC mapping covers this aligned word.
                let word = unsafe { core::ptr::read_volatile(address as *const u32) };
                out[index..index + 4].copy_from_slice(&word.to_ne_bytes());
                index += 4;
            } else {
                // SAFETY: the checked remaining byte lies in the same retained mapping.
                out[index] = unsafe { core::ptr::read_volatile(address as *const u8) };
                index += 1;
            }
        }
        count
    }
    fn write(&self, offset: usize, input: &[u8]) -> Result<usize, GpuError> {
        if input.is_empty() {
            return Ok(0);
        }
        if offset >= self.length {
            return Err(GpuError::InvalidArgument);
        }
        let count = input.len().min(self.length - offset);
        let mut index = 0;
        while index < count {
            let address = self.address + offset + index;
            if address & 3 == 0 && count - index >= 4 {
                let bytes = &input[index..index + 4];
                let word = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                // SAFETY: checked, aligned device storage; no Rust reference aliases a user mmap.
                unsafe { core::ptr::write_volatile(address as *mut u32, word) };
                index += 4;
            } else {
                // SAFETY: checked prefix/tail bytes are inside the retained mapping.
                unsafe { core::ptr::write_volatile(address as *mut u8, input[index]) };
                index += 1;
            }
        }
        ax_cpu::barrier::data_sync_system();
        Ok(count)
    }
    fn clear(&self) {
        for offset in (0..self.length).step_by(4) {
            // SAFETY: page-aligned, page-sized retained VRAM; display only reads it.
            unsafe { core::ptr::write_volatile((self.address + offset) as *mut u32, 0) };
        }
        ax_cpu::barrier::data_sync_system();
    }
}
// SAFETY: probe exclusively reserves each live framebuffer in retained VRAM.
// Its page-aligned physical and CPU ranges are the same permanent Normal-NC
// allocation. PDC only reads storage; raw volatile accesses create no references
// conflicting with user mappings. All padding remains within display-owned VRAM.
unsafe impl Backing for NativeBacking {
    fn len(&self) -> usize {
        self.length
    }
    fn domain_id(&self) -> DmaDomainId {
        DmaDomainId::Direct
    }
    fn segments(&self) -> &[DmaSegment] {
        &self.segments
    }
    fn sync_for_device(&self, range: Range<usize>) -> Result<(), GpuError> {
        if !self.valid(range) {
            return Err(GpuError::InvalidArgument);
        }
        ax_cpu::barrier::data_sync_system();
        Ok(())
    }
    fn sync_for_cpu(&self, range: Range<usize>) -> Result<(), GpuError> {
        self.sync_for_device(range)
    }
    fn copy_to_cpu(&self, offset: usize, out: &mut [u8]) -> Result<usize, GpuError> {
        Ok(self.read(offset, out))
    }
    fn copy_from_cpu(&self, offset: usize, input: &[u8]) -> Result<usize, GpuError> {
        self.write(offset, input)
    }
    fn cpu_mapping(&self) -> Option<CpuMapping> {
        // SAFETY: the retained ranges and page padding are proven above and in probe.
        Some(unsafe { CpuMapping::new(self.physical as u64, self.address, self.length, 90) })
    }
}
struct LumaOutput {
    backing: Arc<NativeBacking>,
    mode: Mode,
    current: Option<DisplayState>,
}
struct LumaDisplay {
    outputs: Vec<LumaOutput>,
    pdc: Option<usize>,
}
fn pdc_read(base: usize, offset: usize) -> u32 {
    debug_assert!(offset < 0x200 && offset & 3 == 0);
    // SAFETY: probe retains the complete PDC0/PDC1 register mapping; private offsets are aligned.
    unsafe { core::ptr::read_volatile((base + offset) as *const u32) }
}
fn pdc_write(base: usize, offset: usize, value: u32) {
    debug_assert!(offset < 0x200 && offset & 3 == 0);
    // SAFETY: same exclusive registered display owner and retained register range.
    unsafe { core::ptr::write_volatile((base + offset) as *mut u32, value) };
}
fn probe(probe: ProbeFdt<'_>) -> Result<(), OnProbeError> {
    let (info, platform) = probe.into_parts();
    let top = someboot::console::luma_framebuffer::display_resources()
        .ok_or_else(|| OnProbeError::other("Luma retained resources unavailable"))?;
    let regs = info.node.regs();
    if regs.first().map(|r| r.address as usize) != Some(top.mailbox) {
        return Err(OnProbeError::other("Luma mailbox ownership mismatch"));
    }
    let pdc = if let Some(reg) = regs.get(2) {
        if reg.size.unwrap_or(0) < 0x200 || reg.address & 3 != 0 {
            return Err(OnProbeError::other("invalid PDC resource"));
        }
        Some(iomap(reg.address as usize, 0x200)?.as_ptr() as usize)
    } else {
        None
    };
    let resources: Vec<_> = (0..2)
        .filter_map(someboot::console::luma_framebuffer::display_resources_at)
        .collect();
    let mut occupied: Vec<Range<usize>> = Vec::new();
    for resource in &resources {
        let size = resource.width * resource.height * 3;
        for &address in &resource.buffers[..resource.count] {
            let physical = resource.vram_paddr + address - resource.vram_vaddr;
            occupied.push(physical..physical + size);
        }
    }
    let vram_end = top
        .vram_paddr
        .checked_add(top.vram_size)
        .ok_or_else(|| OnProbeError::other("VRAM resource overflow"))?;
    let mut outputs = Vec::new();
    for (index, resource) in resources.iter().enumerate() {
        let visible = resource.width * resource.height * 3;
        let length = (visible + 4095) & !4095;
        let mut physical = resource.buffers[..resource.count]
            .iter()
            .copied()
            .map(|address| resource.vram_paddr + address - resource.vram_vaddr)
            .find(|address| {
                address & 4095 == 0
                    && address
                        .checked_add(length)
                        .is_some_and(|end| end <= vram_end)
            });
        let mut fresh = false;
        if physical.is_none() && index != 0 && pdc.is_some() {
            // Only the bottom may move to unused VRAM before console handoff.
            // Top keeps an existing buffer that the early owner still updates.
            let mut candidate = (top.vram_paddr + 4095) & !4095;
            while candidate
                .checked_add(length)
                .is_some_and(|end| end <= vram_end)
            {
                if !occupied
                    .iter()
                    .any(|range| candidate < range.end && range.start < candidate + length)
                {
                    physical = Some(candidate);
                    fresh = true;
                    break;
                }
                candidate += 4096;
            }
        }
        let physical = physical.ok_or_else(|| {
            OnProbeError::other("native framebuffer requires a page-aligned owned VRAM span")
        })?;
        if pdc.is_none()
            && (resource.count != 1
                || physical != resource.vram_paddr + resource.buffers[0] - resource.vram_vaddr)
        {
            return Err(OnProbeError::other(
                "multiple firmware scanouts require a PDC resource",
            ));
        }
        let address = resource.vram_vaddr + physical - resource.vram_paddr;
        let backing = Arc::new(NativeBacking {
            physical,
            address,
            length,
            segments: [DmaSegment::new(
                DmaAddr::from(physical as u64),
                NonZeroUsize::new(length).unwrap(),
            )],
        });
        if fresh {
            backing.clear();
        }
        occupied.push(physical..physical + length);
        if let Some(pdc) = pdc {
            let bank = index * 0x100;
            if pdc_read(pdc, bank + 0x70) & 7 != 1 || pdc_read(pdc, bank + 0x90) != 720 {
                return Err(OnProbeError::other(
                    "native scanout is not RGB888 with 720-byte stride",
                ));
            }
            for offset in [0x68, 0x6c, 0x94, 0x98] {
                pdc_write(pdc, bank + offset, physical as u32);
            }
            ax_cpu::barrier::data_sync_system();
        }
        #[cfg(target_arch = "arm")]
        if index == 1 {
            someboot::boot_monitor::publish_bottom_scanout(physical as u32);
        }
        let mode = Mode {
            width: 240,
            height: resource.width as u32,
            refresh_millihz: 0,
        };
        let state = DisplayState {
            output: OutputId::new(index as u32),
            mode: Some(mode),
            framebuffer: Some(Framebuffer {
                buffer: ScanoutBuffer::Backing(backing.clone()),
                width: mode.width,
                height: mode.height,
                stride: 720,
                offset: 0,
                format: PixelFormat::Rgb888,
            }),
            damage: Vec::new(),
        };
        outputs.push(LumaOutput {
            backing,
            mode,
            current: Some(state),
        });
    }
    let dma = axklib::dma::device(DmaDeviceInfo::new(
        DmaDomainId::Direct,
        crate::binding_resolver::platform_default_dma_coherency(),
        DmaConstraints::new(u32::MAX as u64),
    ));
    platform.register_gpu_display_with_info(
        LumaDisplay { outputs, pdc },
        dma,
        BindingInfo::empty(),
    );
    log::info!(
        "Luma native VRAM adopted: direct fbdev, 720-byte stride, no shadow/transpose/present copy"
    );
    Ok(())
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
            description: "Native CPU-mapped scanout without presentation copies".to_string(),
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
            Completion::Pending(_) => Err(GpuError::InvalidHandle),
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
                "3DS top"
            } else {
                "3DS bottom"
            }
            .to_string(),
            kind: OutputKind::Internal,
            connected: true,
            physical_size_mm: None,
            modes: vec![output.mode],
            preferred_mode: Some(output.mode),
            formats: vec![PixelFormat::Rgb888],
        })
    }
    fn current_state(&self, id: OutputId) -> Result<Option<DisplayState>, DisplayError> {
        Ok(self
            .outputs
            .get(id.id() as usize)
            .ok_or(DisplayError::InvalidOutput)?
            .current
            .clone())
    }
    fn check(&self, state: &DisplayState) -> Result<(), DisplayError> {
        let output = self
            .outputs
            .get(state.output.id() as usize)
            .ok_or(DisplayError::InvalidOutput)?;
        let Some(fb) = &state.framebuffer else {
            return Ok(());
        };
        let ScanoutBuffer::Backing(backing) = &fb.buffer else {
            return Err(DisplayError::Unsupported);
        };
        let expected: Arc<dyn Backing> = output.backing.clone();
        if state.mode != Some(output.mode)
            || fb.width != 240
            || fb.height != output.mode.height
            || fb.stride != 720
            || fb.offset != 0
            || fb.format != PixelFormat::Rgb888
            || !Arc::ptr_eq(backing, &expected)
        {
            return Err(DisplayError::Unsupported);
        }
        for rect in &state.damage {
            if rect.x.checked_add(rect.width).is_none_or(|x| x > fb.width)
                || rect
                    .y
                    .checked_add(rect.height)
                    .is_none_or(|y| y > fb.height)
            {
                return Err(DisplayError::InvalidState);
            }
        }
        Ok(())
    }
    fn commit(&mut self, state: &DisplayState) -> Result<Completion, DisplayError> {
        self.check(state)?;
        let output = &mut self.outputs[state.output.id() as usize];
        if output
            .current
            .as_ref()
            .is_some_and(|old| old.framebuffer.is_some() == state.framebuffer.is_some())
        {
            return Ok(Completion::Complete);
        }

        if let Some(pdc) = self.pdc {
            let offset = state.output.id() as usize * 0x100 + 0x74;
            let control = pdc_read(pdc, offset);
            pdc_write(
                pdc,
                offset,
                if state.framebuffer.is_some() {
                    control | 1
                } else {
                    control & !1
                },
            );
        } else if state.framebuffer.is_none() {
            output.backing.clear();
        }
        ax_cpu::barrier::data_sync_system();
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
