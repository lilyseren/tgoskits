# Old 3DS 双屏终端设计与状态

## 用户目标与分层

默认从快速早期屏幕输出进入 Bash；下屏提供黑白、大按键触摸键盘，
Ctrl/Shift/Alt 等待下一键，符号页、Fn两页及第三页实体按键表。
用户执行 /root/enable-fb0.sh 才切换上屏的内核framebuffer文字控制台。
BusyBox、GNU Bash（含Readline）、GNU Nano和未修改Neofetch 7.1.0作为普通用户程序运行。

ARM9只完成FIRM启动交接并停驻，不运行另一个输入或显示内核。
设备树提供mailbox/VRAM、HID_PAD、SPI2、CFG11资源；ARM32后端没有3DS地址。
someboot验证固件保留的上下屏地址与范围；下屏资源不存在或与上屏重叠时不发布。
Luma显示适配器在同一个rdif-display所有者中分别保存两个输出；
原GPU运行时为每个可用输出分配/保留映射，原fbdev注册fb0/fb1。
原单输出接口仍指向第一个可用输出，其他设备的调度/VFS保持原实现。
当前沿用固件配置的扫描时序，没有声称实现PDC复位、模式切换或加速驱动。

## 输入与终端所有权

板级输入适配器独占SPI2，初始化后不注册中断；用户态每16ms以非阻塞read
拉取原evdev。每次evdev排空只采样一次硬件，SPI等待有界，错误后关闭触摸、
保留实体按键并打印原因。没有在共享调度器内建立板级轮询器或TIOCSTI注入。
输入通过Linux按键码、ABS_X/Y、BTN_TOUCH、SYN_REPORT发布。

用户态终端父进程保留原stdout，独占底屏fb1并读取evdev；
子进程setsid、绑定原PTY从端，启动真实交互Bash。键盘只写PTY主端，
行规程、信号、作业控制与会话仍由原StarryOS处理。父进程保存部分写入，
输入队列有界；错误会在控制台显示。退出Shell不让PID1返回内核。
键盘界面不属于内核，后续图形程序也可以打开下屏绘制。

## 显示交接与兼容边界

Old 3DS bootargs包含fbcon=manual；其他平台默认自动绑定行为保留。
未交接时Luma顶屏只保留准备状态，不覆盖早期输出，也不逐帧复制整屏；\n提交返回Pending，首次实际呈现后才完成该一次性交接fence，下屏独立提交。
/sys/class/vtconsole/vtcon1/bind读取真实绑定状态；写1串行执行一次交接。
早期输出退役后不重新创建所有者，写0明确返回不支持，重启回退。
此节点仅覆盖本项目的单向交接子集，不等于完整Linux VT绑定/解绑能力。
交接后的刷新错误不恢复早期所有者，避免两个写者并存。

字体采用DejaVu Sans Mono 13px，统一8x16栅格，所有键帽同字号；
二值化保证背景0、文字/线框255，附字体许可。上屏原6x8字体保持原大小。
共享axfb-console补入常见VT100光标、清行、滚动区域、插删与反白操作，
仍是ASCII单色控制台，没有宣称完整终端仿真或Unicode。

## 方案比较与剩余风险

直接读/dev/mem或ARM9另跑输入服务会绕过原设备生命周期，因此选择原GPU、
fbdev和evdev边界；内核绘制产品键盘会让布局与硬件耦合，因此界面放用户态。
新设备可复用ARM32与PTY，重新提供其板级显示/输入驱动，不复制调度器。

高风险资源映射、unsafe与交接边界仍待独立领域审查；本地提交为实验开发记录，
没有合并或发布上游。原始触摸坐标默认按0..4095线性换算，Fn第三页可做两点校准；出厂校准、实机偏差、
长按重复、完整VT控制和显示吞吐尚未确认。SPI失败不会冒充触摸可用。
固件boot-time资源永久保留，不提供热解绑；关闭用户终端不解除内核映射。

