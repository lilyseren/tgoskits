# ARMv6K bootstrap 后端

ARM32 已实现 ax-cpu base、context、uspace、exception-table、用户 TLS 和可选 VFPv2 现场传递；尚不能作为完整 StarryOS 平台使用。
内核 TLS、PMU 和虚拟化仍明确编译失败。新增入口只有编译证据，未计运行通过。
使用 `[12,8]` 短描述符几何、4 KiB 小页、1 MiB section；根表 16 KiB 对齐。
二级表按通用分配器分配/回收 4 KiB，硬件只使用前 1 KiB。TTBCR.N=0，domain 0 client。
首阶段单核、缓存关闭、ASID 容量 1、本地完整 TLB 失效；无跨核失效或平台定时器承诺。

`cargo xtask clippy --package ax-cpu` 的 `armv6k-bootstrap` 与 `armv6k-context` 分别检查 base/context 子集。
现有四种架构保留完整 feature 检查，不能为了 ARM bootstrap 删除原矩阵。
真实硬件语义由独立 Old 3DS 消费者验证：QEMU ARM11 上运行实际 ax-cpu 描述符与 MMU API、
通用页表 map/query/protect/unmap/回收，再执行用户态 write/exit 和内存隔离。
3DS FIRM 启动模拟只证明交接和早期 framebuffer；接入版仍需要实机确认。

整数 TaskContext 在 SVC/IRQ-masked 边界保存 r4-r11/SP/LR，CPU-local 寄存器不属于任务状态。
当前任务发布仍归运行时，不创建另一套 CPU 寄存器当前任务指针；用户 TLS 与可选 VFPv2 按原 TaskContext/UserContext 接口传递。
cpu-local 通过 TPIDRPRW 固定 CPUArea，当前任务使用 RuntimeAnchor 槽与共享切换事务。
独立诊断用 MPCore 私有定时器/PPI29，先检查安全点切换，再抢占两个不主动让出的线程。
IRQ/SVC 交接保存被打断 SVC 的 LR/SPSR；leaf 探针验证寄存器与返回地址，避免仅凭忙循环宣称通过。
该证据不等同于 SMP 调度或 somehal/ArceOS 运行时已接通；3DS 新版仍待实机确认。

axbuild 已注册 arm/armv6k-none-eabi 自定义 bare target（CPU mpcore），StarryOS 增加 old3ds-armv6k 编译配置。
someboot 增加 ARM32 静态 ELF32 链接模板及显式物理/虚拟基址输入；已接入 ARM32 someboot 静态直接入口与原主核交接，尚无内核运行证明。
平台需设置 SOMEBOOT_ARM_KERNEL_LOAD_PADDR/VADDR；链接检查拒绝超出 32 位/非页对齐地址、动态镜像与 kernel TLS。
详见 [静态链接检查点](../../../../docs/design/arm32-someboot-linker.md)。真实 ARM 链接证据不等于内核启动。
rootfs 元数据文件名仅用于构建注册，不表示已提供 ARM32 rootfs；不能绕过缺失能力检查伪装可启动。

本地 lwprintf 依赖修补仅接受已验证的 ARM little-endian/soft-float ABI，保留原格式化实现，通过实际 C 编译器发现头文件。项目自定义 ARM JSON 目标也必须编译检查，不能仅验证宿主或内置近似目标。
POSIX setjmp 的 ARM 存储声明不表示跳转执行已验证；DMA32 的 4 GiB 排他上界不得放入 32 位 usize。依赖/ABI 证据与原内核运行证据分开报告。

ARM32 异常实现使用 SRS/RFE、80 字节整数 TrapFrame 和每任务 SVC 栈；平台先安装 VA 0 向量页，不能假定 ARM11 有 VBAR。
用户 SVC/IRQ/fault 返回原 runtime 的 ReturnReason；用户访问修复复用原 exception table。VFPv2 使用 FSTMX/FLDMX 的 33-word 镜像，不能复制 AArch64 的 32 个向量寄存器布局。
详情及未验证边界见 [用户入口设计](../../../../docs/design/arm32-user-entry.md)。按用户要求，后续运行验证交给独立测试会话，不扩大诊断固件。

静态 ARM32 head 的当前实现与未接通边界见 [启动入口设计](../../../../docs/design/arm32-someboot-entry.md)。不能把 head 源码或诊断 FIRM 当作原 someboot 全启动；设备访问前必须重建精确 Device 映射。

