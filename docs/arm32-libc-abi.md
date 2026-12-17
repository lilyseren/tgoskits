# ARM32 libc ABI 检查点与后续主线

目标是复用原 StarryOS 的实现并补齐 ARM Linux EABI，不重写调度器、VFS 或进程系统。
当前新增用户态能力涉及二进制接口，仍需独立领域审查，不能把应用 PASS 当作主线验收。

## 设计与所有权

- 用户 TLS 由原 UserContext/TaskContext 保存，异常返回负责硬件寄存器传输；
  私有 set_tls/get_tls 留在原 seccomp 门禁之后。
- HWCAP_TLS 和 AT_PLATFORM=v6l 使 libc 选用实际支持的 ARMv6 TLS/原子路径，
  避免访问尚未提供的 Linux kuser 页；不宣告未验证的浮点能力。
- stat64 使用原 Kstat 和受检 UserPtr 写入零初始化的 ARM ABI 布局，
  不经过旧 stat 截断 64 位字段；查找仍由原 VFS 完成。
- _llseek 与 native lseek 共用原描述符 seek 路径；64 位结果经用户指针输出，
  native lseek 超出有符号 32 位范围时返回 EOVERFLOW。
- ARM fork/vfork 只接入原 sys_clone 包装。退出时恢复原共享内核根，
  使用原租约释放与等待机制；TTBCR.N=0 时不能以 TTBR0=0 表达无用户地址空间。

替代方案：继续无 libc 汇编 init 无法推进普通程序；伪造 kuser 页或另写内核
会扩大维护与安全边界；本次选择正式 musl 和最小架构接入。
没有新增持久格式；回退可使用旧固件与对应 initramfs，保留旧产物。
此处是早期检查点。当前仍为单核；v14 已启用 MP11 L1D，并由用户实机确认
速度明显恢复与普通 Ctrl+C 可用。动态用户环境接入与验证见文末新记录。

## 系统调用兼容性对照

编号均为 ARM EABI。结论仅指完整兼容性，目前应用运行证据不足以作出完整正确结论。
正式 test-suit/starryos 的 ARM32 运行接入与错误路径/权限/竞争回归尚未完成。

