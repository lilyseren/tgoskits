# ARM32 架构支持：范围与当前检查点

目标是沿用已有 AArch64/RISC-V 等后端的组件边界，为 TGOSKits 和 StarryOS 增加可复用的 ARM32 支持。ARMv6K 是首个具体目标，Old 3DS 是板级消费者；当前实现不代表所有 ARM32 CPU 均已支持。

## 代码归属

| 范围 | 归属与约束 |
|---|---|
| 寄存器、上下文、异常、MMU/TLB、缓存屏障 | ax-cpu ARM 后端；按架构能力区分，不内置 3DS 设备地址 |
| CPU-local 当前任务发布 | 使用 cpu-local 原 RuntimeAnchor 和切换事务，不创建平行的 current-task 机制 |
| 调度策略、任务与进程、内存管理算法 | 保留原共享 runtime 和 StarryOS 实现；架构后端提供其所需机制 |
| 启动与资源交接 | 满足 someboot/somehal 原契约，按平台提供内存、控制台、IRQ 与时钟资源 |
| FIRM、ARM9/ARM11 交接及 3DS 外设 | 板级消费者，不作为通用 ARM32 CPU 接口 |

## 当前实现与证据

已增加 ARMv6K base/integer-context、短描述符页表、32 位地址规范化边界、TPIDRPRW CPU-local 和实验目标注册。
保留原架构检查矩阵；ax-cpu/cpu-local/axbuild 共 57 项 clippy 检查通过。
外部独立诊断消费者在 QEMU ARM11 上验证页表事务、整数切换、真实 CPU-local 事务、IRQ 抢占中的 LR/SPSR 恢复和用户权限异常。
诊断程序的任务轮转仅用于发现后端错误，不能代替原调度器，也不作为共享 runtime 已启动的证据。首次旧版诊断得到的实机反馈不自动适用于当前后端。

原命令：

```sh
cargo xtask starry build --arch arm --target armv6k-none-eabi --config os/StarryOS/configs/board/old3ds-armv6k.toml --smp 1
```

已越过 someboot 的架构拒绝并生成静态 ARM ELF32 链接脚本；ARM32 架构运行时入口尚未实现。原 axbuild 为 ARM32 选择固定地址链接，其余原架构仍使用 PIE。
本批已修复 lwprintf 的 ARM C 编译/绑定、POSIX setjmp 存储声明和 buddy-slab DMA32 上界位宽问题；当前构建停在 ax-cpu 未实现的用户态能力与接口。C 存储声明和宿主检查不等于 ARM 执行或完整内核启动。依赖修补边界见 arm32-c-dependencies.md。
实验板配置与 rootfs 元数据不表示已提供可启动 StarryOS 或 ARM32 rootfs。
uspace、异常表、FP、TLS、虚拟化和 PMU 等未支持能力仍明确编译失败。

## 下一阶段与贡献边界

优先按原契约接通 someboot 的 ARM32 链接、地址布局、异常与最终映射栈，再启动原共享 runtime。
随后接通 StarryOS 用户地址配置、ELF32、Linux ARM ABI、TLS/信号及板级 I/O。
通用 ARM32 补丁与 3DS 板级配置分别审查；不能通过重写通用调度/进程层使单一设备运行而偏离原项目。
新的 ARMv7 等设备应复用共同机制并显式声明指令/硬件差异；不复制一整套后端或过早泛化未经验证的能力。

## 上游持续更新与新设备验收

- StarryOS 与共享内核保留原调度、任务、进程和内存管理实现。上游在这些模块的后续更新应继续适用于 ARM32，不建立并行实现来隔离变化。
- 新设备复用 ARM32 架构后端，通过原平台接口提供内存图、保留区域、启动资源、IRQ/时钟与控制台等配置。已有驱动覆盖的硬件差异尽量只需配置；新外设仍需驱动，指令版本差异按架构能力处理。
- 不可避免的指针宽度、ELF32 或 ARM ABI 兼容修改放在原模块正确边界，使用通用表达或已有架构分发，不以 3DS 条件侵入调度策略。
- 验收既看原 StarryOS 在首板运行，也看通用后端不含 3DS 地址/设备依赖、其他架构检查保留、板级配置可独立替换。当前尚未完成第二设备验证，也不声称已实现这些最终目标。

本检查点为本地开发草稿；低层 unsafe、异常和并发契约仍需领域审查及真实原内核运行验证后才能考虑上游合入。
