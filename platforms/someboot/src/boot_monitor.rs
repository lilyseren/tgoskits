//! Optional independent board observer. Absence is explicit through `available`.
//! Board display notifications publish a physical scanout, never a kernel pointer.

#[cfg(target_arch = "arm")]
mod backend {
    use core::{
        ptr,
        sync::atomic::{AtomicUsize, Ordering},
    };

    use crate::ArchTrait;

    static BASE: AtomicUsize = AtomicUsize::new(0);
    const MAGIC: u32 = 0x3147_4d42;
    const GENERATION: usize = 20;

    fn read(base: usize, word: usize) -> u32 {
        // SAFETY: only the validated, permanent Device page reaches this helper;
        // every private word index is aligned and within its 1024 words.
        unsafe { ptr::read_volatile((base as *const u32).add(word)) }
    }
    fn write(base: usize, word: usize, value: u32) {
        // SAFETY: same page proof; ARM11 owns these words. No references are
        // created over memory concurrently observed by the independent ARM9.
        unsafe { ptr::write_volatile((base as *mut u32).add(word), value) };
    }
    pub(super) fn initialize() {
        assert!(!ax_cpu::interrupt::irqs_enabled());
        let fdt = crate::fdt::fdt_base().expect("monitor resource requires FDT");
        let resource = crate::fdt::resource::find_enabled_node(&fdt, |node, buses| {
            if !node
                .compatibles()
                .any(|c| c == "nintendo,3ds-boot-monitor-v1")
            {
                return None;
            }
            let reg = node.reg()?.next()?;
            assert_eq!(reg.size, Some(4096), "monitor must own exactly one page");
            crate::fdt::resource::translate_resource(buses, reg.address, 4096)
        });
        let Some(physical) = resource else { return };
        let physical = usize::try_from(physical).expect("monitor address exceeds ARM32");
        assert_eq!(physical & 4095, 0);
        let base = crate::arch::Arch::ioremap_device(physical, 4096)
            .expect("monitor page must be excluded from FDT RAM") as usize;
        assert_eq!(read(base, 0), MAGIC, "ARM9 monitor handshake missing");
        assert_eq!(read(base, 1), 1, "unsupported ARM9 monitor version");
        assert_eq!(read(base, 19) & 5, 0, "ARM9 MPU/D-cache must be disabled");
        assert_eq!(
            BASE.swap(base, Ordering::AcqRel),
            0,
            "monitor initialized twice"
        );
        write(base, 3, 1);
        write(base, 16, crate::arch::irq::systimer_irq().raw() as u32);
        stage(1, 0);
    }
    // Only the negotiated board observer may accept power requests. This
    // command is independent of a frozen diagnostic snapshot.
    pub(crate) fn request_power(reset: bool) {
        let base = BASE.load(Ordering::Acquire);
        if base != 0 && read(base, 26) == 0x5057_5231 {
            write(base, 25, if reset { 0x5253_5431 } else { 0x4f46_4631 });
            ax_cpu::barrier::data_sync_system();
        }
    }
    /// Independent samples, not an atomic snapshot. No IRQ masking or locks.
    pub fn observer_status() -> Option<[u32; 9]> {
        let base = BASE.load(Ordering::Acquire);
        (base != 0).then(|| [22, 23, 24, 5, 6, 7, 8, 2, 27].map(|word| read(base, word)))
    }
    pub fn available() -> bool {
        BASE.load(Ordering::Acquire) != 0
    }

    /// Notify the firmware observer after the board has committed a new scanout.
    /// Unlike the event log this must keep working after a manual snapshot.
    pub fn publish_bottom_scanout(physical: u32) {
        let base = BASE.load(Ordering::Acquire);
        if base != 0 {
            write(base, 28, physical);
            ax_cpu::barrier::data_sync_system();
        }
    }

    /// Last eight IRQ entry samples. The single ARM CPU writes under local
    /// IRQ exclusion. Publish a sequence last, so a partial slot is detectable.
    pub fn irq_sample(pc: u32, sp: u32, user: bool) {
        let base = BASE.load(Ordering::Acquire);
        if base == 0 {
            return;
        }
        if read(base, 2) != 0 {
            write(base, 33, pc);
            return;
        }
        let seq = read(base, 32).wrapping_add(1).max(1);
        let slot = 192 + (seq as usize & 7) * 4;
        write(base, slot, 0);
        write(base, slot + 1, pc);
        write(base, slot + 2, sp);
        write(base, slot + 3, u32::from(user) << 15);
        ax_cpu::barrier::data_sync_system();
        write(base, slot, seq);
        ax_cpu::barrier::data_sync_system();
        write(base, 60, 0);
        write(base, 61, 0);
        write(base, 62, 0);
        write(base, 63, 0);
        write(base, 32, seq);
    }