2026-12-15：someboot 原版编译已越过 ARM32 后端。设备通过原 FDT 总线翻译取得，MMIO 访问前按页转为 Device，静态拆分池不能交给运行时回收。原 Ram 连续分配用于 16 KiB 根。SP804 仅供具有此设备的平台，3DS 时钟、GIC 父域/级联和用户根低向量复制仍需完成；详见启动设计。当前剩余编译阻塞含 drm-kapi 的 32 位 ABI 假设。

依赖字宽与 somehal ARM32 MMIO GIC 接入见 [原生字宽接入](../../../../docs/arm32-native-words.md)。somehal 12 项编译检查与 DRM 4 项检查不能替代运行证据；kprobe/ELF32 模块仍是原内核编译缺口。


## Runtime vector retention and Starry compilation boundary (2026-12-15)

The original Starry build now compiles through `ax-runtime`, `ax-api`,
`ax-posix-api`, and `starry-signal` and reaches `starry-kernel`. It still fails
there: the latest diagnostic has 80 errors, concentrated in ARM syscall names,
legacy/native user structures, IPC permission/time records and socket time ABI.
There is no final Starry ELF, runtime boot proof or original Starry FIRM yet.

Every new ARM address-space root now owns a separate low-vector L2 mapping.
The HAL checks the installed VA-zero alias against the actual runtime-vector
symbol and its privileged RX permissions, then maps that single page in the
fresh root. Do not share the whole low L2 with user mappings. User allocations
must exclude the vector page; the ARM Starry VA configuration starts at 64 KiB.
This mechanism is CPU/platform integration, not a scheduler replacement.

ARM runtime trap setup uses the unsafe boot contract explicitly. The shared
stack guard keeps the original low word on 32-bit targets; POSIX time output
uses its declared field types, not `c_long` as an assumed time width.

ARM32 explicitly excludes the unported DRM/KMS/DMA-BUF, dynamic instrumentation,
and ELF64 module-loader backends. Those device nodes and syscall capabilities
are absent or return Unsupported; existing architectures retain their behavior.
Generic framebuffer/display abstractions remain available. ARM single-step is
rejected rather than claiming success without an implementation.

Signal stack and rt_sigaction output now retain native-width words and both
32-bit mask words. ARM integer ucontext layout is declared with field/size
assertions, but user handler registration and sigreturn return Unsupported until
VFP signal records and the Linux ARM rt_sigframe transport are connected. This
is not a claim of usable ARM signal handlers. Default/pending signal management
remains the existing implementation. Linux ABI references:
- https://raw.githubusercontent.com/torvalds/linux/master/arch/arm/include/uapi/asm/sigcontext.h
- https://raw.githubusercontent.com/torvalds/linux/master/arch/arm/include/asm/ucontext.h

Validation this batch: original ARM Starry build compiles these lower crates and
fails in the kernel; `cargo xtask clippy --package starry-signal` passes its one
configured base check. No runtime or physical-device result is implied.


## First original Starry ELF32 link

The original Old 3DS ARM32 xtask build now succeeds through final `starryos`
link. ELF: ARM EABI5 little-endian EXEC, soft-float, no retained relocations.
Entry VA c0000000, physical head 23f00000, PT_LOAD file size 85f000 and memory
size 8ae000. This is a build milestone only: no QEMU or 3DS startup proof yet.
Stripped-debug ELF SHA256: 30544e80587c0d6711ee8f9625990599255860bb9f45ce3066b14ab525a61eed.

Native IPC64 permission UIDs and low/high timestamp words, socket time32
constants/native longs, 64-bit file-offset handlers, EABI even-register-pair
wrappers and mmap2 page offsets are now compiled. ARM fstatat64/native rlimit
are explicitly unsupported pending proper wire conversion. IPC timestamps now
use wall-clock seconds; ARM msqid reserved words are initialized. The original
LP64 message-record trailing-reserved-field audit remains separate work.
Futex hashing mixes in u64 before truncating to a native bucket key. Existing
optional-consumer helpers remain real implementations with narrow documented
ARM dead-code lint exceptions; global -D warnings remains enabled.

The static linker script keeps each dynamic ELF section type separate and
asserts each is empty. Mixing SHT_REL and synthetic .plt in one output section
caused the first full-link failure; do not discard dynamic fixups to bypass it.

Signal base Clippy passes. The kernel matrix stopped before code checking when
lwprintf needed an unavailable host gcc; gcc has now been installed. The other
83 configurations were not run. Avoid treating the whole matrix as passed.

