# 异步块设备初始化与 CPU online 的衔接

## 1. 实机证据与代码路径

用户在 v30 测试阶段提供的新照片显示，`Boot at ... UTC` 后立即在 `axruntime/src/fs/block.rs` 报 `failed to expand block runtime after SMP online: block I/O error`，下屏键盘尚未出现。这是启动阶段块设备生命周期错误，与 v29 进入 Bash 后的 TTY `todo!()` 不同。

### 1.1 可确认的问题

`BlockDevice::new_initializing` 允许 SD/MMC 初始化在队列任务中异步继续；其 Start 更新可以是 `WaitingForIrq`。`DeviceRef::bootstrap` 安装临时队列后允许返回尚未 Ready 的设备。initramfs 提供 `/init` 时，根文件系统选择不要求等 SD 完成发现。

`DeviceInner::online_smp` 却先检查 `DEVICE_READY`，不满足就立即返回 `BlkError::Io`。因此 CPU 启动快于控制器初始化时，可以把合法 Starting 状态当成失败。该入口也会在 SMP 功能启用、实际只有一个 CPU 的系统上调用。这个通用顺序缺口不以缓存错误为前提。

### 1.2 不能从照片确定的事

相同 panic 还可能来自真实 Failed 状态、控制器事件失败或队列数量不足；照片没有打印具体子分支。因此此候选针对已识别的 Starting/Ready 竞态，不能把它当成所有随机卡死的已确认根因，也不能把文字 `block I/O error` 直接解释为 SD 卡读坏了。

## 2. 修复与所有权

修复位于原 `ax-block` 生命周期层，不添加 3DS 条件，也不变更共享调度器、CPU 频率、缓存属性或 TMIO 寄存器操作。

### 2.1 原设施复用

在发出 OnlineSmp 事件前，调用原 `wait_until_ready(CONTROLLER_TRANSITION_TIMEOUT)`。已 Ready 的设备直接通过；Starting 的设备通过原状态通知阻塞，初始化成功后继续；Failed/Stopped 立即返回错误；超过已有的五秒上限仍失败。之后的控制器调用、队列数检查和资源发布保持原逻辑。没有固定 sleep、无限重试或伪造 Ready。

### 2.2 并发和失败

等待不持 `lifecycle_gate` 或队列锁。原 Ready 发布在生命周期锁下更新状态，以 Release store 发布；等待者以 Acquire load 检查，并通过已有通知消费协议避免检查后丢失唤醒。超时和失败仍由原生命周期拥有，新增错误日志只在就绪等待失败时指出设备和阶段，正常启动不增加刷屏日志。

## 3. 交付边界

本轮沿用 v30 的 TTY 修改、v29 initramfs、触摸参数和 rootfs，生成独立 v31 FIRM，保留旧文件供比较。

### 3.1 验证范围

执行原 xtask 的 ax-block Clippy 和 ARMv6K SD release 构建，检查差异及固件哈希。没有运行 QEMU；构建和静态检查不等于实机启动竞态已修复。该初始化衔接没有新增或替代系统调用入口。

### 3.2 实机验收与回退

首先确认相同启动链是否越过 CPU online 阶段并进入终端。若失败，新的错误级别日志可区分初始化就绪等待失败和后续扩展失败。持续随机卡死、SD 实际时序以及 Prepared 后 Bash 长延迟仍分别跟踪。选择旧 FIRM 即可回退，不重分区、不格式化、不改变 FAT32 或 rootfs 镜像。


本轮实际结果：原 xtask ax-block Clippy 6/6 通过，原 xtask ARMv6K SD release 构建通过；没有运行 QEMU，v31 实机结果待确认。
