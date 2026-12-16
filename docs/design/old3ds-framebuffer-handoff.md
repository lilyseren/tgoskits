# Old 3DS framebuffer 所有权移交与显示性能

用户要求：早期屏幕输出继续使用现有路径，原 /dev/fb0 注册且通过新显示通道
实际呈现后，内核接管屏幕，早期绘制停止；整屏纯黑、ASCII可读、向上滚动。
不能仅注册设备节点就关闭旧控制台。

## 已交付检查点

220aef3/a404994 的 stdio-v3.firm，SHA-256
5bd39fafc1ac7c690113769ef071fb33fc0fb2aac05d16b0d6318583c60ff9a4。
已修复无输入IRQ的TTY初始化，原QEMU同条件先红后绿，ARM板级构建通过。
该固件只有早期显存输出，尚无fb0移交，不冒充本设计已完成。

## 源码事实

- 原 os/StarryOS/kernel/src/pseudofs/dev/fb.rs 使用 ax-display 和 MappableBacking，
  已有read/write/mmap/ioctl和刷新任务。保留该设备实现。
- 原 ax-display 的 framebuffer_mapping/info/flush 来自 ax-gpu 的默认扫描输出。
- ax-gpu::create_default_scanout 已在 create_buffer 返回 Unsupported 时使用
  ScanoutBuffer::Backing，可直接接显示能力而不声称GPU加速。
- 驱动注册走 ax-driver/display/PlatformDeviceGpu 和原 rdif-display::GpuDisplay。
- 原TTY只有serial/USB/PTY，没有现成framebuffer文本渲染器，需要增加显示后端。
- fb_fix_screeninfo 当前 smem_start/mmio_start 是u64，padding1按LP64写死，
  使用fb0前必须修成native unsigned long与条件padding，不能照搬64位ABI。

## 实现边界与顺序

1. 将当前ASCII/滚动/纯黑渲染提取为无alloc、无硬件地址的 axfb-console 组件。
   同一 TextConsole<Storage, Surface> 用于早期固定数组和内核Box单元缓冲，
   Surface 只拥有像素输出，逻辑处理不含3DS地址。早期与内核不复制渲染器。
2. someboot 的Luma framebuffer只保留FDT邮箱验证、显存资源和早期Surface。
   发布只读资源快照；成功移交后不再绘制。地址、旋转和双缓冲属于板级驱动。
3. ax-driver/display/luma.rs 为固定显示提供 rdif-display 设备，报告无GPU加速。
   create_buffer 明确Unsupported，沿用原ax-gpu分配的CPU可映射backing。
   提交前先读取并验证全部源帧，随后串行复制到旋转RGB8物理显存；保留backing
   生命周期。只承诺固定模式同步CPU呈现，不伪造page flip/硬件IRQ/3D能力。
4. Backing若缺少安全的CPU复制接口，增加默认Unsupported的窄read方法，
   原DmaFramebuffer实现既有volatile拷贝；不可在用户mmap可能存在时构造&mut切片。
5. 原Starry fb0按已有流程注册；新增framebuffer文本后端只渲染到原RAM backing。
   在首次flush成功后，安装原平台控制台输出sink，随后标记早期绘制退休。
   sink必须可在IRQ/日志上下文使用，不持有GPU的睡眠锁；使用原RawSpinLock，
   只volatile写已保留RAM。刷新仍由原fb设备/显示接口执行。
6. 旧控制台只有在新sink与首次呈现都成功时停止。失败保持旧输出；同一物理
   VRAM在移交后只有显示驱动写，避免早期/内核两套writer竞争。

## 待验证

- 通用组件宿主检查：整屏黑色、保留ASCII、底部输出引起向上滚动、边界像素。
- 原xtask ARM构建；原QEMU继续证明output-only stdio；扩展真实QEMU显示资源
  条件证明fb0注册与sink移交，不新增独立测试内核。
- 3DS实机确认fb0首帧、handoff、无重复/撕裂/旧控制台覆盖、init持续输出。
- 独立unsafe/显示领域审查与完整kernel Clippy仍为上游接纳前待完成项。

## 实现检查点（2026-12-16）