For first QEMU startup, prefer single-core RealView EB with arm11mpcore CPU and
one direct board GIC rather than the EB MPCore cascaded-interrupt topology.
Use its own RAM/load configuration and truthful PL390/SP804/PL011 FDT resources;
never use 3DS physical addresses on that board. The small loader handoff is a
Linux ARM ABI transport, not a replacement runtime.


## Original QEMU startup reaches runtime scheduler resource creation

QEMU 8.2 `realview-eb -cpu arm11mpcore -smp 1 -m 128M`, paired with the
RealView board DTS and 1 MiB physical-load config, now runs the original ELF.
`scripts/run-armv6k-realview.py` assembles only a Linux ARM FDT handoff, launches
that original image and preserves the previous UART log. Windows can tail the
actual serial log; no synthetic startup messages are written into it.

Two ARM integration defects were found from actual startup and repaired:
1. FDT access preceded prepare_primary's image-range publication. Move the
   publication first; the original shared address conversion needs that state.
2. Boot GIC/SP804 mappings were missing from the shared physical resource map.
   The reconstructed runtime root retained only the UART from that directory.
   GDB's first exception snapshot showed DFAR=90011004, DFSR=7, at the SP804
   read. Publish all registered boot MMIO pages before the final handoff, so
   original ax-mm reconstructs them normally. Later 02020202 diagnostics were
   recursive secondary faults, not the original failed access.

Observed after those fixes: early UART, final boot root/stack handoff, original
ArceOS runtime banner, CPU-local boot binding, original buddy-slab allocator,
and new runtime kernel root; next panic is `failed to allocate idle stack:
Platform` in thread_resources.rs. M1 (fully initialized shared runtime) and
Starry main initialization are still unproven. GIC probe/IRQ completion and
original task switches have not yet been exercised by this original runtime.

The reduced-LTO QEMU command is still the original build entry:
`CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_BUILD_JOBS=2 cargo xtask starry build --arch arm --target armv6k-none-eabi --config os/StarryOS/configs/board/qemu-realview-eb-armv6k.toml --smp 1`.
Normal release/LTO first link took about 23 minutes; these resource fixes take
about two minutes to rebuild without LTO. Build options do not change kernel
algorithms. RealView addresses belong to its DTS/config, not the CPU backend.


## Original Starry reaches its init-loader boundary in QEMU

Latest actual UART evidence now includes `Primary CPU 0 init OK`, the real PL011
runtime console `serial0, ttyS0`, and Starry's pseudofs initialization/mounts:
/dev, /dev/shm, /tmp, /dev/mqueue, /proc, /sys and /sys/kernel/debug. It initializes
alarms, then entry.rs reports `No working init found among candidates` because
this board boots an empty in-memory root. This establishes original kernel
startup through the pre-init boundary; it does not establish ARM user execution,
a shell, all scheduler/FP/IRQ behaviors or Old 3DS hardware startup.

Further ARM integration repairs:
- Drop the redundant RAM-window alias of physical kernel-image bytes in the
  final boot root. The shared memory map resolves those bytes through KImage;
  leaving an unreported second alias made the original virtual stack allocator
  choose an apparently-free but already-mapped VA. No allocator algorithm was
  replaced.
- Existing boot-owned Device aliases can be reused after IRQ enable. The frozen
  boot map rejects new mappings; the original generic runtime mapper owns those.
- Add ARM32 to the existing FDT controller translation and per-CPU GIC IRQ route.
- The cache-off ARM backend reports CPU-coherent memory only when exactly one
  CPU participates; multiple CPUs still report Unsupported and secondary boot
  remains unimplemented. This does not claim a cache-coherent SMP backend.

Next functional milestone: load an actual ARM ELF32 /init through the original
initramfs/VFS/ELF/process path. Remaining API audits include private ARM TLS
syscalls/kuser expectations, modern stat64/rlimit/UID variants, signal VFP frames,
long-uptime tick widths and arbitrary vmap-pointer physical translation.


## First real ARM32 user init now runs

The original Starry initramfs/VFS/ELF/process path now runs ELF32 /init. Actual
UART reports `Enter user space: ip=0x10054, sp=0x7ffeff40`, then the user program
prints once per second via write(2) and nanosleep(2). A live observation counted
208 -> 209 messages over 1.2 seconds with no panic. Original kernel code handles
syscalls, blocking, task switching and timer wakeup. No standalone kernel or
probe scheduler is involved.

