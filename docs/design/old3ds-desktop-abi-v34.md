# ARM32 桌面启动修复 v34

## 1. 可复现问题与责任层

### 1.1 用户态显示后端

自有 Weston 16 fbdev 后端曾拒绝 RGB888/BGR888：Weston 全局格式表未填这两种格式的 Pixman 代码。集成脚本按字节序给 Weston 格式表补全 Pixman 24 位元数据，使后端创建 renderbuffer、渲染器反查格式和捕获信息使用同一格式事实。只补后端局部副本仍会在首次 repaint 的反查中触发断言，因此未采用该方案。配置旋转名称改为 Weston 16 接受的 `rotate-90`。后端在 shutdown 阶段撤销快捷键并清空引用，避免核心释放所有 bindings 后 destroy 再释放一次。

QEMU 旧现场的用户 PC 为 0x21805c，映射到 libwayland-client 的 wl_list_remove；LR 为 libweston 的 weston_binding_destroy 返回位置。这是退出清理错误，不是 ARM11 内核卡死。

### 1.2 ARM32 timerfd 二进制接口

ARM 旧 timerfd_settime/gettime 使用四个 i32，合计 16 字节；原入口错误地使用两个 time64 timespec，读取或写出 32 字节。新入口显式转换布局，仍由原 Timerfd 对象拥有定时器状态；time64 编号复用原 64 位实现。不新建调度器或定时器后台任务。输入先复制，时间和 flags 校验在查找 fd 前执行，输出错误不回滚已设置的定时器。