| 系统调用/编号 | Linux 基准与稳定链接 | Linux 可观察语义 | StarryOS 入口与调用链 | 实现结论 | 测试与证据 |
| --- | --- | --- | --- | --- | --- |
| set_tls/0xf0005 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/arch/arm/kernel/traps.c) | 设置当前线程 TLS；返回 0 | handle_syscall → UserContext::set_tls → 原用户返回后端 | 无法确认 | musl 启动成功；异常参数和过滤行为未完整回归 |
| get_tls/0xf0006 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/arch/arm/kernel/traps.c) | 返回当前线程 TLS 值 | handle_syscall → UserContext::tls | 无法确认 | 直接调用与 TPIDRURO 比较通过 |
| stat64/195 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/stat.c) | 跟随最终符号链接，复制 ARM 104 字节 stat64 | sys_arm_stat64 → sys_arm_fstatat64 → resolve_at → Kstat → write_arm_stat64 | 无法确认 | 直接调用成功；符号链接/错误优先级待测 |
| lstat64/196 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/stat.c) | 不跟随最终符号链接，复制 stat64 | sys_arm_stat64(nofollow) → sys_arm_fstatat64 → resolve_at | 无法确认 | 直接调用普通文件成功；符号链接待测 |
| fstat64/197 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/stat.c) | 从打开描述符取得元数据 | sys_arm_fstat64 → resolve_fd → FileLike::stat → write_arm_stat64 | 无法确认 | 直接调用成功；坏 fd/用户指针待测 |
| fstatat64/327 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/stat.c) | 目录相对路径和 AT_EMPTY_PATH；检查标志及用户缓冲区 | sys_arm_fstatat64 → vm_load_path_string → resolve_at → write_arm_stat64 | 无法确认 | 空路径 fd 查询与布局检查通过；权限/标志组合待测 |
| getuid32/199 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/sys.c) | 返回当前任务真实 UID，按命名空间表示 | sys_getuid → 当前线程原凭据 | 无法确认 | 初始凭据查询通过；非零 UID/命名空间待测 |
| getgid32/200 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/sys.c) | 返回真实 GID | sys_getgid → 当前线程原凭据 | 无法确认 | 初始凭据查询通过；非零 GID/命名空间待测 |
| geteuid32/201 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/sys.c) | 返回有效 UID | sys_geteuid → 当前线程原凭据 | 无法确认 | 初始凭据查询通过；凭据变更待测 |
| getegid32/202 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/sys.c) | 返回有效 GID | sys_getegid → 当前线程原凭据 | 无法确认 | 初始凭据查询通过；凭据变更待测 |
| fork/2 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/fork.c) | 子进程返回 0，父进程返回子 PID；地址空间复制与隔离 | sys_fork → sys_clone → 原 do_clone/进程/地址空间 | 无法确认 | 实际 fork/exec/wait 与父子 TLS 隔离通过；完整继承/拒绝路径待测 |
| vfork/190 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/fork.c) | 共享地址空间并等待子进程 exec/exit | sys_vfork → sys_clone → 原 do_clone | 无法确认 | 入口编译；尚未运行 |
| _llseek/140 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/read_write.c) | 组合 high/low，提交文件偏移后复制 64 位结果 | sys_arm_llseek → seek_position → 原打开文件状态 → vm_write | 无法确认 | libc 使用超过 4 GiB 偏移通过；EFAULT 部分提交等待测 |
| lseek/19 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/read_write.c) | native off_t 结果越界返回 EOVERFLOW，偏移提交仍保留 | sys_lseek → seek_position → isize::try_from | 无法确认 | 直接调用超过 4 GiB 的 SEEK_CUR 返回 EOVERFLOW |
| execve/11 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/exec.c) | 替换地址空间与初始栈，发布 ELF auxv 和 TLS | sys_execve → 原 exec/loader → app_stack_region → 原用户入口 | 无法确认 | 子进程 exec 新 ELF/TLS 成功；动态链接/失败回滚待测 |
| execveat/387 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/exec.c) | 带 dirfd/flags 的 exec，使用同一 ELF 栈装配 | sys_execveat → 原 exec/loader → app_stack_region | 无法确认 | 受 auxv 修改间接影响；未直接运行 |
| exit/1 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/exit.c) | 结束当前线程，保留进程等待状态 | sys_exit → 原任务退出 → detach_current_address_space → 原运行时根/租约释放 | 无法确认 | libc 返回触发的退出链通过；单线程/多线程入口未分别回归 |
| exit_group/248 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/exit.c) | 结束线程组并发布可等待状态 | sys_exit_group → 原进程退出 → 原运行时地址空间释放 | 无法确认 | 子进程退出码 37 可等待；多线程组清理待测 |
| wait4/114 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/exit.c) | 等待指定子进程、写退出状态及可选 rusage | sys_wait4 → sys_waitpid → 原父子进程与等待状态 | 无法确认 | 父进程取得退出码 37；rusage 和完整选项兼容性未确认 |
| clone/120 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/fork.c) | 按 flags 共享或复制进程资源与 TLS | sys_clone → 原 do_clone → 原地址空间/任务状态 | 无法确认 | fork 包装间接覆盖；直接 clone/pthread/flags 待测 |
| clone3/435 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/fork.c) | 从版本化参数结构建立任务 | sys_clone3 → 原 do_clone → 原地址空间/任务状态 | 无法确认 | 共享根策略间接影响；未直接运行 |

## 后续优先级

1. ARM rt_sigframe、sigreturn、信号栈与浮点现场，保持原信号队列和进程所有权。
2. pthread 所需 clone/TLS、set_tid_address、futex、robust list 与线程退出。
3. 32 位资源限制、凭据新旧入口、time32/time64 和剩余文件/终端结构审计。
4. 静态 BusyBox/脚本环境，再接 ARMv6K 动态加载器和所需共享库。
5. 按实际发行版 init 的依赖推进，区分 ARM32 移植缺口与原上游尚未支持的能力。

## 本次验证记录

- 原 xtask RealView ARMv6K 构建成功，原 QEMU 连续输出 libc/TLS/VFS/fork/exec/wait PASS。
- cargo fmt 与 include 模块的定向 rustfmt 已执行，git diff --check 通过。
- cargo xtask clippy --package ax-runtime --package starry-kernel 共选择 113 项。
  ax-runtime 的 29 项通过；starry-kernel 第一项 aarch64 base 在 lwprintf
  构建脚本因缺少 aarch64-linux-musl-gcc 中止，剩余 83 项未运行。
  错误字符串写的是 gcc -print-sysroot，实际脚本调用的是架构专用 musl 编译器；
  当前宿主 /usr/bin/gcc 存在，不能把此问题归为宿主 gcc 缺失。
- ARM32 内核代码有实际目标构建/运行证据，但尚无完整内核 Clippy 矩阵结论。

## 与上游常规用户环境的距离