已写入：共享axfb-console组件；Luma rdif-display固定显示驱动；原DmaFramebuffer
安全CPU拷贝接口；原fb0设备与ARM32 native-word fix_screeninfo布局；独立
ScreenConsoleIf输出sink；原TTY framebuffer文本后端与66x30窗口尺寸。
初次flush成功才安装输出sink，随后retire早期绘制。kernel渲染写原RAM backing，
显示驱动为移交后的唯一VRAM writer。普通serial控制台不改路由。

共享文本组件的xtask Clippy已通过。最终Old 3DS显示feature构建结果：通过。
完整显示路径尚未运行验证；不得把v3的QEMU stdio通过移作fb0移交证明。

下次优先执行：

1. 保留v3已交付固件；它的SHA与测试说明见Windows docs/FIRM-STARRYOS-FIRST-BOOT.md。
2. 原xtask构建 --config os/StarryOS/configs/board/qemu-realview-eb-armv6k-fb.toml。
3. 运行 scripts/run-armv6k-realview.py --board realview-eb-mpcore --ram-framebuffer
   --workdir ../qemu-fb-handoff --initrd target/user/armv6k-init/initramfs.cpio。
   该模式用FDT reserved-memory保留04f00000..05200000，邮箱04ff0000，
   旋转RGB8扫描缓冲05000000，放弃UART早期输出；HMP monitor.sock可保存
   05000000的288000字节，按(x*240+239-y)*3还原400x240图像。
4. 用当前QEMU ELF的nm符号定位 framebuffer::ACTIVE 和someboot RETIRED，
   高地址减c0000000加00100000得到物理数据地址，确认实际值均true。
   同时读取真实扫描缓冲，确认原/init文字由原fb0刷新到新显示，非人工日志。
5. 检查GPU driver注册、原fb0、首次呈现、sink和早期退休失败处理；修正问题后
   再打包单独命名的fb0固件，记录新SHA，请用户实板确认。
6. affected Clippy及显示/unsafe领域审查仍待完成；新接入不冒充上游正式支持。

已知需关注：初始GPU默认scanout可能清屏；早期/显示准备阶段按单CPU IRQ
排他写VRAM；退休后必须只经显示驱动呈现。CPU framebuffer每帧先完整拷贝
到staging，读失败时不触碰旧物理图像；仅回写变化行。无3D/模式切换/硬件输入。


## v4 实际验证与性能反馈（2026-12-16）

原 xtask ARM 构建与 QEMU framebuffer 路径通过：实际扫描缓冲中持续出现
`StarryOS ARM32 /init: fb0 open/read/write/ioctl PASS`，
内核 framebuffer ACTIVE 和 early RETIRED 均为 true。原用户程序调用 ARM
open(5)、read(3)、write(4)、ioctl(54)，核对固定400x240/RGB888、
ARM32 fb_fix_screeninfo.smem_len offset20、line_length offset44，
并执行 close(6)。先前 open 返回未实现，修复仅为启用既有 sys_open/sys_creat
包装，继续委托原 sys_openat，不另写 VFS。creat 和完整错误/标志语义未验证。

v4 FIRM 大小9010176字节，SHA256
`b3a4bf451adeee31aec7c2b4ed00ae0fe15027698ac8f4633ba10dc7c152907d`。
用户实机确认同一 PASS 文本持续输出；同时指出早期控制台和fb0都明显缓慢，
可见刷新扫描线。实机通过功能检查不代表显示性能合格或无撕裂。
共享显示/平台6包的xtask Clippy共28项通过；完整kernel矩阵与独立unsafe审查仍待完成。

Linux对照固定于linux-3ds/linux提交7071ec29fd3ebd55d00a70cb6482e98d4702c5f2：
- arch/arm/boot/dts/nintendo3ds.dtsi声明240x400、stride720的原生simple-framebuffer。
- nintendo3ds_ctr.dts通过fbcon=rotate:1旋转文字。
- drivers/video/fbdev/simplefb.c使用ioremap_wc和cfb批量绘制/区域搬移。
- arch/arm/mm/proc-v6.S启用I/D缓存，缓存维护由原ARM后端完成。
原始源码：https://github.com/linux-3ds/linux/tree/7071ec29fd3ebd55d00a70cb6482e98d4702c5f2
本对照未实测Linux吞吐量；不能把Linux源码的配置当作本移植的运行证据。