    /// Publish only scalar observations. The ARM9 never follows kernel pointers.
    pub fn switch_target(sp: usize, lr: usize) {
        let base = BASE.load(Ordering::Acquire);
        if base == 0 || read(base, 2) != 0 {
            return;
        }
        write(base, 224, read(base, 8));
        write(base, 225, ax_cpu::registers::read_sp() as u32);
        write(base, 226, sp as u32);
        write(base, 227, lr as u32);
        write(base, 228, 0);
        write(base, 60, 0x61);
    }

    /// Record the static file address and line before panic formatting can fault.
    pub fn panic_site(file: usize, line: u32) {
        let base = BASE.load(Ordering::Acquire);
        if base != 0 && read(base, 2) == 0 && read(base, 230) == 0 {
            write(base, 229, file as u32);
            write(base, 230, line);
        }
    }

    /// IRQ-off scheduler progress since the newest IRQ. Word 63 keeps
    /// counting continuation entries after a freeze for ARM9 liveness checks.
    pub fn scheduler_progress(phase: u32) {
        let base = BASE.load(Ordering::Acquire);
        if base == 0 {
            return;
        }
        if phase == 4 {
            write(base, 63, read(base, 63).wrapping_add(1));
        }
        if read(base, 2) != 0 {
            return;
        }
        match phase {
            3 | 4 => write(base, 61, read(base, 61).wrapping_add(1)),
            0x68 => write(base, 228, ax_cpu::registers::read_sp() as u32),
            8 => write(base, 62, read(base, 62).wrapping_add(1)),
            _ => {}
        }
        write(base, 60, phase);
    }

    /// Each phase is a single aligned word update before IRQ-return scheduling.
    pub fn irq_progress(bits: u32) {
        let base = BASE.load(Ordering::Acquire);
        if base == 0 || read(base, 2) != 0 {
            return;
        }
        let seq = read(base, 32);
        if seq != 0 {
            let flags = 192 + (seq as usize & 7) * 4 + 3;
            write(base, flags, read(base, flags) | bits);
        }
    }

    /// A scheduler continuation may resume much later, after another IRQ.
    /// Never attribute its progress to a newer interrupt.
    pub fn irq_ticket() -> u32 {
        let base = BASE.load(Ordering::Acquire);
        if base == 0 { 0 } else { read(base, 32) }
    }
    pub fn irq_return_step(ticket: u32, flags: u32) {
        if ticket != 0 && ticket == irq_ticket() {
            if flags == 0x4000 {
                crate::arch::sample_return_timer();
            }
            irq_progress(flags);
        }
    }

    /// Publish the raw trap before IRQ context preparation and controller dispatch.
    pub fn trap_entry(pc: u32) {
        let base = BASE.load(Ordering::Acquire);
        if base != 0 && read(base, 2) == 0 {
            write(base, 56, pc);
            write(base, 57, read(base, 32).wrapping_add(1));
        }
    }

    /// Record the runtime call site under the clock event transaction's IRQ guard.
    pub fn timer_origin(line: u32) {
        let base = BASE.load(Ordering::Acquire);
        if base != 0 && read(base, 2) == 0 {
            write(base, 58, line);
        }
    }

    /// Two independent timer snapshots. Word zero of each record is an
    /// odd/even generation; an odd generation indicates an interrupted write.
    pub(crate) fn timer_sample(op: u32, registers: impl FnOnce() -> [u32; 5]) {
        let base = BASE.load(Ordering::Acquire);
        if base == 0 || read(base, 2) != 0 {
            return;
        }
        let slot = if op == 4 { 44 } else { 36 };
        let generation = read(base, slot) & !1;
        write(base, slot, generation.wrapping_add(1));
        write(base, slot + 1, read(base, 32));
        write(base, slot + 2, op);
        if op != 4 {
            write(base, 59, read(base, 58));
            write(base, 58, 0);
        }
        for (i, value) in registers().into_iter().enumerate() {
            write(base, slot + 3 + i, value);
        }
        write(base, slot, generation.wrapping_add(2));
    }

    /// Count entries and returns from the IRQ-masked idle wait separately.
    pub fn idle_wait(entering: bool) {
        let base = BASE.load(Ordering::Acquire);
        if base == 0 || read(base, 2) != 0 {
            return;
        }
        let slot = if entering { 52 } else { 54 };
        write(base, slot, read(base, slot).wrapping_add(1));
        write(base, slot + 1, read(base, 32));
    }

