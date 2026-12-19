# v31 当前 ARM32 代码的 QEMU 重复冷启动记录

## 1. 结果

测试代码基准为 `5ef213498fd0fc7ffe020b0b023507e362721dba`。原 xtask 按 RealView 配置构建同一 ARM32 后端与共享内核，使用 QEMU 8.2.2；不是直接在 QEMU 中加载 3DS FIRM。

### 1.1 三组实际运行

| 配置 | 次数 | 成功标准 | 结果 |
| --- | --- | --- | --- |
| RealView EB / SP804 / bootstrap musl Bash | 30 | 进入交互 Bash，向 UART 发送分段拼接的 printf 命令，收到实际输出标记 | 30/30，无 panic 或停滞 |
| RealView EB MPCore / 私有定时器 / bootstrap musl Bash | 30 | Bash 连续执行五次 BusyBox sleep 0.05，再输出标记 | 30/30，无 panic 或停滞 |
| RealView EB / SP804 / 新 rootfs 的 glibc 硬浮点 Bash | 30 | 经 glibc 动态加载器启动实际 Bash，并完成 UART 命令往返 | 30/30，无 panic 或停滞 |

每次启动为独立 QEMU 进程，35 秒超时。成功标记在输入命令中分为两段，串口输入回显不能满足判定。所有成功实例均退出，未保留后台模拟器。没有失败实例，因此没有可供 GDB 调试的卡死现场。

### 1.2 构建与文件身份

原 xtask 构建命令：`cargo xtask starry build --arch arm --target armv6k-none-eabi --config os/StarryOS/configs/board/qemu-realview-eb-armv6k.toml --smp 1`，沿用发布构建参数。运行沿用已有 `scripts/run-armv6k-realview.py` 的 ARM transport。

测试 ELF SHA-256：`961e9e26d605a2a18df37c2f0a7ec7955f612775e022c581ff1c9bc1b6027eb4`。

三组 initramfs 摘要、每轮结果和串口日志保存在交付证据包；glibc 组同时记录实际 Bash、加载器及依赖库的摘要。原 v29 initramfs 与 SD 镜像未覆盖。测试 ELF 和 map 单独保存到 `target/diagnostics/v31-realview`，旧 3DS ELF 已事先保存在 `target/diagnostics/v31-old3ds`。

## 2. 可用结论和边界

结果说明这三组条件下没有复现启动停滞，并不等价于实机问题修复。

### 2.1 与当前实机环境的差异

QEMU 的 RealView 没有 3DS TMIO、CODEC、Luma 引导交接或实际 SD 卡。使用临时串口启动脚本替代触摸键盘前端；glibc Bash 和依赖文件复制到临时 initramfs 的独立目录，通过加载器 `--library-path` 启动，未经过实机 FAT32 → loop → ext4 的读取路径。普通定时器组的串口能交互；MPCore 组因没有外部 IRQ 级联驱动，使用保留的 HAL 串口输出及 Bash 自动命令。

### 2.2 仍未证明的部分

不能据此把剩余问题归为硬件故障，也不能验证实际 ARM11 的缓存一致性、总线时序、3DS 外设中断与卡初始化条件。更早版本的随机停滞仍未排除；新的 v31 实机照片则明确报告 tmio-sd 就绪失败，约在 Boot 行后一秒多出现，早于五秒等待上限。

## 3. 下一步错误定位

v31 已保留 Starting 等待，但真实错误仍被 SD/MMC 到块设备边界折叠成 `Io`。

### 3.1 最小诊断变更

在原 SD/MMC 初始化失败分支输出已有的完整协议错误和推进原因，然后保持原 Failed 发布与错误映射。正常启动不增加日志，没有重试、延长超时、吞错或把设备伪装为 Ready。此变更只为下一次实机失败保留具体原因，不宣称修复卡死。

### 3.2 证据保存

Windows `dist/StarryOS-v31-qemu-coldboot-evidence.zip` 包含 90 轮串口日志、结果和本地运行脚本；`StarryOS-v31-qemu-coldboot-results.json` 保存版本、摘要和分组统计。已对每组成功实例的 PID 检查，无仍运行的 QEMU。重复生成的 raw 内核副本核对相同摘要后去重，保留一份测试内核。


v32 的诊断上报改动：原 sdmmc-protocol xtask Clippy 4/4 通过，原 ARMv6K SD xtask release 构建通过。90 次 QEMU 运行验证的是加入这三行日志之前的 v31 代码，不是 v32 的实机验证。