## v5 显示优化与指令缓存

本次保持原fbdev刷新任务、TTY及GPU显示接口；没有变更原调度算法。

| 层次 | 代码位置 | 本次职责 | 保留的边界 |
| --- | --- | --- | --- |
| 通用文本组件 | components/axfb-console | column/fill默认仍逐像素绘制，允许硬件批量覆盖 | 不包含CPU、物理地址、旋转或调度 |
| ARM32架构 | components/axcpu/src/arch/arm | SCTLR.I启用；未标记地址空间切换时I-cache/TLB完整失效 | SCTLR.C仍关；不声称DMA数据缓存支持 |
| ARM32启动适配 | platforms/someboot/src/arch/arm | Normal/Uncached属性如实传递；永久根切换后启用指令缓存 | assembly入口仍要求I/D缓存关闭，单核 |
| 板级输出 | platforms/someboot/src/console/luma_framebuffer.rs | 8像素竖列打包24字节，按对齐u32写；清屏同样批量写 | 非对齐固件缓冲仍使用字节写；FDT物理资源不移动到CPU层 |
| 原GPU内存 | os/arceos/modules/axgpu/src/backing.rs | DMA快照对齐后用volatile u32读取，保留前缀/尾部字节 | 不构造与用户mmap冲突的引用；不承诺原子整帧快照 |
| 板级显示驱动 | drivers/ax-driver/src/display/luma.rs | 不变帧跳过旋转/显存写；变化帧按原生连续列及4像素小块更新 | 首次提交完整覆盖；handoff前不信任旧帧缓存；同步完成前DSB |

已观察：原xtask RealView显示构建成功；原ELF在QEMU EB MPCore启动，
原用户/init通过fb0正向检查。读取实际物理扫描缓冲并解码得到PASS，
ACTIVE和RETIRED均为1，另由GDB读取SCTLR=0x00801001（I=1,C=0）。
这是功能与寄存器证据，不是3DS刷新性能或真实cache时序证明。

v4在Old 3DS的功能检查由用户确认；v5实机速度、扫描线、冷启动和长期稳定性待反馈。
本次未实现WC显存映射、数据缓存、硬件双缓冲、VBlank、GPU加速或显示IRQ。
当前/init有意每秒输出一行；应比较重绘/滚动的完成速度，而不是把行间隔当作LCD刷新率。


### v5 交付证据

`StarryOS-old3ds-display-v5.firm`：9018368字节，SHA256
`27cd25e0ad8957f8cc989c54eb261940b42981d8563ea027292910d3fd6a8db8`。
原xtask Old 3DS显示配置构建通过，FIRM四分段/BSS/地址边界及摘要校验通过，
Windows独立Get-FileHash与打包器结果相同。

定向静态检查：ax-cpu、someboot、axfb-console、ax-gpu全部62项通过；
ax-driver含display的前45项通过。全驱动矩阵的sg2002-dwc2组合因离线缓存
缺少bit-struct 0.3.2而中止，后16项未运行。此前缺少pbkdf2 0.13.0，
经Windows下载并匹配Cargo.lock摘要后重跑驱动包；未更改TUN/代理。
这不是完整驱动/内核矩阵通过声明。受影响的ARM显示由原内核两种板配置构建
及QEMU原fb0路径覆盖。v5实机速度和稳定性仍待用户反馈。


## v5实机反馈与Normal-NC属性传递

用户报告v5依然明显慢于3DS Linux，故v5不能作为显示性能问题已解决的证据。
本次针对先前遗漏的显存属性：保留显存的Normal非缓存属性，寄存器维持Device。
Linux对照：
https://github.com/linux-3ds/linux/blob/7071ec29fd3ebd55d00a70cb6482e98d4702c5f2/drivers/video/fbdev/simplefb.c#L432
ARM属性说明：
https://support.arm.com/documentation/ddi0360/f/memory-management-unit/memory-attributes-and-types

### 放置与所有权

- ARM32 someboot的I/O登记项携带已验证范围与MemAttributes，初始身份/高地址别名
  以及最终boot根保持一致；只有显式发现的framebuffer存储采用Normal-NC。
