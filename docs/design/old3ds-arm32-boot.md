# Old 3DS 原 StarryOS 板级启动

目标：Luma FIRM 交接到原 someboot、原 runtime、原 StarryOS，最终进入 ARM32 /init。
QEMU 已运行 /init；3DS 实机证据单独记录，不以模拟器结果替代。

## 资源与所有权

FDT 提供 FCRAM、GIC、MPCore 私有定时器、看门狗和 Luma 屏幕邮箱。
CPU 后端不包含 3DS 地址。原共享调度、用户地址空间、VFS 和进程代码继续持有各自职责。
时钟引导层独占 timer 与显式 phandle 指定的相邻 watchdog；后者使用 timer mode，
写入双魔数并确认 MODE 已清零才开启，绝不启用 reset watchdog。
原 somehal 只为引导层选中的寄存器地址和 IRQ 建立中断域绑定。
32 位时钟源由原 ARM32 时钟所有者扩展为 64 位，单 CPU 关 IRQ 串行化；
必须在一次计数器回绕前读取（3DS 约 32 秒），运行时的 10ms 调度事件提供该机会。
CPU 保持缓存关闭；SMP、热拔插、时钟变频和 suspend 不在本次能力中。

屏幕驱动读取发布后不再修改的邮箱，在 FDT RAM 中验证邮箱，并将所有顶屏指针
约束在 FDT VRAM 内。映射以 Device 属性保留到原 ax-mm 重建的根中。
只有像素与字体输出沿用旧诊断固件；无内核、调度或用户态代码从诊断固件引入。
通过原 boot console 的平台输出传输，并由原运行时控制台接管；不假装成串口。

## 启动布局

ARM9 shim @08080000 发布 Luma FIRM v2 的六个 framebuffer 指针后停驻。
原内核 PT_LOAD @21000000、高地址 c0000000；ARM11 shim @23e00000；
DTB @23e01000；可选 initramfs @23e10000；邮箱 @23ef0000。
FDT 保留整个 23e00000..23f00000 引导区。打包器验证每段和 BSS 范围、
FIRM 暂存区 20001000 起的完整文件范围以及所有目标区间互不重叠。
拒绝超过预留空间的产物，不截断。FIRM 不写 NAND 或 SD。

## 方案与失败边界

SP804 只存在于 RealView，不能替代 3DS 硬件。无需另写调度器或固定物理地址时钟。
已有 ARM11 watchdog 的 timer mode 可作为独立源，私有 timer 为原 runtime 提供一次性事件。
PMU 作为源会引入额外 CPU 能力、计数缩放与模拟器差异，本次不选。
无真实 UART 的 3DS 需要已初始化显示输出；内存中虚拟 UART 无法提供实机诊断。
邮箱、指针、资源或 timer mode 不符合契约时拒绝初始化；不报告假成功。
启动失败只能重启，硬件对象随整机重启归还固件；无持久状态迁移。

## 证据与验证计划

Linux 3DS master arch/arm/boot/dts/nintendo3ds.dtsi：timer=17e00600，
watchdog=17e00620，GIC=17e01000/17e00100，参考时钟134055928Hz。
https://github.com/linux-3ds/linux/blob/master/arch/arm/boot/dts/nintendo3ds.dtsi
ARM DDI0360 私有 timer/watchdog 寄存器；QEMU v8.2.0 hw/timer/arm_mptimer.c
以10ns周期模拟MPCore timer，故独立RealView MPCore配置声明100MHz。
https://github.com/qemu/qemu/blob/v8.2.0/hw/timer/arm_mptimer.c

验证：原 xtask 构建、格式化与受影响软件包静态检查；原 Starry QEMU MPCore
运行同一 ELF32 /init 证明时钟事件接入；FIRM 分段摘要和边界验证；屏幕与3DS私有
外设仍需实板。独立领域设计/unsafe审查尚未完成，不作为已被上游接纳的支持声明。

## 本地结果（2026-12-15）

- 原 xtask ARM32 RealView 构建与 Old 3DS 配置构建通过；3DS 构建158秒。
- 原 Starry 在 realview-eb-mpcore 进入 /init，持续 write/nanosleep，
  后续检查在约43秒处发现axplat-dyn把已截断usize扩为u64，
  正修正为原时钟所有者提供的ticks64接口；结果另行记录。
- cargo xtask clippy --package someboot --package somehal：28/28通过。
  当前矩阵未单列ARM，ARM由实际原内核编译覆盖；不称作ARM Clippy通过。
- FIRM 8,931,840字节，分段/地址/BSS/暂存区/摘要检查通过。
- 固件SHA-256：655c0f9e4a08c86033fd2dcf52128c0b8421663842a078570924df06b8925d21。
- 未进行3DS实机启动、屏幕/时钟实测、SD、输入与shell；仍需领域审查。

## 首次3DS实机反馈

用户在首版FIRM（SHA655c0f9e...）上拍照确认原Starry初始化pseudofs和alarm，
随后entry.rs:154建立stdio时返回Vfs(NoSuchDevice)。屏幕输出已跨原内核初始化保留，
但Starry原TTY只从serial registry取得/dev/console，未消费runtime已有RawHal能力。
修复在原TTY适配层增加TaskConsoleInput/Output消费者，复用原Terminal/LineDiscipline，
不伪造串口、不绕过stdio、不把屏幕写入逻辑塞进内核进程入口。
照片：用户IMG_20261215_214516.jpg。用户态和长期时钟尚未由这次实机证明。

修正后的原QEMU /init超过100次write/nanosleep，旧代码同一程序约42次即停止。
时钟涉及3包原Clippy计划38/38通过。stdio适配的Old 3DS原xtask构建通过（148秒）；
Starry kernel完整Clippy矩阵未复跑，按当前实现优先的约定留给独立验证。
v2 FIRM：8,952,320字节，SHA-256
bcc094b9fc64f4a65c290e5aeeea8ef6ea65b140e914b2f2e8e9233c6a62f54d。
它尚未经实机确认；不能将首版的部分启动结果移作v2用户态通过证据。

## v2相同stdio错误的根因与确定性修复

用户确认BCC094B9...的v2仍在stdio阶段NoSuchDevice。原runtime raw_console
只提供IRQ-backed输入，framebuffer不存在输入IRQ，take_input因此正确返回
OperationNotSupported。v2适配层仍要求输入成功，故再次返回NoConsole。

原TTY增加OutputOnly处理模式：保持原Terminal/行规程/标准流，
不创建接收worker；非空read和输入flush明确Unsupported。只捕获输入能力
缺失，其他错误仍传播。不是给屏幕伪造输入、IRQ或EOF。

相同原/init与RealView MPCore，通过--hal-console-only保留PL011早期输出但
禁用runtime UART。未修复dc46814源码实际复现Runtime(OperationNotSupported)
及Failed to add stdio。修复后相同条件出现output-only、/dev/console绑定、
Enter user space及持续write/nanosleep，断言NO_IRQ_CONSOLE_REGRESSION_PASS。

原xtask ARM32 Old 3DS构建通过；完整kernel Clippy矩阵仍交接后续验证，
本次不将编译或QEMU结果称为3DS实机通过。

## 第三版实机成功（用户确认）

用户确认SHA-256 5bd39fafc1ac7c690113769ef071fb33fc0fb2aac05d16b0d6318583c60ff9a4
的stdio-v3在Old 3DS上“都很好，成功运行到init正常运行”。这确认原Starry
的首ARM32用户进程及当前屏幕/stdio运行；不推定exit/reaping、shell、完整ABI
或随后新增fb0接管路径已获实机确认。