当前是原内核运行静态 musl /init，已经完成 fork/exec/exit/wait 的首个用户程序链。
这不是完整发行版用户环境。上游常规用户态采用 Alpine、BusyBox init 和 OpenRC；
板卡测试有时显式选择 /bin/sh，不能据此认定该板已验证完整服务生命周期。

| 阶段 | 当前状态 | 到达该阶段仍需完成 |
| --- | --- | --- |
| 原共享内核启动 | 已有原 QEMU 与用户早期实机 init 运行证据 | 不等于每项内核能力正确 |
| 普通静态 libc 程序 | 本批 QEMU 完成 TLS/VFS/fork/exec/exit/wait | 本批 Old 3DS 实机待确认 |
| 可用交互 shell / BusyBox 环境 | 未达成 | 信号与作业控制、终端输入、相关 ABI、用户程序闭包 |
| 类似上游 Alpine 命令行环境 | 未达成 | 动态链接/线程、init/OpenRC、持久根和设备访问、按依赖补 ABI |
| 图形桌面 | 未达成，非当前主线 | 轻量图形栈与 3DS 显示/输入后端、资源和性能评估 |

上游参考：
- https://github.com/rcore-os/tgoskits/blob/dev/os/StarryOS/docs/openrc.md
- https://github.com/rcore-os/tgoskits/blob/dev/apps/starry/wayland/README.md
- https://github.com/rcore-os/tgoskits/blob/dev/apps/starry/remote-desktop/README.md

这些文档提供特定目标的运行方式，不代表每块已支持板卡都有同样能力，
也不代表本地已重新执行过上游桌面案例。BusyBox/Buildroot、Alpine、桌面是
用户环境选择，不能把更换 rootfs 等同于补齐内核 ABI 或板级驱动。

## ARM32 资源限制接入

三个原生接口复用 update_process_limit，原 prlimit64 也调用同一个内部策略函数。
进程限制、凭据检查、更新锁与 RTTIME 通知仍由原实现持有。
ARM32 入口读写八字节；旧查询饱和至 INT_MAX，新查询饱和至 UINT_MAX。
setrlimit 先复制输入再校验资源；prlimit64 在 ARM32 上将不小于 UINT_MAX
的值规范为无限，其他架构保持原行为。无限值没有存成有限 4294967295。
尚待独立领域审查与正式 ARM 系统调用套件回归。

| 系统调用/编号 | Linux 基准与稳定链接 | Linux 可观察语义 | StarryOS 入口与调用链 | 实现结论 | 测试与证据 |
| --- | --- | --- | --- | --- | --- |
| getrlimit/ARM 76 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/sys.c) | old_getrlimit 查询，饱和到 INT_MAX，输出8字节 | sys_arm_getrlimit(legacy) → update_process_limit → 原 ProcessData | 无法确认 | 增强现有 musl init 的直接调用；正式套件未运行 |
| ugetrlimit/ARM 191 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/sys.c) | 原生无符号32位限制输出 | sys_arm_getrlimit → update_process_limit → 原 ProcessData | 无法确认 | 检查8字节输出与尾部保护字；正式套件未运行 |
| setrlimit/ARM 75 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/sys.c) | 先复制输入，验证限制后更新当前进程；UINT_MAX为无限 | sys_arm_setrlimit → update_process_limit → 原 rlimit_update | 无法确认 | 检查软限制更新/恢复与坏指针优先级；权限/并发待测 |
| prlimit64/ARM 369、x86_64 302、AArch64/RISC-V64/LoongArch64 261 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/sys.c) | 原32位内核将大于等于ULONG_MAX输入视为无限 | sys_prlimit64 → update_process_limit → 原凭据/限制锁；更新后复制输出 | 无法确认 | 原策略提取未改变非ARM分支；完整多架构运行待完成 |

本批实际结果：原 xtask ARM 构建通过；原 QEMU 输出 native resource limits PASS，
随后 libc TLS VFS fork exec wait PASS。cargo fmt、定向 rustfmt、diff --check 已执行。
内核 Clippy 仍在 AArch64 首项缺少 musl C 工具链处阻塞；正式套件与实机未运行。
没有宣称权限、并发或所有 prlimit64 边界已通过。

## ARM rt_sigframe 传输准备（2026-12-17）

共享信号投递/恢复保留原所有者。ARM 分支改用 Linux v6.6 的实际 rt_sigframe
顺序：siginfo 在0，ucontext 在128，retcode[4] 在872，总长888、8字节对齐。
不再向 ARM 用户帧复制内核私有 UserContext、TLS 和备用栈标记。
投递使用同一通用写用户栈路径和新偏移；恢复只从公开 mcontext 更新整数寄存器，
不从用户内存覆盖整个内核 UserContext。其他架构保留原布局。