Two native integration fixes were required: compute initial-stack metadata
padding from actual native byte sizes (the old odd/even LP64-word rule omitted
ARM32 auxv alignment), and retain the privileged low vector in Starry's own
PageTable constructor as well as the ArceOS AddrSpace constructor. Starry owns
its own user VMA manager; high kernel-root sharing alone does not retain VA 0.
The user range must exclude that privileged vector page.

The sample is apps/starry/qemu/armv6k-init. Its newc archive is loaded by QEMU at
06000000 and advertised through the standard linux,initrd-start/end FDT fields;
original someboot reserves it and original runtime unpacks it. The small user
ELF includes its program-header table in PT_LOAD, as required by the existing
ELF parser. That parser currently panics for a file without a mapped PHDR table;
clean ENOEXEC rejection is separate hardening work.

Evidence does not cover init exit/reaping, libc/TLS/signal support, arbitrary
applications, non-yielding preemption, broad FP coverage or physical 3DS boot.
The next board milestone is FIRM transport, truthful 3DS RAM/console resources
and an actual 3DS timer backend rather than SP804.


## Old 3DS original-kernel FIRM resources

The Old 3DS config places the original kernel at PA 21000000 and VA c0000000.
Its board DTS, not the CPU backend, owns FCRAM, GIC, private timer/watchdog and
Luma framebuffer resources. scripts/package-old3ds-starry.py consumes the
original xtask ELF, validates its PT_LOAD including BSS, and packages transport
shims/FDT/optional initramfs/mailbox. It rejects overlap with Luma's staging
buffer at 20001000 and checks all four section hashes. Never package the old
standalone diagnostic kernel as Starry.

MPCore timer selection requires arm,arm11mp-twd-timer and an explicit
tgos,watchdog-clocksource phandle to its adjacent arm,arm11mp-twd-wdt node.
The boot owner switches the watchdog to timer mode (both disable magic writes,
then MODE readback) before enabling it as a periodic, IRQ-masked clocksource.
The private timer supplies one-shot events through the original GIC/IRQ domain.
Both devices remain exclusively owned by the boot/runtime clock; no watchdog
reset service may bind concurrently. The 32-bit source must be read before a
full wrap (about 32 seconds on 3DS); original 10ms scheduler events do this.
Only one CPU with caches off and a fixed clock is supported.

A separate realview-eb-mpcore DTS exercises the same MPCore device path using
its own GIC/timer addresses and QEMU's 100MHz model. The polling UART profile
does not claim external cascaded IRQ support. Use the original QEMU launcher
with --board realview-eb-mpcore, not 3DS physical addresses.

The ARM platform console uses only the FDT-described Luma mailbox and VRAM,
validates all top-screen buffers, renders rotated RGB8 and transfers output
through the existing BootConsole/FirmwareConsole owner. It is output-only;
no keyboard/SD/GPU acceleration or shell is implied. Independent design/unsafe
review and physical 3DS execution remain required evidence for upstream support.
See docs/design/old3ds-arm32-boot.md.

Actual local evidence for this board step: original xtask ARM build passed for
RealView and Old 3DS; someboot/somehal xtask Clippy passed all 28 selected
checks (existing target matrix; ARM Rust is covered by the actual ARM build).
The original Starry image on realview-eb-mpcore enters ELF32 /init and repeatedly
completes write/nanosleep, Initial observation reached init; the later wrap check found a native-word
truncation in axplat-dyn current_ticks. It must consume somehal ticks64 rather
than widening an already-truncated usize. Revalidation is recorded below.
The first FIRM is packaged and section/hash-validated, not physically booted.

Wrap revalidation after ticks64 routing: the original MPCore /init continues
past 100 write/nanosleep iterations, whereas the unchanged old path stopped
at 42. The selected someboot/somehal/axplat-dyn Clippy plan passes all 38 checks.

The first physical Old 3DS image reached original Starry pseudofs/alarm, then
entry.rs:154 failed to open stdio with Vfs(NoSuchDevice), as photographed by
the user. This proves that stage only, not user execution. Starry's serial-only
TTY selector did not consume the runtime's existing RawHal console capability.
The platform-console TTY adapter must use the original TaskConsoleInput/Output,
Terminal and LineDiscipline, including controlling-terminal identity. Do not
fake a UART, skip add_stdio, or replace the TTY implementation. Physical serial
configuration changes remain Unsupported on this non-serial transport.
The v2 board build passes and its FIRM sections/hashes validate; v2 hardware
execution and the broad Starry kernel Clippy matrix remain unverified/deferred.


