//! FDT resource binding for the portable, IRQ-driven TMIO memory-card host.
use alloc::format;

use rdrive::{probe::OnProbeError, register::ProbeFdt};
use sdmmc_protocol::{
    rdif::{config::BlockConfig, device::BlockDevice},
    sdio::{SdMmcIrqHost, init::CardInitPreference, native::SdMmcCard},
};

use crate::block::ProbeFdtBlock;
crate::model_register!(
    name: "TMIO SD memory card", level: ProbeLevel::PostKernel, priority: ProbePriority::DEFAULT,
    probe_kinds: &[ProbeKind::Fdt { compatibles: &["nintendo,3ds-sdhc"], on_probe: probe }],
);
fn now_ms() -> u64 {
    axklib::time::monotonic_nanos() / 1_000_000
}
fn probe(probe: ProbeFdt<'_>) -> Result<(), OnProbeError> {
    let info = probe.info();
    let frequency = info
        .node
        .as_node()
        .get_property("clock-frequency")
        .and_then(|prop| prop.get_u32())
        .ok_or_else(|| OnProbeError::other("TMIO requires its input clock rate"))?;
    let reg = info
        .node
        .regs()
        .into_iter()
        .next()
        .ok_or_else(|| OnProbeError::other("TMIO register bank missing"))?;
    let size = usize::try_from(
        reg.size
            .ok_or_else(|| OnProbeError::other("TMIO register size missing"))?,
    )
    .map_err(|_| OnProbeError::other("TMIO register size exceeds address space"))?;
    let registers = axklib::mmio::ioremap_raw(reg.address.into(), size)
        .map_err(|error| OnProbeError::other(format!("TMIO map: {error:?}")))?;
    let dma = axklib::dma::device(dma_api::DmaDeviceInfo::new(
        dma_api::DmaDomainId::Direct,
        crate::binding_resolver::dma_coherency_from_fdt(info),
        dma_api::DmaConstraints::new(u32::MAX as u64),
    ));
    let node = info.node.as_node();
    let read_only = node.get_property("read-only").is_some();
    let blocks = if node.get_property("nintendo,multi-block-read").is_some() {
        tmio_host::MAX_READ_BLOCKS
    } else {
        1
    };
    let mut config = BlockConfig::dma("tmio-sd", 0, &dma)
        .with_max_blocks_per_request(1)
        .with_max_segment_size(512 * blocks as usize);
    // CMD18 is counted, but writes must remain single-sector CMD24.
    config.limits.max_read_blocks_per_request = core::num::NonZeroU32::new(blocks);
    config.device.read_only = read_only;
    let host = tmio_host::Tmio::new(registers, frequency, dma, now_ms)
        .map_err(|error| OnProbeError::other(format!("TMIO host: {error:?}")))?;
    let parts = host.into_parts();
    let mut card = SdMmcCard::new(parts.bus);
    card.set_sd_speed_selection_enabled(false);
    card.set_sd_uhs_selection_enabled(false);
    let device =
        BlockDevice::new_initializing(card, parts.irq, config, CardInitPreference::SdFirst);
    let irq = probe.register_block(device)?;
    log::info!(
        "TMIO SD registered, PIO read_blocks={blocks} write_blocks=1, irq={irq:?}; card \
         initialization pending"
    );
    Ok(())
}