Linux 6.12 基准：[timerfd 实现](https://github.com/torvalds/linux/blob/v6.12/fs/timerfd.c)、[ARM 编号表](https://github.com/torvalds/linux/blob/v6.12/arch/arm/tools/syscall.tbl)。旧编号 353/354 对应 time32，410/411 对应 time64。凭据 208/210 与 epoll_wait 252 接入原共享实现。

## 2. 验证与边界

### 2.1 确定性失败证据

`apps/starry/qemu/armv6k-musl/desktop-abi.c` 直接调用系统调用。修复前原内核 QEMU 的 timer-red2 日志稳定报告 time32 设置 EINVAL、gettime 写坏保护区、time64 ENOSYS 和错误优先级不符。凭据及 epoll 的前次红绿证明已记录于 v34-abi-red/fixed1 日志。

### 2.2 验收边界

目标内核通过原 `cargo xtask starry build` 构建，RealView 传输脚本只提供真实 ARM 交接和板级资源。UART 与合成 framebuffer 的测试同时存在；UART 场景无法证明 Old 3DS 的 fbcon 释放与恢复。未完成 ARM32 标准 test-suit 门禁时，不宣称完整 Linux ABI 兼容。

真实 SD 速度、触摸延迟、ARM9 手动或自动捕获、随机冷启动卡死仍需实机验证。FAT 扇区复用具有独立计数回归；不能把 128 次读取降为 1 次等同于整机快 128 倍。输入前端采用有界批量读取并统一重绘，不丢弃输入。

## 3. glibc Bash 后台任务退出

### 3.1 最小现场

`true & wait` 在原初始限制下稳定产生 SIGSEGV，PC 对应 Bash jobs.c 的 pshash_delindex，后台状态 storage 为 NULL。原 Rlimits 默认 RLIMIT_NPROC 的 soft/hard 均为 0。glibc 的 _SC_CHILD_MAX 返回 0，使 Bash bgp_resize 不分配 storage。直接 prlimit64 查询确认该值；调试 wrapper 将限制设为 unlimited 后 exec 同一 Bash，同一命令通过。wrapper 仅用于因果验证，不安装到发行镜像。

### 3.2 初始策略与兼容边界

在原共享 Rlimits 默认值中显式设置 RLIMIT_NPROC 为无限，不在 Bash 中绕过 sysconf，也不设板级特例。Starry 当前没有 Linux fork_init 按全局 max_threads/2 推导的初始进程配额，因此不复制一个无来源的固定数字。Linux 6.12 的 fork_init 会在 INIT_RLIMITS 的初始 0 后设置非零值；Starry 的 unlimited 是明确的初始策略差异。后续对有限 NPROC 的逐用户计数及 fork/clone 拒绝尚未实现，本次不宣称其完整兼容。

参考：[Linux fork_init](https://github.com/torvalds/linux/blob/v6.12/kernel/fork.c)、[Linux INIT_RLIMITS](https://github.com/torvalds/linux/blob/v6.12/include/asm-generic/resource.h)。该修复同样改变 ugetrlimit/旧 getrlimit、prlimit64 和 /proc 资源限制观察到的初始值，进程与线程仍复用原资源所有者。

## 4. 本次执行证据

### 4.1 原内核与真实用户态

原 `cargo xtask starry build --arch arm --target armv6k-none-eabi --config os/StarryOS/configs/board/qemu-realview-eb-armv6k-fb.toml --smp 1` 最终构建通过，日志 v34-qemu-final-limit-build.log。qemu-v34-final 同一次启动依次运行直接 ABI probe、原 glibc Bash 的 `true & wait`、Weston 16 与 Wayland Terminal。得到 ARM32_ABI_PROBE_PASS、__BASH_JOB_DONE__。观察到真实窗口，键盘输入 AAAABBBB 显示正确；终端命令创建的证明文件在 Ctrl+Alt+Q 后从原 Bash 读回，GUI_INPUT_AND_CTRL_ALT_Q_PASS，Weston 退出码 0，无父 Bash SIGSEGV。

QEMU 使用真实 PL011/UART 传输和原 PTY 前端、合成保留 framebuffer。直接启动实际 fbdev backend 验证图形；不把它记作实机 `./weston.sh` 的 fbcon 所有权交接验证。没有使用调试 wrapper 修改最终镜像资源限制。

### 4.2 静态检查与未完成项

原 cargo fmt 及 include 子树的定向 Rustfmt 完成。cargo xtask clippy --package starry-kernel 在 AArch64 base 的 lwprintf-rs 构建前置失败：缺少 aarch64-linux-musl-gcc；任务工具 fail-fast，余下 83 项未运行。ARMv6K release 的 -D warnings 构建不能替代完整 Clippy 矩阵。前次 axfs-backends/someboot 23 项 Clippy 及 FAT 的 19 个受影响包标准测试通过。

尚无 ARM32 标准 Starry test-suit 的完整门禁，故下表不把直接 probe 或应用验证提升为完整 syscall 兼容确认。冷启动随机卡死、ARM9 实际捕获、SD 实际速度及触摸延迟未实测。clock_getres_time64、fstatfs64、fchown32 的 ENOSYS 仍有运行日志，不宣称 ABI 已齐全。

| 系统调用/编号 | Linux 基准与稳定链接 | Linux 可观察语义 | StarryOS 入口与调用链 | 实现结论 | 测试与证据 |
| --- | --- | --- | --- | --- | --- |
| setresuid32/ARM 208 | [v6.12 sys.c](https://github.com/torvalds/linux/blob/v6.12/kernel/sys.c) | -1 保留、凭据变更、无权限恢复 EPERM | ARM dispatch → sys_setresuid → 原线程凭据所有者 | 无法确认 | probe 验证 root 保留、子进程降权和拒绝恢复；标准门禁未执行 |
| setresgid32/ARM 210 | [v6.12 sys.c](https://github.com/torvalds/linux/blob/v6.12/kernel/sys.c) | -1 保留、组凭据变更、权限检查 | ARM dispatch → sys_setresgid → 原线程凭据所有者 | 无法确认 | 同一 probe 独立验证组变更及拒绝恢复；标准门禁未执行 |
| epoll_wait/ARM 252 | [v6.12 eventpoll.c](https://github.com/torvalds/linux/blob/v6.12/fs/eventpoll.c) | 空队列超时、就绪事件、maxevents/fd 错误 | sys_epoll_wait → 原 sys_epoll_pwait，空 mask → 原 epoll 对象 | 无法确认 | 空队列、管道事件与 64 位 data、EINVAL/EBADF 直接 probe 通过；标准门禁未执行 |
| timerfd_settime/ARM 353 | [v6.12 timerfd.c](https://github.com/torvalds/linux/blob/v6.12/fs/timerfd.c) | time32 输入/旧值，先复制再校验/查 fd；更新后输出可失败 | sys_arm_timerfd_settime32 → set_timer → 原 Timerfd | 无法确认 | 同一 probe 修复前 EINVAL，修复后到期可读；保护区和错误优先级通过；标准门禁未执行 |
| timerfd_gettime/ARM 354 | [v6.12 timerfd.c](https://github.com/torvalds/linux/blob/v6.12/fs/timerfd.c) | 16 字节旧布局和剩余时间 | sys_arm_timerfd_gettime32 → Timerfd::gettime → VM 写出 | 无法确认 | 修复前保护区被改写，修复后通过；标准门禁未执行 |
| timerfd_settime64/ARM 411 | [v6.12 timerfd.c](https://github.com/torvalds/linux/blob/v6.12/fs/timerfd.c) | 32 字节 time64 布局；输入错误优先于 flags/fd | sys_timerfd_settime → set_timer → 原 Timerfd | 无法确认 | 旧入口 ENOSYS，新入口直接设置通过；其他架构同函数错误优先级改变，未全矩阵验证 |
| timerfd_gettime64/ARM 410 | [v6.12 timerfd.c](https://github.com/torvalds/linux/blob/v6.12/fs/timerfd.c) | time64 剩余时间写出 | sys_timerfd_gettime → 原 Timerfd/VM 输出 | 无法确认 | 旧入口 ENOSYS，新入口直接取值通过；标准门禁未执行 |
| prlimit64/ARM 369，初始 NPROC | [v6.12 fork.c](https://github.com/torvalds/linux/blob/v6.12/kernel/fork.c) | 观察进程初始配额及继承；Linux 启动后设置非零配额 | sys_prlimit64 → update_process_limit → ProcessData 的 Rlimits | 部分正确 | 初始 0 的红例与最终非零 probe、Bash 后台/退出绿例；Starry 初始策略 unlimited，有限 NPROC 执行仍缺失，见 3.2 |
| ugetrlimit/ARM 191，初始 NPROC | [v6.12 sys.c](https://github.com/torvalds/linux/blob/v6.12/kernel/sys.c) | 原生 32 位值及 ULONG_MAX 无限映射 | sys_arm_getrlimit(legacy=false) → 同一 Rlimits | 无法确认 | 默认状态已修复；该旧入口无独立直接系统回归，不能由 prlimit64 结果替代 |
| old_getrlimit/ARM 76，初始 NPROC | [v6.12 sys.c](https://github.com/torvalds/linux/blob/v6.12/kernel/sys.c) | 老接口将无限限制截到 INT_MAX | 原始编号分派 → sys_arm_getrlimit(legacy=true) → 同一 Rlimits | 无法确认 | 默认状态已修复；原始 76 入口未做直接回归 |

## 5. 最终交付

### 5.1 原构建产物

Old 3DS SD 配置的 v34-old3ds-final-limit-build.log 完成，FIRM SHA-256 `c2103e6cf34f52e493b540fb157e0a5a5d32045fcb8cf43c12c673561be62cc8`，15718912 字节，hardware_confirmed=false。initramfs SHA-256 `80a0e2c0d9a3146c72d509baf77c7cd1655fb7dfbba5e0c48958dc0a2d48504e`；包含 rootfs-v34.img 启动路径和内置触摸校准。

### 5.2 自建 rootfs

256 MiB ext4 镜像 SHA-256 `a8cb1fb42ebf34adac16b637e5b266682ad73229aad93dab68bf923b29c03ef4`；ZIP SHA-256 `ba09f653e012fedacdc733fca381ff36079a5bf51b79dfaf586c7bf17bb1cb13`。实际 ext4 文件与 tar/构建目标逐项比对，e2fsck -fn 及 ZIP 全解压流校验通过。没有写入或改分区实机 SD。
