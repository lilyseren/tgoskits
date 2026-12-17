# ARM11 MPCore 数据缓存接入

## 问题与范围

v13 实机自动采样是262次调度定时服务/秒，不能沿用此前基于手动间隔推算的
近万次/秒中断风暴结论。诊断追踪打开后，输入回显仍活跃但前台长时间不结束，
不能把该追踪当作无扰动证据；默认诊断停止开启 trace。

ARM32 当前全局关闭 D-cache。内核与 Bash 的普通 RAM 数据访问均绕过它，
是已知未完成的架构机制，可能大幅放大全局开销，尚未证明是全部卡顿根因。
本改动只接 CPU cache、原页表发布及原 DMA hooks，不改调度/进程/VM 算法。
目标：原 Starry 启动至 Bash、普通命令与输入仍正确，实际响应改善由实机验证。

## 替代方案与边界

继续关闭缓存不能完成正常性能的架构支持。只置 SCTLR.C 会令硬件页表遍历
读不到脏 PTE，并破坏 DMA。向通用页表写入路径添加每条描述符清理可更精细，
但当前发布边界已经集中于 ARM 的根切换、TLB 更新和页表同步；第一版在那里
保守 clean 整个 MP11 D-cache，不 invalidate，保持数据缓存驻留。不新增 OS 旁路。

仅 MIDR ARM implementer0x41 / part0xb02 开启；MP11 L1D 为 PIPT、32字节行。
未知 ARMv6K CPU保留原 I-cache-only 路径，不能假装已具备同等缓存属性。
仍只支持单核；不新增 SMP/SCU/远端 cache 维护。direct-boot ABI 要求任何
外部/outer cache 保持关闭；本后端只维护 L1，不能宣称支持启用 L2 的其他板卡。

## 所有权和发布

- 最终页表/栈/向量已保留，IRQ/FIQ屏蔽且数据缓存仍关闭时，先失效旧L1D，
  DSB，再置 SCTLR.C，ISB。普通 RAM 属性保持 Normal-WB；MMIO和VRAM保持
  Device/Normal-NC。硬件页表遍历仍保持 uncached。
- 写TTBR前 clean全L1D + DSB；TLB失效前同样发布脏页表。
  synchronize_page_table_writes复用此发布。只能clean，不能丢弃其他所有者数据。
- executable mapping及代码修改仍通过原 clean-range + I-cache 同步，不删减。
- DMA通过原 Someboot/SomeHAL/ax-hal/axklib能力：Clean写回、Invalidate失效，
  两个不完整边界行采用clean+invalidate保护范围外脏数据，完整内部行只invalidate；
  CleanInvalidate写回并失效。调用方保留已映射范围和cache-line排他所有权；
  部分行操作不能修复CPU与设备并发共享一行的非法使用。
- 原 coherent alias 在映射前clean+invalidate，撤销前DSB并invalidate（映射仍活跃），
  映射更新后DSB/ISB。DMA所有者不得绕过返回的NC映射触碰原WB别名；页级缓冲
  所有权防止脏边界共享。MP11物理标签使MVA维护能够命中同物理页的缓存行。
- full-cache维护只在已识别MP11且SCTLR.C开启时执行；冷启动路径保持无脏数据。

## 风险、检查和回退

高风险硬件/unsafe改动，独立领域审查仍为上游合入前置项；本地是实验适配记录。
不声明缓存正确性已由编译或QEMU证明。用户要求优先实机，本批不编译QEMU。
检查原xtask目标构建、受影响包Clippy和格式/差异；实机检查启动、Bash、触摸、
普通文件操作与诊断。v13及其hash保留，用旧FIRM回退；不涉及SD/NAND持久写入。
缓存打开不等于已解决所有等待/追踪问题，不会因提速而关闭信号或错误检查。

依据：ARM DDI0360F MP11 memory system / CP15 c7 cache operations；
https://documentation-service.arm.com/static/5e8e1e0388295d1e18d368b2
Linux v6.6 cache-v6.S 的行维护协议用于核对硬件操作，不复制其实现：
https://github.com/torvalds/linux/blob/v6.6/arch/arm/mm/cache-v6.S


## 本批实际验证

- 原 xtask Old3DS ARMv6K release 构建通过，234.08s；ARM 用户态构建通过
  `-Wall -Wextra -Werror`，initramfs 内确认新计账入口及无追踪 diagnose。
- 原 `cargo xtask clippy --package ax-cpu --package someboot`：59/59 通过。
  ARM bootstrap/context/uspace 配置覆盖 CPU 后端，Old3DS release 构建覆盖
  Someboot ARM 实现；没有把其他架构的 Clippy 项当作 ARM 运行证据。
- `cargo fmt --check`、`git diff --check`、`sh -n diagnose.sh` 通过。
- 最终 ELF 反汇编包含 MP11 MIDR 判断、L1D invalidate、DSB、设置 SCTLR.C、
  ISB。这仅证明机器码已生成，不证明实机缓存协议或性能已经正确。
- 未编译或运行 QEMU；实机启动、Bash 响应、DMA 与 Ctrl+C 仍待用户确认。
  自动 trace 停顿及信号未终止的根因尚未结案，不声称禁用采集等于修复它。