- 新MemIf::mmio_region_flags纯查询把属性送到原HAL物理区域表及原ax-mm页表重建，
  不改原分配/调度算法。不再把全部非RAM资源无条件标成Device。
- 当前工作区的dynamic和dummy两个MemIf提供者均已更新；其他架构/未声明的
  MMIO仍返回原DEFAULT_MMIO_FLAGS。外部MemIf实现者需新增这个资源属性查询。
- 相邻同属性区域允许由原内存图合并，不能把此合并误判为混合属性；
  空间缺口、混合属性和后续冲突iomap请求必须明确拒绝。
- D-cache仍关闭，Normal-NC不意味着已实现数据缓存、GPU加速或垂直同步。

### 确定性反例

复用原QEMU launcher的--ram-framebuffer，新增--framebuffer-io仅用于让
模拟的显存不在guest声明的RAM中，走与实板相同的I/O映射路径。
QEMU物理RAM仍提供存储；FDT从RAM中排除05000000..05100000，
邮箱04ff0000仍在已保留的RAM，initramfs仍由原路径装载。
不引入诊断内核或另一套运行时。

在保存的v5原ELF上，GDB读取TTBR0，HMP逐级读取物理页表：
VA85000000 → PA05000000，描述符05000013，TEX=0/CB=0；
同一Normal-NC判定明确失败。GIC VA90101000保持10101013。
修复准备阶段已得到05000053（TEX=1/CB=0），但当时被相邻同属性
MMIO合并的查询缺陷阻断；该次不能算完整运行通过。最终完整证据另记。


### 最终QEMU属性证据

修正相邻同属性区间的查询后，原Starry进入真实/init，实际扫描缓冲解码
出现fb0 open/read/write/ioctl PASS，ACTIVE=1、RETIRED=1。
此时GDB读取TTBR0=01b34000、SCTLR=00801001；按此活动根逐级物理页表读取：

| 资源 | VA | PA | 小页描述符 | TEX/CB |
| --- | --- | --- | --- | --- |
| 显存 | 85000000 | 05000000 | 05000053 | 1/0，Normal非缓存 |
| GIC | 90101000 | 10101000 | 10101013 | 0/0，原强序属性 |

这次读取位于原运行时/用户进程阶段，不再仅是boot根。
旧v5在相同I/O资源条件下显存为05000013，Normal-NC断言失败；
最终新版本相同断言通过。QEMU不模拟真实显存带宽，不能据此报告刷新率提升。
原xtask平台/HAL4包42项Clippy通过，修改相邻查询后someboot16项复查通过；
ARM路径由实际原ARM构建与上述运行证明覆盖。


### v6 FIRM交付

原xtask Old 3DS配置构建通过。固件StarryOS-old3ds-display-v6.firm，
9018368字节，SHA256 `208a777a9c70ba54f1793ecea52cfa03b24416bd48edc6d7476d3a028847dc73`。
打包器分段/地址/BSS/摘要通过；Windows Get-FileHash独立复核一致。
功能源码提交1de7850；本地开发固件，尚未获得v6实机性能反馈。

### Linux滚屏说明的修正

此前把Linux优势概括成“区域搬移滚屏”过于绝对。simplefb确实提供
cfb_copyarea接口，但本次固定提交的fbcon.c:1086明确选择SCROLL_REDRAW，
不能据接口存在就认定普通滚屏使用显存区域搬移或硬件加速。
https://github.com/linux-3ds/linux/blob/7071ec29fd3ebd55d00a70cb6482e98d4702c5f2/drivers/video/fbdev/core/fbcon.c#L1080
Linux依靠字体旋转缓存、批量glyph blit与直接写原生显存布局；
fbcon_rotate.c会在字体/旋转改变时生成并复用fontbuffer。
https://github.com/linux-3ds/linux/blob/7071ec29fd3ebd55d00a70cb6482e98d4702c5f2/drivers/video/fbdev/core/fbcon_rotate.c#L19
当前Starry fb0仍有完整backing快照、整幅画面旋转和旧帧比较，
并且D-cache保持关闭；Normal-NC修复没有消除这些差异。