    fn update(live: Option<usize>, f: impl FnOnce(usize, u32)) {
        let base = BASE.load(Ordering::Acquire);
        if base == 0 {
            return;
        }
        if read(base, 2) != 0 {
            // Separate single-writer counters, one per source. Never change
            // the committed snapshot or its generation after capture.
            if let Some(word) = live {
                write(base, word, read(base, word).wrapping_add(1));
            }
            return;
        }
        let status = ax_cpu::registers::read_cpsr();
        let restore = status & 0x80 == 0;
        ax_cpu::interrupt::disable_irqs();
        if read(base, 2) == 0 {
            // One ARM11 writer, serialized against IRQ and preemption. FIQ is
            // unsupported/masked by this backend. ARM9 owns only word 2.
            let generation = read(base, GENERATION) & !1;
            write(base, GENERATION, generation.wrapping_add(1));
            ax_cpu::barrier::data_sync_system();
            f(base, status as u32);
            ax_cpu::barrier::data_sync_system();
            write(base, GENERATION, generation.wrapping_add(2));
            ax_cpu::barrier::data_sync_system();
        }
        if restore {
            ax_cpu::interrupt::enable_irqs();
        }
    }
    pub fn stage(stage: u32, detail: u32) {
        update(None, |base, status| {
            write(base, 5, stage);
            let mut sequence = read(base, 4).wrapping_add(1);
            if sequence == 0 {
                sequence = 1;
            }
            let slot = 64 + (sequence as usize & 31) * 4;
            write(base, slot, 0);
            write(base, slot + 1, 0x1000_0000 | (stage & 0x00ff_ffff));
            write(base, slot + 2, detail);
            write(base, slot + 3, status);
            ax_cpu::barrier::data_sync_system();
            write(base, slot, sequence);
            ax_cpu::barrier::data_sync_system();
            write(base, 4, sequence);
        });
    }
    pub fn heartbeat() {
        let mut report = None;
        update(Some(29), |base, _| {
            let beat = read(base, 6).wrapping_add(1);
            write(base, 6, beat);
            write(base, 17, 1);
            if beat == 8 || beat == 16 {
                // ARM9 owns these independent diagnostic words. Values are
                // approximate observations, not a cross-CPU atomic snapshot.
                report = Some((read(base, 22), read(base, 23), read(base, 24)));
            }
        });
        // Never format or draw while the observer's IRQ exclusion is held.
        if let Some((polls, ticks, keys)) = report {
            crate::console::_print(core::format_args!(
                "ARM9 observer: polls={polls} ticks={ticks:#010x} keys={keys:#05x}\n"
            ));
        }
    }
    pub fn clock_event(thread: u64) {
        update(Some(30), |base, status| {
            write(base, 7, read(base, 7).wrapping_add(1));
            write(base, 13, thread as u32);
            write(base, 14, (thread >> 32) as u32);
            write(base, 15, status);
        });
    }
    pub fn switched(previous: u64, next: u64, reason: u32) {
        update(Some(31), |base, _| {
            write(base, 8, read(base, 8).wrapping_add(1));
            write(base, 9, previous as u32);
            write(base, 10, (previous >> 32) as u32);
            write(base, 11, next as u32);
            write(base, 12, (next >> 32) as u32);
            write(base, 21, reason);
        });
    }
}

#[cfg(not(target_arch = "arm"))]
mod backend {
    pub fn observer_status() -> Option<[u32; 9]> {
        None
    }
    pub const fn available() -> bool {
        false
    }
    pub fn stage(_stage: u32, _detail: u32) {}
    pub fn heartbeat() {}
    pub fn clock_event(_thread: u64) {}
    pub fn switched(_previous: u64, _next: u64, _reason: u32) {}
}

#[cfg(target_arch = "arm")]
pub(crate) use backend::request_power;

#[cfg(target_arch = "arm")]
pub(crate) fn initialize() {
    backend::initialize();
}

#[cfg(target_arch = "arm")]
pub(crate) use backend::timer_sample;
pub use backend::{available, clock_event, heartbeat, observer_status, stage, switched};
#[cfg(target_arch = "arm")]
pub use backend::{
    idle_wait, irq_progress, irq_return_step, irq_sample, irq_ticket, panic_site,
    publish_bottom_scanout, scheduler_progress, switch_target, timer_origin, trap_entry,
};