## v14 用户实机反馈

用户确认系统现在“速度相当快”，正常启动和交互的整体卡顿明显改善。
计数5034->5423，实际2027ms，约191次/s；请求2秒的采样已接近实际时间。
用户转录了 S->S 的0/400ms、S->S的0/0ms、R->R的0/80ms计账；PID对应
未完整转录，不据此推断某内核线程占用。此证据支持缓存关闭是此前主要瓶颈，
不证明全部DMA/别名/错误边界正确。Ctrl+C终止命令仍未收到实机确认。

用户后续实机确认：v14 的 `sleep 30` 可以由 Ctrl+C 立即中断并返回提示符。
该证据覆盖普通前台中断，不证明此前 trace 采集停顿的根因已修复。


## 后续启动回归与 v19 修正

用户后续报告v14及v18会不定点停在原ArceOS启动/Boot at/No network/No Vsock
附近，而关闭D-cache的v13仍能启动。这撤销了“启动稳定性已验证”的推断；
此前的快响应与Ctrl+C结果仍是单次实机证据，不扩大成完整缓存正确性结论。

确认的代码缺口：AddrSpace::map_linear_with_overlap等新VA映射故意flush=false，
成功时产生空TlbGather；原TlbGather::finish只在有失效range时调用架构失效。
ARM缓存发布仅挂在TTBR/TLBI路径，故空gather的新PTE可能留在D-cache内，
而TTBR配置的uncached walker只读RAM。现于原TlbGather完成边界无条件调用
现有跨架构synchronize_page_table_writes，不改变失效范围、回收或调度算法。
这是映射发布的架构义务，不把无旧翻译误当无需发布新描述符。

另据DDI0360F 3.4.15（PDF p150），整cache维护可被IRQ中断并重启。ARM发布在
DSB前后明确排除本地IRQ，随后恢复进入时IRQ状态，防止定时器重入长cache操作。
FIQ保持原后端屏蔽。它解决风险机制，不宣称已证明全部实机停顿均来自它。

排障FIRM用单独old3ds-armv6k-bootlog.toml打开原Info日志，无新内核探针/调度器。
SD草稿由git stash按指定路径保存隔离，不加入修复固件；用户要求保留全部文件和FAT32，允许缩减FAT32后新建分区，
也允许FAT32上的img/dd rootfs镜像。实机需重新确认启动；没有QEMU缓存正确性或性能证明。

补充实机反馈：用户只测试完全关机启动，v14/v18曾连续卡死，随后v18又成功
启动。因此按偶发冷启动故障处理，不归因于热重启或网络缺失。成功启动后，
用户确认动态BusyBox的uname -a输出Linux starry 10.0.0 10.0.0 arm GNU/Linux，
ls也正常；该证据不覆盖其他动态程序或完整Linux ABI。

v19验证：原xtask ARMv6K release构建通过，ax-cpu/ax-mm的xtask Clippy
45项全部通过；cargo fmt及diff --check通过。未运行QEMU；实机启动修复待确认。

## v20 异常返回独占状态隔离（实机待确认）

用户三次v19冷启动分别停在设备探测日志中途、网络初始化后、主CPU初始化完成后。
原bootstrap在这些位置之前已启用IRQ和调度；v19没有解决启动卡死。
ARM异常入口清除独占监视器，但处理程序的原子操作可能重新建立预约。
内核RFE与用户异常返回内核的出口均补CLREX，避免处理程序独占状态泄漏；
Rust内核trap回调之后屏蔽IRQ/FIQ再恢复现场。保留原调度和设备处理算法。
这是独占状态边界修正，尚未证明它是全部卡死的根因；不宣称完整缓存正确性。

独立核对：Linux v6.6 arch/arm/kernel/entry-header.S 的svc_exit也在恢复寄存器前
清除独占监视器（其STREX方案用于兼容另一个CPU的勘误；这里保留ARMv6K CLREX）。
https://github.com/torvalds/linux/blob/v6.6/arch/arm/kernel/entry-header.S
未复制Linux汇编代码。此次无Rust源码变更，cargo fmt已执行，未引入额外格式差异。

失效交错：任务LDREX读取X旧值；IRQ入口CLREX；IRQ更新X并在后续原子读取中
再次对X建立独占预约；返回不清理；任务用旧值计算后STREX可能借用IRQ留下的
预约而成功。出口CLREX使该STREX失败并按原原子循环重试。共享对象仍由原
原子实现管理，不增加软件锁、不改变Acquire/Release规则。这里证明机制缺口，
未证明实机一定执行过此特定交错；编译/静态检查不代替板端证据。

v20验证：原xtask ARMv6K release构建通过（250.57秒），ax-cpu的xtask Clippy
43项通过；git diff --check通过。未运行QEMU，实机启动结果待用户确认。
FIRM SHA-256: 697B627A5E4E30CA1E65720FE8EB345559CD685B2123067DBFD3D9D284A9F7F2
后续顺序：启动稳定性、SD/持久化rootfs、Weston、无线网卡。
