# ARM32 依赖与平台编译接入

本批保留原静态键算法、DRM 服务算法与 IRQ 事务，只适配指令、C 原生字宽和平台接线。

## 静态键

工作区统一使用本地 static-keys 0.8.2 补丁，避免 Starry 与模块依赖分裂成两份实例。新增 ARM-state 小端 B imm24 / MOV r0,r0 标签；表为三个 32 位相对字段，JumpEntry 明确 repr(C)。裸机代码更新后执行 ARM11 cache/取指同步。原版 ARM32 编译已越过该依赖；尚未运行切换验证。来源及许可证随补丁保留。

## DRM 服务的原生字宽

DMA fence wait 回调使用 c_long；IRQ flags 使用 c_ulong；保留文件位置、纳秒和内部索引的 64 位计算，并在原生 C 字与内部值之间显式转换。32 位 hash 和 poison 指针不再溢出。
记录字段仍为原 C/Rust 镜像，ARM EABI 布局边界与 LP64 边界分别检查。修正 File 前缀、file_operations/VMA/fault 的 LP64 专用 padding，使同一对象的共享前缀在 32 位保持一致。PgProt 高位是 shim 的保护标记，不直接作为硬件 PTE。
原入口 cargo xtask clippy --package drm-kapi 四个既有 64 位目标通过，原版 ARM32 构建已越过该包。本批没有新增单元测试或运行 GPU；这不是完整 ARM32 C 二进制驱动 ABI 已验证的声明，其他 opaque 记录、PgoffT 及实际驱动交互仍需独立审查。

## 原平台中断接入

somehal ARM32 复用原 MMIO GIC backend、ACK/EOI/DIR 事务和 trigger 配置，进入原 IRQ domain 与 PlatOp。ARM32 驱动增加真实 CP15 同步与 MPIDR 读取，不采用非 AArch64 的 barrier stub。SP804 IRQ 只接管 someboot 已选中的同一物理设备，经原 FDT interrupt-parent 翻译和配置，并核对 boot/runtime IRQ。
原 somehal Clippy 共 12 项通过，包含新增 ARMv6K uspace 配置及既有目标。未做本批运行验证；ARM11 旧 GIC 的兼容声明与级联、Old 3DS 时钟仍需继续接入。沿用历史 AArch64Gic IRQ-domain 名称以避免破坏现有 API，其底层 MMIO 控制器协议可用于 ARM32。

## 当前阻塞与接续

原内核尚未链接或启动。接下来是 kprobe 的 ARM11 指令探针能力、kmod-loader 的 ELF32/REL 模块能力，以及后续原内核的 32 位接口。当前模块加载器明确拒绝 ELF32，不能只加一个 ARM 分支就宣称热加载可用。
测试交接仍见 arm32-validation-handoff.md；本批未更新此前 FIRM。
