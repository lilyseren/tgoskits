# ARM32 someboot 静态链接检查点

## 问题与边界

原 someboot/build.rs 在 Arch 转换时拒绝 arm，链接模板也没有 ARM ELF32 输出。本补丁扩展原 LinkerArch/render_linker_script 与 Build::prepare，不引入新的启动加载器、HAL 或调度器。
当前只完成静态镜像链接契约；ARM32 的架构运行时入口、最终地址空间、异常分发和用户态仍需后续实现。构建越过架构名称拒绝不能算 StarryOS 启动成功。

## 复用与差异

所有架构继续使用原 text/rodata/data/BSS/percpu/资源模板，保持共享符号 ABI。ARM 后端只定义 ELF32、装载地址关系、ARM unwind 段和未实现能力拒绝。
AArch64/LoongArch/RISC-V 原动态 RELA 入口不适用于尚无 ARM32 relocator 的代码；本阶段选用固定物理装载地址和静态重定位目标。动态镜像、动态修补和 kernel TLS 明确拒绝，不将未实现能力默认为无动作。
axbuild 的 BareKernelLinkMode 统一选择 ARM 静态链接，其余原架构保留 PIE；StarryOS 与 freestanding ArceOS 复用同一选择入口。静态模式仍保留原 linker.x、_head 保活及节回收参数，不能仅删除 -pie 导致丢失共享链接契约。

## 地址与所有权

平台配置通过 SOMEBOOT_ARM_KERNEL_LOAD_PADDR/VADDR 显式提供物理装载和虚拟链接基址。CPU 后端不包含 3DS 地址，也不猜测默认 RAM 基址。链接器检查 32 位宽、4 KiB 对齐和最终镜像范围。
Old 3DS 实验配置声明 PA 0x23f00000、VA 0xc0000000；这是固定镜像链接位置，不表示物理直映窗口、用户空间或 TTBR 分割已全部实现。
ENTRY(_head) 为 ELF 虚拟入口，_kernel_entry 为相应物理装载入口，供板级镜像传输使用。
PT_LOAD 的 RWX 是启动镜像容器约定，复用原单段传输方式；运行时页权限仍由原 MMU 映射按 text/rodata/data 边界建立，不能把该容器权限等同于最终地址空间权限。

## 失败、兼容与回滚

地址缺失或无效、hv/EFI/kernel TLS 请求以及动态段均失败，不写设备、不改变持久状态。原四架构模板不改变输出语义。
平台入口未来必须满足原 prepare_primary/finish_primary/prime_entry 的顺序；本补丁不提供返回常量的 ArchTrait 占位实现。
固定高虚拟地址链接后的普通 Rust 代码可能访问高地址静态数据；在 MMU 尚未建立时，不能从物理入口直接调用这些 Rust 函数。后续入口必须先提供有效的引导映射与可用栈，再明确交接到原共享初始化；临时与最终页表、内存资源和地址转换的所有权仍需独立实现与验证。
风险为启动/链接契约变化；目前仅本地开发提交，不合入或发布。正式上游贡献前需完成后续架构实现及领域审查。回滚为撤销本组链接/配置改动，不影响已交付旧诊断固件。

## 验证

扩展原 linker_templates 检查，调用真实 ARM assembler/linker，用两个不同布局核对 ELF32/ARM、虚拟入口、物理 PT_LOAD 和 BSS/启动栈内存大小，并检查拒绝 TLS/动态段。
这些是宿主链接证据，不能证明 ARM 指令执行、MMU 切换或 StarryOS 运行。原四架构 clippy 与原标准库测试按项目 xtask 入口检查。

本地实际结果：someboot 16 项、axbuild 1 项、ax-posix-api 13 项 clippy 均通过；RUST_TEST_THREADS=1 cargo xtask test --since d38b392 选择的 22 个包全部通过，含 ARM 链接与 C ABI 回归。
默认并行执行曾触发原 AArch64 测试 helper 时间戳临时目录重名，串行执行不代表该 helper 的并行问题已修复。未修改断言或跳过用例。完整 StarryOS 和 ARM32 运行时仍未启动。
