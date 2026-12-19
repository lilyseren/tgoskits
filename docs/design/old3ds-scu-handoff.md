# Old3DS 单核缓存一致性交接修正

v27 修正 FIRM transport 到原 someboot 入口之间缺失的 SCU/AMP 状态交接。它是随机启动卡死的实机候选修复，尚未确认该缺口就是所报卡死的根因。

## 1. 交接条件

`scripts/axbuild/support/old3ds-arm11.S::_start` 在翻译和缓存关闭的物理环境进入原内核。原 ARM32 后端目前只拥有单个 CPU 的 L1 维护能力，因此 transport 应建立明确的单核状态，而不能把固件的 SCU 状态当作已知复位值。

### 1.1 已有缺口

此前 `_start` 只在主核清理 L1 并关闭 MMU/I/D cache，未处理 `ACTLR.SMP` 和 SCU。非主核若进入此 transport，会在清理缓存前停驻。代码中没有建立固件一致性状态与后端单核假设之间的交接证明；但尚无本次失败实机的 ACTLR/SCU 寄存器快照，不能断言它们在失败时一定非零或导致了卡死。

### 1.2 硬件依据

ARM DDI0360F 的 AMP/SMP 转换要求在屏蔽中断、清理并失效数据缓存之后退出 SMP 模式，再执行 DSB。参见 [ARM 辅助控制寄存器说明](https://support.arm.com/documentation/ddi0360/f/control-coprocessor-cp15/register-descriptions/c1--auxiliary-control-register?lang=en)。本地参考 `reference/firm_linux_loader/arm11/source/start.S` 同样在进入 Linux 前关闭 SCU 并失效旧 tag；这里只参考交接方法，不复制它的内核或 rootfs。

## 2. 修正边界

只在 Old3DS FIRM transport 中建立状态，板级地址没有进入通用 ARM32 后端。原调度、页表、内存分配、定时器算法和内核二进制均保持 v26 的版本。

### 2.1 状态顺序

`_start` 在中断屏蔽下清理/失效本核 L1、关闭缓存和翻译、失效 I-cache/TLB、清除独占预约，随后清 `ACTLR.SMP` 并执行 DSB/ISB。非主核停驻；主核保留 SCU 其他控制位，仅清使能位，DSB 后写 `SCU_INVALIDATE_ALL`，再 DSB 后进入原邮箱和 someboot 路径。

SCU 物理地址 `0x17e00000`、tag 寄存器偏移 `0x0c`、两核四路掩码 `0xff` 仅适用于本 Old3DS transport。前提仍是加载器已使其他固件 CPU 静止；这段代码不启动、不同步或支持原内核 SMP。不能把它复用于正在运行多核消费者的系统。

### 2.2 性能与回退

原 someboot 后续仍按已有协议开启 I-cache/D-cache，保留 v26 的 Error 日志级别、v25 bootstrap/rootfs 及手动 `./weston.sh`。没有加入延时、后台探针或调度器分支。可换回 v26 FIRM 回退；SD FAT32 和镜像内容不被本修正修改。

## 3. 验证记录

本修正的可本地验证部分是 transport 汇编和 FIRM 结构；SCU 状态及启动稳定性必须由实机确认。QEMU 不能代替 Old3DS 的固件遗留状态证明。

### 3.1 本地证据

`scripts/package-old3ds-starry.py` 重新汇编并链接 transport，使用已有 v26 原 xtask release ELF 和 v25 CPIO 打包，检查全部 FIRM 段的边界和 SHA-256。此次没有重新构建 Rust 内核，也未运行 QEMU；无 Rust 源码变更，不重复 Rust Clippy 矩阵。

### 3.2 实机验收

需要连续数次完全关机再启动，覆盖短时间内重复启动，到 Bash 后执行普通命令。一次成功不足以证明偶发问题消失；若仍失败，撤销本候选的根因假设并保留失败阶段，不把新的最后一条日志当作根因。v27 尚无实机结果。


### 3.3 后续实机反馈

用户报告名为 v27 的固件仍卡死，未另外提供本次实机文件的 SHA。
此前的交接缺口不能视为已确认根因，v27 不作为启动稳定性通过证据。
下一项受控缓存策略比较见 armv6k-cache-policy-v28.md。
