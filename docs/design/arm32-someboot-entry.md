# ARM32 someboot 启动接入

原版 ARM32 构建已编译越过 someboot。arch/mod.rs、head.S 与 __arm_primary_entry 已装配，接原 prepare_primary/finish_primary/prime_entry。尚无完成链接的内核 ELF，不能记为启动通过。

Linux ARM 直接入口要求 SVC、小端、MMU/I/D cache 关闭，r2 为保留的 FDT。装载 PA/VA 来自原板配置。汇编清 BSS、建立 16 KiB 根与低向量 L2，开启翻译后才装栈、进入 Rust。初始窗口支持首 1 GiB 物理空间。

早期 MMIO 在实际访问前按页建立 Device/XN 映射，同时修正身份和高地址别名；拒绝重解释 FDT RAM。有限静态 L2 池只属于汇编初始根，不得被运行时分配器回收。最终页表经原通用页表/Ram 构造，保留 RAM、镜像、低向量与已登记设备，移除普通低地址身份映射，切到原启动栈和 prime_entry。
ARM32 镜像使用 1 MiB 映射对齐。原 Ram 增加 alloc_frames 连续/对齐分配以支持 16 KiB 根；分配算法仍是原启动分配器。

CPU boot trap 将 BootException 交给原 BootTrapHandler，避免读取未初始化 CPU-local。运行时普通向量安装退出 boot 模式。当前只支持主核，次核唤醒返回原 NotSupported。

当前时钟实现使用 FDT 描述的 SP804 两通道；固定同频时钟、电平 GIC IRQ，地址经原 FDT 总线翻译。不存在该设备时明确终止，不能代替 Old 3DS SoC 时钟。参考 [SP804 TRM](https://documentation-service.arm.com/static/5e8e2102fd977155116a4aef)。32 位源经 IRQ-off 采样扩展，elapsed 保留 64 位计数；必须至少每个硬件回绕周期采样一次，遗留 usize tick/deadline 接口长时限仍待审查。

当前编译推进至驱动层，static-keys 缺少 ARM 分支，drm-kapi 存在 32 位 C 类型/布局假设。ax-driver 复用现有 PL031 设备驱动到 ARM32。somehal/axplat-dyn 的 ARM32 集成仍未完成，原共享 runtime 尚未运行。
后续必须核对 GIC 的 interrupt-parent、级联与 IRQ 域；新用户根须保留特权 VA 0 向量页及高地址内核映射，只复制高地址范围不足够。
Old 3DS 仍需真实启动资源/FDT、SoC 时钟和输出通道，再打包原版内核。本批未运行新增 QEMU、回归或实板测试，未更新此前交付的 FIRM。
