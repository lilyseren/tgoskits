# TTY 限时读取修复候选

## 1. 问题和边界

v29 用户实机进入自有 glibc Bash 后，在 `ldisc.rs` 的非规范输入 `VTIME > 0` 分支触发 `todo!()`。此次仅补共享 TTY 的限时读取路径；此前随机早期启动卡死和 prepared 后长延迟没有得到因果解释。

### 1.1 原有路径

ARM `read(3)`、`readv(145)` 经 `sys_read`/`sys_readv`、`FileLike::read`、`File::read`、打开的设备驱动和 `Tty::read_at` 进入 `LineDiscipline::read`。行规程已处理规范输入与无时限 MIN 输入，但带 TIME 的用户设置会令内核 panic。

### 1.2 方案比较

删除断言、强制 TIME 为零或修改 Bash 都会掩盖协议需求。仅返回不支持可遏制 panic，但不能提供 Bash 所请求的限时读取。选择在现有设备打开描述与文件流读取边界增加可选的等待策略，由原 TTY 拥有这次请求的计时，复用已有 `poll_io`、`block_on_user_timeout` 和原运行时调度器。没有新后台线程、全局定时表、用户态特判或板级地址。

## 2. 所有权与语义

以 [Linux v6.12 n_tty_read](https://github.com/torvalds/linux/blob/v6.12/drivers/tty/n_tty.c#L2200) 为固定对照。TIME 的单位为十分之一秒。

### 2.1 请求生命周期

文件层保留权限检查、目的缓冲区和实际传输回调；驱动只借用回调，不保留它。TTY 的每次调用在栈上保存最小字节数、超时间隔和已传输计数，不把读取计时放入共享终端。TIME=0、规范模式和 PTY master 继续原路径。TIME>0 的行规程尝试只搬移已就绪的数据；MIN=0 从请求开始计时，MIN>0 在首批数据前无限等待，之后每次传输重新开始间隔，累计到 min(MIN,count) 返回。非阻塞描述不等待；超时返回已传输数，尚无数据时为零；信号或错误在已有进展时返回短读取，否则返回错误。

### 2.2 锁与取消

Termios 在进入等待前取得快照；不持行规程锁或 termios 锁阻塞。实际读取仍由原行规程锁串行化。输入生产者先发布环形缓冲再唤醒；原 poll future 先登记再检查，关闭登记竞争窗口。超时和信号由原用户等待边界完成，future 析构取消登记；没有残留定时回调修改已结束请求。输入数据和超时竞争时沿原等待设施的就绪优先次序处理。

## 3. 验证与交付范围

用户的 v29 Bash 实机已提供旧实现的确定失败证据；相同启动流程是此候选的第一项实机验收。

### 3.1 必要检查

执行受影响 `starry-kernel` 的项目 Clippy、固定工具链格式化以及原 xtask ARMv6K SD 构建；复用 v29 initramfs 和 rootfs，不重复构建用户态或运行 QEMU。静态与构建结果不能代替限时读取、短读取和信号中断的真实系统级验证，最终交付分别记录。

### 3.2 限制与回退

此候选尚需实机确认 Bash、超时以及 MIN/TIME 组合，不能宣称完整 Linux TTY 兼容。读取期间并发更改 termios 的行为、共享终端并发读者以及原有 poll 的 MIN/TIME 就绪规则未在本次得到完整验证。若失败可选择旧 FIRM；SD 文件、只读 rootfs 和本机校准文件不变。没有变更 ARM32 缓存策略和共享调度算法。候选不作为已完成独立领域审查或主线合入证明。


本轮 ARMv6K SD release 原 xtask 构建成功；定向格式化与差异检查通过。
`cargo xtask clippy --package starry-kernel` 的首个 AArch64 检查因环境缺少
`aarch64-linux-musl-gcc` 停止，尚余 83 项，不能标为 Clippy 通过。
项目 Clippy CLI 无目标筛选参数；未为绕过门禁修改检查器，也未安装无关工具链。
没有运行 QEMU；候选的 VTIME、信号及 Bash 实机验证仍待完成。