## Original fb0 handoff work in progress

See docs/design/old3ds-framebuffer-handoff.md for the exact ownership sequence,
current implementation and remaining runtime evidence. The new independent
ScreenConsoleIf preserves existing ConsoleIf implementers. Only publish the
IRQ-safe sink after original fb0 registration and successful first flush; then
retire the early renderer. CPU text rendering writes the original DMA backing,
while the display driver alone presents to VRAM. ARM fb_fix_screeninfo uses
native unsigned long fields and conditional LP64 padding.
The delivered stdio-v3 image does not include this later handoff work.


## Instruction-cache display checkpoint (2026-12-16)

The assembly entry still requires MMU/I/D caches off and builds an uncached
initial root. The final boot root honors Normal versus Uncached attributes;
after its IRQ/FIQ-masked root/stack transfer, ax-cpu enables only SCTLR.I.
SCTLR.C remains clear. This is not data-cache/DMA-coherency support.
The untagged local TLB invalidation also invalidates instruction cache and
branch prediction, covering executable virtual-address reuse on root changes.
Original user-text publication still uses the original cache-maintenance API.
DMA/cache callbacks reject SCTLR.C=1 rather than claiming missing maintenance.
QEMU original Starry startup and fb0 user check pass; GDB reads SCTLR=0x00801001 (I=1,C=0). Physical execution/performance of this new cache checkpoint remain pending.

Shared text rendering now permits batching vertical glyph runs and complete
fills. The Luma adapter uses aligned volatile word stores when firmware buffers
allow them, otherwise byte stores. All buffers stay retained, and only the
display driver writes them after the original fb0/sink ownership transfer.
No WC mapping, data caching, GPU acceleration or vertical sync is implied.


## Retained framebuffer memory attributes

ARM32 boot I/O mappings retain a checked range and MemAttributes. Registers
remain Device; explicitly discovered framebuffer storage uses Normal-NC, like
Linux ARM ioremap_wc. Both initial aliases and the final boot root keep those
attributes. MemIf::mmio_region_flags transports the distinction to the original
HAL physical-region list and runtime root; non-ARM/dummy retain Device defaults.
All MemIf providers must implement this additional resource-metadata query.
Mixed ranges and conflicting later iomap attributes are rejected; do not add a
Device alias of framebuffer storage. D-cache stays off in this checkpoint.
Actual page-table attributes and real-device speed still require validation.

Runtime validation: the original QEMU Starry user init/fb0 check passes under
--ram-framebuffer --framebuffer-io. A physical walk of live TTBR0=01b34000
shows framebuffer PTE05000053 (Normal-NC), while GIC PTE10101013 remains
strongly ordered. The unchanged v5 ELF yields framebuffer PTE05000013 and
fails the same Normal-NC assertion. Real 3DS bandwidth/tearing remains unproven.


## ARM32 process exit and offline kernel root

ARM32 uses TTBCR.N=0: kernel, low exception vectors and user translations
share TTBR0. The runtime must retain the boot CPU's immutable kernel root
in OFFLINE_KERNEL_ROOT and reinstall it before releasing an active user
address space. Zero is valid only for a separate lower/user root (AArch64
and LoongArch), not for this ARM32 backend. Both bootstrap publication and
offline selection must agree. Keep the original address-space lease release,
thread exit and process wait algorithms; do not bypass teardown to hide faults.

The existing ARMv6K musl init reached fork/exec and child exit, then GDB
showed TTBR0=0 and recursive aborts before parent wait returned. Validation
of the root-selection repair uses that same original-runtime program.

实际修复结果（2026-12-16）：原 xtask ARM 构建通过；同一 musl 程序在原
QEMU 运行时完成 fork/exec/exit/wait，取回退出码 37 并持续输出 PASS。
原共享调度与进程算法未替换；这不是信号/pthread/vfork 的运行证明。


## ARM Linux 信号帧传输准备（2026-12-17）

