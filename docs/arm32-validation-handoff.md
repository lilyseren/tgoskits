# ARM32 后续运行验证交接

当前只做功能实现和必要编译检查；本清单供独立测试会话使用，不表示已经执行或通过。

## 当前实现与阻塞

- CPU 后端：SVC/IRQ/abort 入口、UserContext 返回、用户 TLS、异常表修复、用户原子访问、VFPv2 eager 保存/恢复已写入原 ax-cpu。
- 回溯：ARM-state r11 帧链、ARM/Thumb 返回地址调整与 AXBT ARM 架构标签已补入原组件和生成器。
- 原版构建在 ax-cpu/axbacktrace 后继续，someboot 架构模块已接入并参与原版编译，当前已推进到驱动层的 32 位 ABI 错误；原版内核尚未启动。
- Windows 独立诊断消费者有上一阶段未完成验证的改动，不能当作本次交付固件；此前固件不因此获得新入口的运行证明。

## 必要的运行验证

1. ARM 异常入口：用户 SVC 往返、用户 IRQ 返回、内核嵌套异常，检查 r0-r12、SP/LR、PC/CPSR 和 SVC SPSR 未损坏。
2. TLS：TPIDRURO/TPIDRURW 用户现场互不串用，TPIDRPRW 的 CPU-local 锚点保持不变。
3. 异常表：普通用户复制缺页后走原 fault handler；nofault 复制和原子访问失败时返回错误且不进入可睡眠慢路径。
4. VFPv2：使用原 runtime 任务交替写 D0-D15/FPSCR，切换和 clone 后逐项对照；测试 FPEXC.EX/FP2V 的条件现场。当前诊断固件未启用 fp-simd，不能替代此项。
5. 回溯：原编译器生成的非叶 ARM 函数帧与 AXBT 符号可对应。现仅支持 ARM-state 内核 r11 帧链，不能据此宣称 Thumb 内核回溯支持。
6. 待 someboot/somehal 接通，确认原 runtime 初始化，再确认 StarryOS 初始化；这些节点与单独 CPU 消费者严格区分。

原版构建入口（WSL Ubuntu-3DS，用户 codex）：

```sh
cd /home/codex/projects/3ds-rustos/tgoskits
. /home/codex/.config/wsl-proxy.sh
. /home/codex/.cargo/env
cargo xtask starry build --arch arm --target armv6k-none-eabi --config os/StarryOS/configs/board/old3ds-armv6k.toml --smp 1
```

保留日志 `/home/codex/projects/3ds-rustos/starry-arm32-build.log`。尚无可供启动的原版 ARM32 内核产物，不应把旧独立 FIRM 的启动当成该命令成功。

新增待测：原 someboot 高地址入口、UART Device 页映射、16 KiB 根分配、最终根与栈交接、无 CPU-local 的 boot trap。SP804 回绕/频率/IRQ、GIC 父域和用户根低向量保留尚待接通验证；Old 3DS 不能使用 SP804 代替 SoC 时钟。

最后一次原版构建：someboot 和 ax-driver 的前述错误已越过；当前 static-keys 失败 3 项，drm-kapi 失败 123 项。日志保存于项目上级 starry-arm32-build.log。不得禁用原共享功能或伪造启动标记来绕过这些错误。