## 硬件事实来源

- [libn3ds SPI寄存器](https://github.com/profi200/libn3ds/blob/master/include/arm11/drivers/spi.h)
- [CFG11接口选择](https://github.com/profi200/libn3ds/blob/master/include/arm11/drivers/cfg11.h)
- [GodMode9 CODEC寄存器与触摸采样](https://github.com/d0k3/GodMode9/blob/master/arm11/source/hw/codec.c)
- [Linux v6.6终端绑定语义](https://github.com/torvalds/linux/blob/v6.6/drivers/tty/vt/vt.c)

2026-12-17查阅上游硬件寄存器与线协议事实，独立编写Rust适配；未复制其驱动源码。
链接中的master是查阅入口，不能当成固定版本的系统调用兼容性证据。

## 已取得的证据

- 双屏/输入初版原xtask Old3DS目标构建通过；本批无实机结论。
- 显示/启动相关4包21项Clippy通过。
- ax-driver的46项通过，第47项因离线缓存缺bit-struct 0.3.2中止，剩余120项未运行；
  该矩阵不能证明ARM板级代码完整检查。
- 用户终端C经ARM目标和宿主-Wall -Wextra -Werror编译，统一字体布局可绘制。
- PTY/Neofetch/Nano与最终固件验证结果完成后追加，不将候选产物当作运行通过。

## 实际用户程序运行（QEMU RealView，非Old3DS实机）

原内核和交互PTY运行未修改的Neofetch7.1.0，NEOFETCH_EXIT:0；
输出读取到StarryOS ARM32、Bash5.2.37、/dev/pts/0、运行时间和内存。
CPU型号字段为空；没有补写硬件型号。uname版本来自原项目UTS命名空间，
不是重新识别或运行了Linux内核。完整UART记录在qemu-terminal-2/uart.log。

GNU Nano8.3已通过键盘字节输入、Ctrl-O写文件、回车确认、Ctrl-X退出，
cat读回Hello from GNU Nano on StarryOS ARM32.，NANO_EDIT_SAVE_EXIT:0。
该运行暴露_newselect入口缺失；入口已接原共享实现，修复后运行待追加。
应用可用的这部分证据不等于完整系统调用或每个终端控制序列正确。

包络与用户态源文件hash：
- neofetch-7.1.0: SHA-256 3dc33493e54029fb1528251552093a9f9a2894fcf94f9c3a6f809136a42348c7
- nano-8.3.tar.xz: SHA-256 551b717b2e28f7e90f749323686a1b5bbbd84cfa1390604d854a3ca3778f111e
- ncurses-6.5.tar.gz: SHA-256 136d91bc269a9a5785e5f9e980bc76ab57428f604ce3e5a5a90cebc767971cc6


## 2026-12-17 实机反馈后的触摸初始化修正

用户报告 v9 下屏首帧 161 ms、实体 A 键可回车，但触摸无响应，启动日志明确为
`3DS touch unavailable: device is unavailable`。这说明驱动初始化失败后禁用了
CODEC，不是用户态键盘点击区域问题；也不能把 Bash 后续持续卡顿归因于
反复执行触摸 SPI 超时，因为该失败路径已经移除了 CODEC。

核对 libn3ds 的 CODEC 初始化及 PDN 寄存器说明，发现此前没有启用 CODEC
所连接的 MCLK2。输入 FDT 现在显式提供第四个资源 PDN_I2S_CNT
(0x10141220)，驱动以 8 位读改写使能 bit 1，保留独立的 MCLK1 位，读回完成
设备写入后再进行 SPI 配置。不重置音频设备，不引入 ARM9 输入服务或共享
内核特殊路径。SPI 超时会记录寄存器偏移、掩码和读值；ADC 控制校验失败会
记录实际读回值，避免继续只显示不可用。

来源：
- https://github.com/profi200/libn3ds/blob/master/source/arm11/drivers/codec.c
- https://github.com/profi200/libn3ds/blob/master/include/arm11/drivers/pdn.h

这是缺失时钟前置条件的修正候选。QEMU RealView 没有 3DS CODEC，不能
证明真实触摸恢复，仍需实机确认。未宣称修复 Bash 启动延迟或逐字输出。

本次检查：cargo fmt 与 git diff --check 通过；原 cargo xtask starry build
Old3DS ARMv6K 单核配置通过（release，152.51 s）。定向 ax-driver Clippy
45 项通过，第 46 项 sg2002-dwc2 因离线缺 bit-struct 0.3.2 失败，余 16 项
未执行；该宿主矩阵不覆盖 ARM 专有驱动代码，ARM 代码以目标构建为证。
本次不重复运行不能模拟 CODEC 的 RealView；没有新增实机通过结论。


## v10 实机 0x1c 读回后的修正

用户确认使能 MCLK 后仍报 ADC control expected 0x18, got 0x1c，触摸被禁用。
此前把整个 0x67:0x24 当成稳定可写配置寄存器进行精确比较是驱动错误。
现在采用 Linux-3DS touch_enable 的字段协议：0x26 bit7=1、0x24 bit7=0、
0x25 mask0x3c=0x10，独立读改写并核验这些字段，不根据未承诺的位拒绝设备。
它仍拒绝全零、全一响应和不匹配的使能字段，没有关闭硬件能力校验。
初始寄存器序列保留 Linux-3DS 的每次写后 10 us 延时，去掉重复的末尾三次写。
采样前读取 0x26 bit1；没有新数据时保留此前的触点状态，不产生假的抬笔，
也不永久禁用 CODEC。SPI 故障仍关闭触摸并保留实体按键。

来源：
https://github.com/linux-3ds/linux/blob/master/drivers/platform/nintendo3ds/tsc/touch.c
本次没有从硬件文档确认 bit2 的完整语义，不将它的含义当成修正成立的前提。


触摸修正的原 xtask Old3DS ARMv6K release 构建通过；按照用户要求不运行
不能验证 CODEC 的 QEMU，触摸恢复留待实机确认。

同时在通用 ARM 后端按 MIDR 识别 MP11 的物理标签 I-cache，将 TLB 失效与
I-cache 失效分开。保留全 TLB 和 BTAC 失效；未知核继续保守清 I-cache。
原内核新建可执行映射和修改代码的独立指令缓存同步不变，没有改写调度器、
VM 或 PTY。它减少反复冷启动指令缓存的成本，实际卡顿是否解决仍需实机，
不能仅凭 QEMU 推断提速比例。D-cache 没有启用。


缓存依据：
https://support.arm.com/documentation/ddi0360/f/introduction/mp11-cpu-overview/memory-system
https://support.arm.com/documentation/ddi0360/f/memory-management-unit/memory-access-sequence

本次 cargo fmt、git diff --check 通过；ax-cpu 定向 Clippy 43/43 通过，包含
ARMv6K bootstrap/context/uspace。ax-driver 前45项通过，第46项依旧因离线缺
bit-struct 0.3.2 中止，余16项未执行，不能报告为全部通过。
用户要求优先实机，未编译或启动 QEMU，也没有新的模拟器性能或运行结论。

最终含缓存修正的原 xtask Old3DS release 构建通过（228.86 s）；v11 FIRM
13662720 字节，SHA-256 1df0efa1ad4a7b0445e2444dda459662cea667633c2c02eefb3d6e332f1e7fc3。
触摸与提示符延迟效果待用户实机确认，不标记为实机通过。


## v11 实机触摸恢复与 v12 键盘更新/活动追踪

用户确认 v11 触摸可用；普通触摸每次导致约 0.2 s 的完整下屏重画，
PTY+Bash 逐字吐出仍存在。此前的指令缓存优化不能记作已解决卡顿。

用户终端的 draw 此前无条件 layout + memset 整屏 + 全键重画；按下和
松开又都设 redraw。现在 mmap 路径只重画激活状态改变的按键矩形，修饰键
变化同时重画标题；切换页面、校准或非 mmap 回退才全屏更新。不引入图像
差分、旧帧缓存或后台刷新。普通 32x44 按键更新4224字节，而完整底屏230400字节，
这只是写入量变化，不能当成实机延迟测量。

宿主一次确定性检查分别在线性与3DS原生旋转布局按下/松开所有主键、切换
修饰键和页面，逐步比较局部更新结果与强制全屏重画，结果一致。
ARM C 编译使用原 build.py 的 -Wall -Wextra -Werror，通过；diagnose.sh
通过 sh -n。没有编译或启动 QEMU，也没有新的实机速度结论。

当前源代码静态追踪：直接扫描存储不创建 fb-refresh；Nintendo 输入无 IRQ，
没有独立输入轮询线程，终端每次 poll 后读 evdev；PTY 输入线程无数据时等待
唤醒。这不能替代实机活动证据，也不能据此排除定时器中断风暴或频繁唤醒。

新增用户态命令 diagnose，按需短暂开启原 debugfs 的 sched_switch 和
raw_syscalls:sys_enter，记录 /proc/interrupts、/proc/stat 和各用户任务 stat，
结束后关闭追踪并打印次数摘要，完整记录保存在 /tmp/starry-activity。
它不会开机自动运行，没有增加内核探针、特殊系统调用或调度器旁路。
它会拒绝覆盖已经启用的同类追踪，会清空尚未启用的 trace 环。
线程切换次数不等于CPU占用；TID不是进程PID，kernel线程名称也未在该
原始事件中完整导出。现有 /proc/stat 的空闲字段含估算，不能用它独立证明
内核线程空闲。sys_enter只有入口，不把它解释成系统调用成功或失败结果。
先根据实机计数判断反复调用、频繁切换或中断过密，再继续定位具体路径。

原 xtask Old3DS ARMv6K release 构建通过（116.05 s）。v12 FIRM
13666304字节，SHA-256 e88677284c540dbd001d47d24645e5937dc65fb5a4f3f841335e4cf9647e6fef。
本批只修改用户态终端与打包材料，没有 Rust 源码改动，不重复运行 Rust Clippy。


## v13：修复诊断命令的 mkdir 入口阻塞

用户提供的实机 ps：PID1 /init 0:37，PID2 Bash 0:26，PID3 ps 0:08。
两次 /proc/interrupts 为101057与120959，差19902，用户估计相隔约2秒。
此字段实际为 timer_irq_handler 进入调度器定时服务的次数，不能当成所有外设
中断总数。若间隔准确，对应约9951次/秒；手动输入/慢输出会拉长实际采样
间隔，尚不能仅凭此把硬件故障定为根因。

原 runtime 周期 tick 生成值确认是10000000ns，另有原有700000ns Fair
服务请求，不能把全部定时服务都当成周期tick。ARM手册确认Load写入同时更新
Counter，因此没有根据Linux采用Counter编程的差异擅自认定Load错误。
过期deadline被转换为单tick和运行时重新发布已经到期的工作，仍需活动证据区分。
未增加任意最小延迟或改调度算法以压低计数。

ARM mkdir 缺失使 diagnose 在采集前退出，该入口已复用原共享包装接好，
兼容性表见 docs/arm32-libc-abi.md。diagnose 现在先调用 /init --irq-rate：
同一普通用户进程读取原/proc计数和CLOCK_MONOTONIC，nanosleep后再采样，
打印实际间隔与服务次数/秒，然后执行已有原内核trace采集。这个命令无需创建
目录，可单独运行 /init --irq-rate；默认终端不会运行或周期采样。

用户程序ARM -Wall -Wextra -Werror编译、脚本语法、差异检查通过；
原 xtask release 内核构建通过，未编译或运行QEMU，尚无v13实机结论。
FIRM 13667840字节，SHA-256 116785867741a9549a2447a15776a3da74c29e003cdf924a935238383bced50f。


## v14：MP11 数据缓存与无追踪诊断

v13 实机结果：72016->73465，实际5522ms，262次/s；不是近万次/s的证据。
ACTIVITY OUTPUT 后五分钟不退出，Ctrl+C 可回显但不终止。不能把这次追踪
当作正常工作负载，也不能只凭回显断言信号投递成功或整个内核死锁。

本次补上原 ARM32 后端此前关闭的 MP11 L1D，保留原 Starry 调度和 VM 算法，
页表发布与 DMA 维护位于原 CPU/平台接口。未知 CPU 不开启 D-cache，显存和
MMIO 仍不可缓存。设计、安全约束及回退见 design/armv6k-data-cache.md。
尚未证明数据缓存是全部卡顿的根因，不能用编译成功宣称速度达标。

`diagnose` 现在直接 exec `/init --irq-rate`，不创建目录、不打开追踪、没有新
后台任务。它在定时服务采样前后读取 PID1、父进程和自身的原 /proc/PID/stat，
显示状态及 USER_HZ=100 的 user/system 计账增量。状态只是两个瞬间的样本；
计账快照包含采样文件读取开销，时间窗与 IRQ 时间窗不完全相同，不是 CPU
百分比，也不能据此还原内核线程占用。参数模式拒绝追踪请求，不清空或修改
tracefs。默认启动不采样。v13 固件保留作回退，但不要再执行其旧 diagnose。


v14 原 xtask Old3DS release 构建通过（234.08s），CPU/Someboot 定向 Clippy
59/59 通过，格式、差异、脚本语法与 ARM C 编译通过。initramfs 核对新脚本和
计账字符串；ELF 核对启用缓存的机器指令，均不替代实机。没有 QEMU 验证。
FIRM 13669888字节，SHA-256
3f0e46a8312d90b3468e3878e3bf7c764a6a6c1dd85568fd7f5d9a55130420de。
性能仍待实机；不要宣称已达到 3DSLinux 速度，或 Ctrl+C/追踪问题已修复。


### v14 实机性能反馈

用户确认系统速度已明显恢复，5034->5423 / 2027ms = 191次定时服务/s。
这是正常交互明显改善的实机证据；不把它扩大为完整ABI或缓存边界验收。
Ctrl+C终止命令仍待确认。后续主线恢复推进常用程序和ARM Linux ABI。

用户后续实机确认：v14 的 `sleep 30` 可以由 Ctrl+C 立即中断并返回提示符。
该证据覆盖普通前台中断，不证明此前 trace 采集停顿的根因已修复。


## v18 最终键盘布局

顶栏Esc、Tab、居中ABC/FN栏目、Del、Backspace；Enter位于Z行右侧。
Space扩至原Sym位置，底部原Esc改Sym、移除底部Tab，四个标点键为 . / - _。
方向输入只用D-pad。保留黑白、统一8x16字体和原局部重绘。
A/Start Enter、B Backspace、L按住Ctrl、R Tab、Select切Fn页。触摸Ctrl仍锁存
到下一键，独立于实体L松开状态。X/Y不再向PTY发Tab/Escape；GUI的X右/Y左
及摇杆指针尚未实现，不能把帮助页的预定角色当成支持证据。
ARM C和宿主预览-Wall -Wextra -Werror通过；布局已查看，实机输入待确认。
未改Rust内核，不重复编译/运行QEMU。v18包含v15文件ABI和可选动态BusyBox，
动态运行待用户空闲实测。FIRM15597056字节，SHA256
bfa23d4bae03c9ff101420da6842fc0d9d84c1a599b65a2f8cc32304e618c599。