本批仍保持 SIGNAL_HANDLERS_SUPPORTED=false：VFP信号记录、备用栈恢复校验、
ARM/Thumb handler返回状态和坏帧处理还需接通后才能开放。
不能把布局断言或编译通过解释成用户信号已经可用。
采用最小架构分支而非复制信号队列、进程管理器或另建调度路径。

| 系统调用/编号 | Linux 基准与稳定链接 | Linux 可观察语义 | StarryOS 入口与调用链 | 实现结论 | 测试与证据 |
| --- | --- | --- | --- | --- | --- |
| rt_sigaction/ARM 174 | [v6.6 ARM signal.c](https://github.com/torvalds/linux/blob/v6.6/arch/arm/kernel/signal.c) | 注册处理器并按ARM信号帧投递 | sys_rt_sigaction → 原 ProcessSignalManager → ThreadSignalManager::install_signal_handler | 无法确认 | 注册用户处理器的拒绝门禁保留；未开放或运行 |
| rt_sigreturn/ARM 173 | [v6.6 ARM signal.c](https://github.com/torvalds/linux/blob/v6.6/arch/arm/kernel/signal.c) | 读取rt_sigframe恢复寄存器、信号掩码和备用栈；坏帧导致SIGSEGV | 原 sys_rt_sigreturn → ThreadSignalManager::restore → ARM MContext | 无法确认 | 原拒绝门禁保留；本批仅接入整数帧布局，VFP/备用栈未完成 |

本批检查：原 xtask ARMv6K 内核构建通过（包含帧偏移/大小编译断言）；
cargo xtask clippy --package starry-signal 的1项通过。cargo fmt、定向rustfmt
与diff --check执行。处理器注册门禁未开放，本批未运行用户信号或实机，
未新增QEMU回归，也未生成替换固件。独立unsafe/领域审查仍待完成。

## ARM32 信号与实际 Shell 检查点（2026-12-17）

本节取代上节“处理器门禁仍关闭”的当前状态；上节保留为历史记录。
ARM/Thumb handler、传统/实时返回、VFP辅助记录和备用栈已接入原信号管理器。
整数现场不接受用户模式以外的CPSR，TLS仍由内核私有上下文保存。
坏信号帧走原SIGSEGV投递；未实现SS_AUTODISARM，不能视为完整信号兼容。

异常入口修复只属于通用ARM后端：异步IRQ可能打断4字节对齐的函数序言，
完整保存寄存器后将现场调整至8字节对齐，返回恢复确切原SP。
此前同一shell管道工作负载出现TTBR0=0；修复后无调试器修改的原内核运行通过。
没有改写共享调度器。

| 系统调用/编号 | Linux 基准与稳定链接 | Linux 可观察语义 | StarryOS 入口与调用链 | 实现结论 | 测试与证据 |
| --- | --- | --- | --- | --- | --- |
| rt_sigaction/ARM 174 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/arch/arm/kernel/signal.c) | 安装处理器，ARM/Thumb入口及SA_SIGINFO帧 | sys_rt_sigaction → 原ProcessSignalManager → ThreadSignalManager::install_signal_handler | 无法确认 | 实际musl和Bash handler运行；完整flags/错误顺序未确认 |
| rt_sigreturn/ARM 173 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/arch/arm/kernel/signal.c) | 恢复整数/VFP/掩码/备用栈，坏帧SIGSEGV | sys_arm_sigreturn → 原ThreadSignalManager::restore → ARM UContext → 原线程FP事务 | 无法确认 | ARM/Thumb、备用栈、VFP D0及坏帧子进程检查通过；正式套件待接入 |
| sigreturn/ARM 119 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/arch/arm/kernel/signal.c) | 传统帧从SP恢复，不把它解释成rt_sigframe | sys_arm_sigreturn(false) → restore_legacy → 原掩码和上下文 | 无法确认 | 入口已实现；传统处理器直接运行证据不足 |
| sigaltstack/ARM 186 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/signal.c) | 配置线程备用信号栈并维护活跃状态 | 原sys_sigaltstack → ThreadSignalManager备用栈；rt返回校验后恢复 | 无法确认 | musl SA_ONSTACK运行通过；SS_AUTODISARM明确不支持 |
| pipe/ARM 42 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/pipe.c) | 写回两个fd并创建同一管道对象 | sys_pipe → 原sys_pipe2 → 原fd表/管道 | 无法确认 | ash和Bash实际管道通过；错误回滚待测 |
| dup2/ARM 63 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/file.c) | 在指定fd安装共享打开文件描述 | sys_dup2 → 原fd表替换逻辑 | 无法确认 | shell重定向通过；完整边界待测 |
| readlink/ARM 85 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/stat.c) | 返回链接内容，不追加NUL | sys_readlink → 原sys_readlinkat → 原VFS | 无法确认 | 编译通过；直接运行待测 |
| access/ARM 33 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/open.c) | 按真实凭据检查权限 | sys_access → 原sys_faccessat → 原VFS/凭据 | 无法确认 | shell运行间接证据；权限边界待测 |
| getpgrp/ARM 65 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/sys.c) | 返回当前进程组ID | sys_getpgrp → 原sys_getpgid → 原进程组 | 无法确认 | 编译通过；交互作业控制待测 |
| fcntl64/ARM 221 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/fcntl.c) | 标量控制与64位文件锁结构分流 | sys_arm_fcntl64 → 原sys_fcntl，宽锁命令拒绝 | 无法确认 | shell标量操作运行；宽锁12..14/36..38明确不支持 |
| clock_gettime64/ARM 403 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/kernel/time/posix-timers.c) | 输出16字节kernel_timespec | sys_clock_gettime64 → 共用clock_value → 原时钟所有者 | 无法确认 | musl shell运行通过；各clock ID/错误顺序待测 |
| sendfile64/ARM 239 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/read_write.c) | 通过64位offset执行文件传输 | 原sys_sendfile → 原fd/传输helper | 无法确认 | 入口编译；原helper大偏移仍有限制 |
| sendfile/ARM 187 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/read_write.c) | native offset指向4字节off_t | ARM dispatch非NULL offset明确拒绝；NULL走原sys_sendfile | 无法确认 | 防止错误8字节访问；native显式offset尚未实现 |