ARM rt_sigframe 不使用原通用帧的 ucontext-first 顺序或私有上下文尾部。
Linux v6.6 arch/arm/kernel/signal.h 定义 siginfo128 + ucontext744 +
四个返回代码字，共888字节、8字节对齐。共享投递使用该分支偏移；
恢复不得从用户帧覆盖内核私有 TLS/完整 UserContext。
目前用户 handler 门禁仍关闭，不能为演示而直接打开：
VFP记录、备用栈验证、ARM/Thumb入口及坏帧处理需要先完成。
保持共享队列和进程所有权，不能为ARM复制整个信号子系统。


## ARM 用户信号与异常栈对齐接入（2026-12-17）

ARM 后端现在提供 UserVfpState（D0-D15 与 FPSCR/异常字段），经已有运行时
IRQ-off CPU pin 事务捕获/安装。部分架构的 UserFpState 别名只在已实现的
ARM/x86 后端提供，不向其他架构伪造空能力。ARM 安装按 Linux 规则清 EX/FP2V、
置 EN；Linux VFP 信号辅助记录288字节，未实现的高寄存器填零。
原 TaskContext 仍独占 eager VFP 镜像，原共享任务与调度算法不变。

SA_SIGINFO 选择 rt_sigframe；普通 handler 选择从 ucontext 开始的760字节旧帧，
分别走 rt_sigreturn(173) / sigreturn(119)。默认返回页提供两个真正的入口，
不能靠 libc 从 ENOSYS 的119入口顺序落到173。恢复不接受内核私有上下文，
验证用户模式/中断/指令集位并过滤不可阻塞信号；坏帧强制 SIGSEGV，
不能先设置跳过信号检查。SS_AUTODISARM 尚未实现，明确返回 Unsupported。

异常可能打断函数序言，使 SVC SP 暂为4字节对齐；不能直接把该指针当作
align(8) TrapFrame 或调用 AAPCS Rust函数。入口先保存整数寄存器，再按需把
80字节帧向低地址移动4字节，保留原SP/私有padding。内核返回把RFE对放回
原SP下方，恢复原始SP；用户返回按padding定位原控制记录。不能强行把被
打断函数的恢复SP向下对齐，否则会破坏其栈。故障追踪曾见 install_user_address_space
入口 SP=8045c80c 且根参数为0，完整脚本场景用于验证接入修复。

较大 initramfs 可由 FIRM 打包器放在 kernel BSS 对齐后的同一段中，
并通过原 FDT linux,initrd-start/end 保留与解析；不得覆盖BSS或Luma暂存区。
保留旧小包传输路径。真实 3DS 执行、输入与完整桌面仍需分别验证。

## Old 3DS双屏与交互输出（2026-12-17）

FIRM mailbox的3/6槽为底屏，1/2/4/5为顶屏；someboot验证后传入同一显示
设备的两个输出，底屏缺失或与顶屏重叠时不发布。Old3DS bootargs使用
fbcon=manual，默认保留早期顶屏，/sys/class/vtconsole/vtcon1/bind写1后单向移交。
不要让顶屏的后台fb刷新覆盖未退役的早期输出；底屏可独立服务用户键盘。
输入资源在板级FDT；用户态通过原evdev和PTY交互，不增加ARM9内核。
实机触摸校准与性能未确认，设计和当前证据见docs/old3ds-terminal.md。

### v9原生扫描存储

Old3DS改为驱动通过原RDIF Backing/current_state向ax-gpu提供保留CPU映射，
原fbdev接管此显存，不能在刷新任务中复制/转置整帧。PDC资源来自板级FDT第三项reg。
fb0原生240x400、fb1原生240x320、stride720、rotate=1；渲染器/应用在写入坐标处旋转。
用户通过原mmap2映射显存，不增加VM或syscall旁路；原生scanout不启动fb-refresh线程。
默认恢复原devfs后的自动文字控制台接管。D-cache仍关闭，实机吞吐量待用户验证。
设计、资源和安全证明见docs/design/old3ds-native-scanout.md。


### ARM11 MPCore 指令缓存与 TLB 分离（2026-12-17）

MP11 (MIDR implementer 0x41, part 0xb02) 的 L1I 为 VIPT、物理标签，TLB
失效不再附带全 I-cache 失效；保留 TLB 全失效、BTAC 失效、DSB/ISB。
未知 ARMv6K 核仍走保守 I-cache 全失效，不能把 MP11 的性质推给全部 ARM11。
文本发布仍需独立 clean_dcache_range_to_pou + flush_icache_all；Starry 的
prepare_executable_mapping、sync_modified_text 继续执行此原有协议，不能
为了性能删除它们。D-cache 仍关闭，不因本改动开放缓存 DMA。
依据 ARM DDI0360F MP11 memory-system / memory-access-sequence。
QEMU 不模拟实际缓存延迟，运行通过只证明功能接入，速度要由实机确认。


