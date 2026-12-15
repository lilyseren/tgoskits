# ARMv6K 用户态与异常入口设计

目标是实现原 ax-cpu 的 UserContext、ReturnReason、trap hooks 和 nofault 表契约，不实现新的系统调用处理器或调度策略。当前仅支持小端 ARM11 MPCore、单核、无内核 TLS，支持可选 VFPv2 现场保存、TTBCR.N=0；其他能力继续拒绝。

## 所有权与边界

- 平台拥有页表、低异常向量别名与启动栈；必须将 ax-cpu 的向量页映射到 VA 0，保留原高地址代码、SVC 栈与上下文对象，才可启用入口。ARMv6 不假设 VBAR。
- ax-cpu 拥有异常机器镜像与 ARM 指令。SRS 将异常 PC/CPSR 保存到 SVC 栈，普通内核异常在同一任务栈进入原 runtime hook。独立保存被打断 SVC 的 LR 与 SPSR，不能只保存异常模式 LR/SPSR。
- UserContext::run_unchecked 保存内核调用边界后返回用户态；异常把完整用户镜像写回该对象，并回到原 Rust 调用点。原 runtime/StarryOS 决定 syscall、缺页或调度处理。
- CPU-local TPIDRPRW 永远不作为用户 TLS 保存；TPIDRURO 与 TPIDRURW 分别保存。进入用户前强制 USR、IRQ 可接收、FIQ/异步 abort 屏蔽和小端，清除不支持的执行控制位。
- 同步异常返回使用原 ReturnReason。IRQ 使用 ARM 向量号 6 进入原 trap hook，平台据此领取控制器事务；该值不是 GIC 硬件 IRQ ID。

## 访问与恢复

ARM11 MPCore 的 CP15 c7/c8 user-read/user-write VA→PA 操作及 c7/c4 PA 结果用于真实权限探测。调用方持 IRQ 关闭，保护 CPU 的共享结果寄存器；不写用户页，也不另建软件页表或恒定成功实现。
普通 user_copy 的逐字节 load/store 使用原 __ex_table；内核 nofault copy 和用户 u32 原子访问使用 __nofault_ex_table。内核 abort 先尝试 nofault 修复，再调用原缺页处理，最后普通修复。表记录使用字段相对偏移，不初始化可写的全局修复表。
LDREX/STREX 操作有有界重试和 ARMv6 CP15 屏障；退出失败/异常及任务切换清除独占状态，避免跨执行上下文遗留。

## 证据与风险

依据 ARM11 MPCore TRM DDI0360E 3.4.19（VA→PA）、ARMv6 异常模式/返回规则，以及仓库现有 AArch64/RISC-V 用户上下文、异常表与 hook 实现。
本地草稿按原工具链编译并检查布局、链接和真实 ARM 指令；硬件入口、异常修复与任务交错只有执行后才计通过。若原共享 runtime 暂不能启动，可迁移既有诊断消费者到真实 ax-cpu 入口检查同一机制，但不扩展其调度或 OS 功能。
低层 ABI/unsafe 需要领域审查后才能上游合入。异常页或栈缺失视为平台契约错误，不通过空处理器、关闭必要功能或忽略 fault 继续运行。回滚使用本地提交及保留的旧固件，不写设备存储。

## VFPv2 实现与执行边界

`fp-simd` 沿用原 TaskContext 的 eager 切换与 clone 接口，现场属于原 runtime 的任务，不另建 FPU 调度器。
保存 D0-D15 的 FSTMX 格式、FPSCR、FPEXC；EX/FP2V 指示的 FPINST/FPINST2 条件保存。
恢复先清 EX 并开启 EN，装入寄存器，最后恢复异常状态。内核继续 soft-float；用户浮点现场跨内核入口保持在硬件，任务切换才保存/恢复。
原 clone 调用点已经关闭 IRQ 并固定当前 CPU，ARM 后端维持这个契约。boot::init_trap 在每 CPU 首次安装向量时清除固件浮点现场。
无 fp-simd 的用户入口禁用 CP10/11，防止用户继承固件状态。

参考 [VFP11 TRM](https://documentation-service.arm.com/static/5e8e227c88295d1e18d377ac)，尤其寄存器文件、FPEXC 和上下文切换规则。
这实现了现场传递，不包含 VFP11 特殊操作数 bounce 的软件浮点仿真；该类异常仍交给原异常路径，不能宣称完整 Linux 浮点兼容性。

实现后的原版 StarryOS ARM32 构建已不再报 ax-cpu 浮点 guard 和 axbacktrace 缺少 ARM 分支；当前失败在 someboot 尚无 ARM 架构模块。
未运行新增 QEMU、回归或实板测试；不能把编译推进记成运行通过。