原xtask ARMv6K构建成功，QEMU日志qemu-shells-aligned/uart.log记录
ARM32 musl: signal handler altstack VFP return PASS、
ARM32 musl: malformed signal frame rejected PASS、
BusyBox ash和GNU Bash 5.2.37各自的SIGNAL_TRAP与PIPE_EXEC_WAIT PASS，
最后STARRY_ARM32_BUSYBOX_BASH_MILESTONE_PASS。此工作负载是脚本运行，
不冒充实机交互键盘或完整Linux ABI回归。

ax-cpu/ax-runtime/starry-signal共73项Clippy已通过；
之后内核矩阵在首项缺aarch64-linux-musl-gcc处阻塞。
最终异常对齐修复后ax-cpu与starry-signal的44项通过。
独立安全/领域审查、正式ARM系统调用套件和本批实机验证未完成。

## 交互终端的native poll入口

ARM原生poll编号168使用与x86_64相同的固定8字节pollfd和毫秒标量超时，
因此只扩展原sys_poll入口和非自动重启分类，不复制等待、fd表或信号逻辑。
旧ARM select(82)的打包参数和_newselect(142)本批没有顺便开放。

| 系统调用/编号 | Linux 基准与稳定链接 | Linux 可观察语义 | StarryOS 入口与调用链 | 实现结论 | 测试与证据 |
| --- | --- | --- | --- | --- | --- |
| poll/ARM 168、x86_64 7 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/select.c) | 复制pollfd，毫秒超时；信号返回EINTR并写回revents，不以SA_RESTART自动重启 | dispatch → 原sys_poll → read_poll_fds/do_poll → 原FdPollSet与任务等待 → write_poll_revents | 无法确认 | ARM入口接通；终端集成运行及正式套件结果待追加 |
| read/ARM 3、x86_64 0、AArch64/RISC-V64/LoongArch64 63 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/read_write.c) | 按fd对象读取流或设备；支持短读/错误/偏移 | 原sys_read/VFS → 新fb索引、evdev采样或sysfs绑定状态 | 无法确认 | 本批扩展设备集合，完整read语义未重测 |
| write/ARM 4、x86_64 1、AArch64/RISC-V64/LoongArch64 64 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/read_write.c) | 按fd权限/偏移写入对象；返回提交长度或错误 | 原sys_write/VFS → fbN映射或vtcon1/bind串行交接 | 无法确认 | 绑定仅支持单向1；解绑明确不支持，非完整Linux VT |
| pwrite64/ARM 181、x86_64 18、AArch64/RISC-V64/LoongArch64 68 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/read_write.c) | 显式64位偏移写入，不修改打开文件偏移 | 原sys_pwrite64 → VFS → 索引FrameBuffer::write_at | 无法确认 | 下屏用户终端使用；完整ABI/错误路径待确认 |
| ioctl(fbdev)/ARM 54、x86_64 16、AArch64/RISC-V64/LoongArch64 29 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/drivers/video/fbdev/core/fbmem.c) | 查询当前fb节点对应的几何与映射 | 原sys_ioctl → FrameBuffer(index)::ioctl → 原ax-display对应输出 | 无法确认 | 保留原实现支持范围；本批将主屏单例扩展至索引 |
| mmap2(fbdev)/ARM 192 | [v6.6](https://github.com/torvalds/linux/blob/v6.6/drivers/video/fbdev/core/fbmem.c) | 在当前进程映射对应fb内存，并保留资源生命周期 | 原sys_mmap2/映射系统 → FrameBuffer::shared_mapping → 该输出Arc<MappableBacking> | 无法确认 | 资源持有复用原路径；本批次屏mmap直接运行待测 |

### Nano触发的_newselect入口

Nano 8.3已在交互PTY中完成编辑、写盘和退出，但QEMU发现它频繁调用
_newselect得到ENOSYS。该同一工作负载是入口缺失的直接证据。
现接入原sys_select/do_select，不复制fd集合和等待机制；旧select(82)仍不开放。
完整Linux超时回写、错误优先级等语义不能由Nano通过推断。

| 系统调用/编号 | Linux 基准与稳定链接 | Linux 可观察语义 | StarryOS 入口与调用链 | 实现结论 | 测试与证据 |
| --- | --- | --- | --- | --- | --- |
| _newselect/ARM 142 | [Linux v6.6](https://github.com/torvalds/linux/blob/v6.6/fs/select.c) | 五个直接参数、32位fd_set/timeval；等待和EINTR语义 | ARM dispatch → 原sys_select → do_select → 原fd表/等待状态 | 无法确认 | 同一Nano保存流程修复前有ENOSYS；修复后重跑待追加，完整超时回写未确认 |

## 原生scanout设备访问范围（v9）

系统调用入口、权限与原共享VM/VFS算法不变；变化发生在原设备Backing和图像布局。
其他GPU默认不提供CpuMapping，仍使用原DMA分配和刷新路径。
本批原生布局对齐Linux-3DS的240像素原生行、720字节stride，rotate=1。
完整内核Clippy仍被缺少AArch64 musl工具链阻塞，不能据组件检查宣称全内核通过。

| 系统调用/编号 | Linux 基准与稳定链接 | Linux 可观察语义 | StarryOS 入口与调用链 | 实现结论 | 测试与证据 |
| --- | --- | --- | --- | --- | --- |
| read(fbdev)/ARM 3 | [Linux v6.6 fbmem.c](https://github.com/torvalds/linux/blob/v6.6/drivers/video/fbdev/core/fbmem.c) | 从对应扫描存储读取字节，允许短读/边界错误 | 原sys_read/VFS → FrameBuffer → MappableBacking → NativeBacking受检volatile读取 | 无法确认 | 原路径保留；本批没有完整read边界回归 |
| write(fbdev)/ARM 4 | [Linux v6.6 fbmem.c](https://github.com/torvalds/linux/blob/v6.6/drivers/video/fbdev/core/fbmem.c) | 写入对应扫描存储，不依赖周期复制 | 原sys_write/VFS → FrameBuffer → NativeBacking按对齐字写入 | 无法确认 | 旁路未增加；原生用户键盘优先使用mmap |
| pread64(fbdev)/ARM 180 | [Linux v6.6 read_write.c](https://github.com/torvalds/linux/blob/v6.6/fs/read_write.c) | 显式64位偏移读取；不改变文件偏移 | 原ARM EABI参数拼接 → sys_pread64 → VFS/NativeBacking | 无法确认 | 入口未改；新Backing完整偏移边界未运行 |
| pwrite64(fbdev)/ARM 181 | [Linux v6.6 read_write.c](https://github.com/torvalds/linux/blob/v6.6/fs/read_write.c) | 显式64位偏移写入；不改变文件偏移 | 原ARM EABI参数拼接 → sys_pwrite64 → VFS/NativeBacking | 无法确认 | 原生C保留标准写入回退；完整错误语义未回归 |
| ioctl(fbdev)/ARM 54 | [Linux v6.6 fbmem.c](https://github.com/torvalds/linux/blob/v6.6/drivers/video/fbdev/core/fbmem.c) | 查询本节点原生尺寸、stride、像素和旋转 | 原sys_ioctl → FrameBuffer(index) → 原ax-display元数据 | 无法确认 | 用户键盘读到240x320、720、rotate1后实际绘制；完整ioctl集未实现 |
| mmap2(fbdev)/ARM 192 | [Linux v6.6 fbmem.c](https://github.com/torvalds/linux/blob/v6.6/drivers/video/fbdev/core/fbmem.c) | 按设备权限映射保留显存，保留资源生命周期 | 原sys_mmap2 → SharedMapping::linear(UNCACHED) → 原线性映射/VM → Arc保留NativeBacking | 无法确认 | QEMU实际下屏像素由用户映射写入并读回；实机、fork/unmap/mprotect完整回归未完成 |

以上是新增ARM32消费者的设备路径范围；其他架构对应入口的DMA Backing仅通过
同义的copy_to_cpu/copy_from_cpu转发，未改变其设备资源或引入3DS分支。


## ARM legacy mkdir 入口（2026-12-17）

v12 实机运行 diagnose 时，BusyBox mkdir -p 报 Unimplemented syscall: mkdir；
目录尚未创建，追踪也未开始。根因是 mkdir 分派和已有 sys_mkdir 薄包装的 cfg
只允许 x86_64。现将 ARM 纳入同一分支；参数仍为用户路径指针和32位 mode，
原 sys_mkdirat(AT_FDCWD, path, mode) 独占用户路径复制、umask、凭据、VFS
创建、错误映射与 inotify。没有新写目录实现或伪造成功。其他旧入口未随意扩展。

| 系统调用/编号 | Linux 基准与稳定链接 | Linux 可观察语义 | StarryOS 入口与调用链 | 实现结论 | 测试与证据 |
| --- | --- | --- | --- | --- | --- |
| mkdir/ARM EABI 39 | [Linux v6.6 ARM 表](https://github.com/torvalds/linux/blob/v6.6/arch/arm/tools/syscall.tbl)；[mkdir/do_mkdirat](https://github.com/torvalds/linux/blob/v6.6/fs/namei.c) | 相对进程当前目录建目录，应用 mode/umask、路径及权限规则，成功0，失败返回具体 errno | handle_syscall -> sys_mkdir -> 原 sys_mkdirat(AT_FDCWD) -> vm_load_path_string / 线程凭据与 umask / with_fs.create_dir -> VFS 与进程文件系统上下文 | 无法确认 | v12 同一 diagnose 命令实机确定失败为 ENOSYS；修复 ARM release 构建通过；按用户要求不运行 QEMU，修复后同场景及权限/错误码尚待实机 |

检查：cargo fmt、git diff --check 通过；原 xtask Old3DS ARMv6K release 构建
通过（131.92 s）。starry-kernel Clippy 首个 AArch64 项因缺交叉 C 编译器，
lwprintf-rs build.rs 执行失败，剩余83项未执行，不声称Clippy通过。


## v15：文件管理与动态用户环境

v14 用户确认系统运行很快，5034->5423、2027ms、191次定时服务/s，且 sleep30
可以由Ctrl+C立即中断。该证据不覆盖自动trace采集的停顿根因。

ARM 旧式文件操作入口复用已有原生at包装；truncate内部长度用i64，ARM EABI
193/194忽略r1 padding，从r2低/r3高组合；原truncate92保持32位有符号off_t。
ARM native ftruncate93按unsigned long读取，原文件对象的O_LARGEFILE决定2GiB
限制；memfd仍保留原seal检查。负truncate长度先于用户路径读取返回EINVAL，
改动影响所有架构的原truncate入口；权限、文件描述符、VFS生命周期仍在原层。
本批无共享调度器改动。设计见 design/arm32-fileops-dynamic-userland.md。

| 系统调用/编号 | Linux 基准与稳定链接 | Linux 可观察语义 | StarryOS 入口与调用链 | 实现结论 | 测试与证据 |
| --- | --- | --- | --- | --- | --- |
| link/ARM9 | [v6.6 namei.c](https://github.com/torvalds/linux/blob/v6.6/fs/namei.c) | 复制旧/新路径，在当前FS建立硬链接；不跟随旧路径最终符号链接；成功0/失败errno | sys_link → sys_linkat(AT_FDCWD, flags0) → resolve_at_with_boundary_checked → 当前线程凭据/原FS link_locations_with_boundaries_and_search → VFS | 无法确认 | 旧ARM分派原本ENOSYS；本批接通，权限/跨挂载/错误顺序及实机待测 |
| unlink/ARM10 | [v6.6 namei.c](https://github.com/torvalds/linux/blob/v6.6/fs/namei.c) | 删除文件或链接名，拒绝目录；成功0，不跟随最终符号链接 | sys_unlink → sys_unlinkat(flags0) → vm_load_path_string → 当前线程凭据/with_fs.remove_file → 成功后原inotify通知 | 无法确认 | 复用原所有者；并发/权限/错误码完整回归未运行 |
| chmod/ARM15 | [v6.6 open.c](https://github.com/torvalds/linux/blob/v6.6/fs/open.c) | 跟随路径，检查owner/CAP_FOWNER后更新mode；成功0/失败errno | sys_chmod → sys_fchmodat(AT_FDCWD, flags0) → resolve_at → 当前凭据与Location.update_metadata | 无法确认 | 编译与后续实机命令分别报告，完整权限组合未确认 |
| rename/ARM38 | [v6.6 namei.c](https://github.com/torvalds/linux/blob/v6.6/fs/namei.c) | 当前FS路径改名或替换，成功0；错误不伪造提交 | sys_rename → sys_renameat → sys_renameat2(flags0) → 当前凭据/原FS父路径search与rename_locations → VFS | 无法确认 | 原rename锁/挂载/通知路径保留，完整替换及错误路径待测 |
| rmdir/ARM40 | [v6.6 namei.c](https://github.com/torvalds/linux/blob/v6.6/fs/namei.c) | 删除空目录，非空返回ENOTEMPTY；成功0 | sys_rmdir → sys_unlinkat(AT_REMOVEDIR) → 当前线程凭据/with_fs.remove_dir → 成功后原inotify | 无法确认 | 原目录删除路径，不以rm应用结果冒充完整回归 |
| symlink/ARM83 | [v6.6 namei.c](https://github.com/torvalds/linux/blob/v6.6/fs/namei.c) | 保存目标文本，在当前FS建立符号链接；成功0 | sys_symlink → sys_symlinkat(AT_FDCWD) → 原用户字符串复制/当前fsuid,fsgid/with_fs.symlink → VFS | 无法确认 | 链接文本/既存目标/坏指针/权限直接回归待测 |
| truncate64/ARM193 | [v6.6 open.c](https://github.com/torvalds/linux/blob/v6.6/fs/open.c) | r2/r3组合有符号64位长度，负值先返回EINVAL；路径截断保持原文件偏移 | ARM dispatch → sys_truncate(i64) → 原用户路径/凭据/Location/OpenOptions写权限 → File.set_len | 无法确认 | 对照EABI偶数寄存器对；大偏移、权限、错误路径运行证据不足 |
| ftruncate64/ARM194 | [v6.6 open.c](https://github.com/torvalds/linux/blob/v6.6/fs/open.c) | r2/r3组合loff_t，负值先EINVAL；fd必须可写，宽入口不套native非LFS限制 | ARM dispatch → sys_ftruncate → truncate_fd(native32=false) → 原Memfd.seals或原打开File权限/大小更新 | 无法确认 | 64位不经usize缩窄；完整seals/坏fd/状态提交实机待测 |
| truncate/ARM92、x86_64 76、AArch64/RISC-V64/LoongArch64 45 | [v6.6 open.c](https://github.com/torvalds/linux/blob/v6.6/fs/open.c) | native signed long转loff_t，负值先于用户路径检查；成功0 | native dispatch符号扩展 → sys_truncate(i64) → 原路径/权限/OpenOptions/File.set_len | 无法确认 | 本批同时修正负长度检查顺序，正式多架构错误优先级回归未执行 |
| ftruncate/ARM93、x86_64 77、AArch64/RISC-V64/LoongArch64 46 | [v6.6 open.c](https://github.com/torvalds/linux/blob/v6.6/fs/open.c) | native unsigned long转loff_t；ARM无O_LARGEFILE的>2GiB请求EINVAL | ARM sys_arm_ftruncate → truncate_fd(native32=true) / 64位sys_ftruncate → 原File.open_flags、写权限、Memfd.seals与set_len | 无法确认 | ARM参数符号与LFS门禁已接入；边界/并发/其他架构未作系统级回归 |

动态版BusyBox与musl 1.2.5共享libc通过原PT_INTERP加载通道，没有另写加载器。
默认静态启动链保留。仅增加普通用户程序消费者，不宣称execve/execveat的
动态ELF完整语义、glibc、pthread或完整发行版已通过。