### MP11 数据缓存接入（2026-12-17，实机待确认）

在最终页表、栈、向量保留且 IRQ/FIQ 屏蔽时，对 MIDR 0x41/0xb02 的
MP11 开启 L1D；未知 CPU 明确保留 I-cache-only。direct-boot 要求 outer
cache 保持关闭，本后端没有外部缓存维护或 SMP/SCU 能力。MMIO/显存仍使用
Device/Normal-NC，不能只打开 SCTLR.C 而省略页表和 DMA 协议。
TTBR 写入、TLB 更新与页表发布前 clean 整个 L1D + DSB，不 invalidate
活跃数据；DMA 复用原平台 range/coherent-alias hooks，完整行 invalidate，
非完整边界行 clean+invalidate，维护时保留映射和 cache-line 所有权。
设计和硬件依据见 docs/design/armv6k-data-cache.md。

v13 实机自动计数为 262 次调度定时服务/秒，不能据此前手动间隔宣称中断风暴。
自动 trace 采集出现前台不退出但 ^C 能回显的问题；v14 diagnose 改为单进程
读取原 /proc 计数、状态和 CPU 计账，不开启 trace。采样之外不增加工作线程。
此补丁仅构建/静态检查，真实性能和完整缓存正确性仍须实机确认。


### v19 页表发布边界（实机待确认）

新VA映射可能使用flush=false且得到空TLB gather；uncached ARM walker仍需要
PTE写回。原ax-mm gather完成边界必须调用现有synchronize_page_table_writes，
不能只依赖TLBI或根切换。MP11整cache clean可能被IRQ中断重启，发布阶段
DSB/IRQ排除/clean/DSB后恢复IRQ。保留原失效范围、回收和共享调度器。
用old3ds-armv6k-bootlog.toml开启原Info启动日志定位真实阶段，不把最后一条
No network/No Vsock提示当作网络故障。v14/v18后续实机有启动停顿，早前速度
恢复不等于启动稳定性通过；参见docs/design/armv6k-data-cache.md。

ARM异常出口也须CLREX：仅入口清理不能排除处理程序重新建立的独占预约。
恢复现场前保证IRQ/FIQ屏蔽。v19三次冷启动仍卡死，v20此修正需实机确认。

### Old3DS SD 资源交接（实机待确认）

ARM9 FIRM stub 在发布 ready 前配置 CFG9_SDMMCCTL，路由 controller3/SD 到ARM11；
物理地址和IRQ/时钟在Old3DS FDT，通用TMIO CMD/DAT/IRQ核心不包含板级地址。
原sdmmc-protocol/rdif/块运行时/VFAT/loop/ext4链路复用，不新增磁盘调度器。
首次板级DTS含read-only；适配器读取该属性提供只读策略。改变策略只需另选DTS，
package-old3ds-starry.py支持--dts，不改ARM32架构或原内核。
主机ext4镜像检查通过不代表SD识别、IRQ或实际挂载通过；v20启动修复也尚待实机。
用户要求暂不测试，继续SD。现有FAT32和文件保留，允许镜像rootfs或保留文件的新分区。


### Old3DS FIRM single-CPU coherency handoff (v27, hardware pending)

The board transport now cleans L1 before parking any CPU that reaches it,
leaves ACTLR.SMP after clean/invalidate with IRQ/FIQ masked, and on CPU0
disables the Old3DS SCU and invalidates its two-CPU tags before someboot.
Other firmware CPUs must already be quiescent; no secondary is released.
SCU physical registers stay in the board FIRM shim, not the ARM32 backend.
The original v26 kernel ELF and enabled runtime D-cache remain unchanged.
This closes a missing handoff contract; the random-hang cause is not confirmed.
See docs/design/old3ds-scu-handoff.md for ownership, rollback and actual evidence.


### ARM32 uniprocessor RAM cache policy comparison (v28, hardware pending)

The user reports v27 still hangs; SCU handoff is not a confirmed explanation.
v28 compares cached Normal RAM using TEX=000/C=B=1 (ARMv6 UP write-back)
against v27's TEX=001/C=B=1 (write-back/write-allocate). Device and Normal-NC
encodings are retained for registers and scanout. Page-table/TLB/DMA/text
publication remains mandatory. After the existing cache-enable ISB, read
SCTLR.C back and panic on failure; do not add recurring diagnostic output.
There is no PLL or CPU-frequency change. The old cache-off v13 baseline has
not been retested in the current session. This is controlled hardware diagnosis,
not a proven hang repair; see docs/design/armv6k-cache-policy-v28.md.


### Old3DS optional ARM9 stall observer (v33, hardware pending)

`package-old3ds-starry.py --boot-monitor` reserves a dedicated 4 KiB Device
resource at 0x23ef1000, excluding it from both FDT RAM ranges and splitting the transport reservation
around it. Reserved is not overwritable by Mmio in the original resource map.
Do not permit a
cached alias or place Rust atomics/exclusive operations in this Device page.
The ARM32 backend maps it before enabling D-cache, only when the explicit FDT
resource exists. This protocol requires exactly one enabled ARM11 CPU. ARM9
requires MPU/D-cache disabled on entry and rejects unsupported state.
ARM11 serializes bounded volatile writes with local IRQ exclusion and DSB;
ARM9 owns freeze, uses an independent timer, and copies a bounded snapshot.
Neither side allocates or takes scheduler locks in an IRQ/switch observer.
Existing trace consumers remain installed. An ordinary original runtime thread
provides the timed heartbeat; no scheduler or timer policy is replaced.
Manual START+SELECT and heartbeat/early-boot timeouts display the snapshot on
the lower screen. Capture is not a hardware halt, persisted dump, or instantaneous
ARM11 register/PC capture. See docs/design/old3ds-arm9-monitor.md for the memory
ownership protocol, stage IDs, checks and remaining real-device validation.


### ARM32 desktop ABI and observer follow-up (v34)

Do not infer hardware capture from the v33 ARM9 handshake: real-device reports
show neither manual nor automatic capture. ARM9 timer reads and pacing loops
are now bounded so a stopped timer cannot permanently suppress key polling.
Heartbeat calls print two approximate ARM9-owned poll/tick/key observations
outside the IRQ-excluded writer. A stationary timer still cannot provide a
real-time automatic timeout; real ARM9 execution and framebuffer access remain
hardware acceptance items. No timer source or CPU frequency is guessed.
RealView `--ram-framebuffer --framebuffer-io --keep-uart` retains the real PL011
console while modeling scanout in reserved/excluded RAM. This tests the original
fbdev interface and userspace, not 3DS PAD, ARM9, TMIO, or SD latency.
For glibc/Weston, check ARM EABI setresuid32 #208, setresgid32 #210 and epoll_wait
#252 against fixed Linux sources. Route to the original credential/epoll owner;
do not implement success stubs or substitute a userspace compositor.

For ARM timerfd, distinguish legacy #353/#354 (four i32 fields, 16 bytes) from
time64 #411/#410 (four i64 fields, 32 bytes). Decode at the ABI boundary and
reuse the shared Timerfd owner. A glibc Bash job-control crash at background
status insertion can come from an initial RLIMIT_NPROC of zero: confirm with
raw prlimit64 and _SC_CHILD_MAX rather than treating every SIGSEGV as MMU/cache
corruption. Starry's explicit initial unlimited policy differs from Linux's
max_threads-derived quota; finite NPROC enforcement remains incomplete.
The v34 final RealView batch observed a real Weston terminal, entered text and
returned through Ctrl+Alt+Q without a parent Bash crash. UART selection still
does not validate the physical fbcon release/restore path or Old 3DS hangs.

## ARMv6K 非对齐访问

在 someboot 首次启用 MMU 时显式选择 SCTLR.U=1、A=0、XP=1。内核的
+strict-align 不能约束外部 ARM EABI 用户程序。普通内存中的非对齐 LDR、
STR 和 STRH 需要逐字节寻址语义。设备内存、多寄存器、双字和独占访问仍应
按架构对齐。参见 ARM DDI 0100I 表 A2-10。

用原 xtask 构建 RealView ELF，QEMU 使用 arm11mpcore。GDB 在交接前和
__arm_primary_entry 读取 SCTLR。默认复位值为 0 的用例必须满足入口
(SCTLR & 0xc00003) == 0xc00001。不要仅凭 QEMU 的用户态读取成功推断
硬件模式正确。另在普通用户栈验证偏移 1 的半字写不改相邻字节、偏移 2 的
跨字读写结果，以及终端控制字段在切换 raw 模式并恢复后完全一致。
