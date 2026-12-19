# ARM32 单核缓存策略对比

用户反馈 v27 仍随机卡死，因此 SCU 交接不能作为已确认的根因或修复。v28 在原 StarryOS 运行路径中比较正常 RAM 的缓存编码，目标是缩小问题范围，尚不宣称解决卡死。

## 1. 当前证据

此前开启 D-cache 后明显提速，但后续出现随机启动停滞。用户尚未重新测试当前环境下的 v13，因而“关闭缓存始终稳定”仍只是历史观察，不是本轮确认的基线。

### 1.1 CPU 设置

本次涉及 `ax-cpu` 的页表编码和 `enable_data_cache()`，没有改 CPU/内存 PLL、供电或频率控制寄存器。Old3DS FDT 中的 `clock-frequency` 是定时器、SD 控制器的频率描述，不能当作运行时把 CPU 超频的操作。相似的卡死表现不足以证明超频或硬件不稳定。

### 1.2 Linux 对照

Linux v6.6 的 [`proc-v6.S`](https://github.com/torvalds/linux/blob/v6.6/arch/arm/mm/proc-v6.S) 将 `PMD_FLAGS_UP` 定义为 `PMD_SECT_WB`，而 SMP 使用 WBWA 与共享位。[短描述符定义](https://github.com/torvalds/linux/blob/v6.6/arch/arm/include/asm/pgtable-2level-hwdef.h) 中 WB 为 TEX=000、C=B=1，WBWA 为 TEX=001、C=B=1。本次参考的是单核 ARMv6 设置，不声称与双核 3DS Linux 的全部设置相同。

## 2. 单变量比较

`components/axcpu/src/arch/arm/paging.rs::Pte::new_page` 同时产生 small-page 和 section 描述符；在这里统一改变正常缓存 RAM 的 TEX 编码，避免为 3DS 复制页表后端。

### 2.1 内存编码

正常 RAM 改为 WB、不在写缺失时分配缓存行；读取和已有缓存行的写入仍使用缓存。Normal-NC 保留 TEX=001、C=B=0，Device 保留 TEX=C=B=0。权限、执行禁止位、页表几何及物理地址字段不变，`Pte::config` 原有解码能够识别这三类属性。

此比较不取消任何页表、TLB、可执行代码或 DMA 同步义务。WB 策略即使更稳定，也不能证明遗漏的同步边界不存在；若结果改善，后续仍需审查写分配、写回与别名发布路径。

### 2.2 缓存启用

`boot.rs::enable_data_cache()` 在原 SCTLR 写入和 ISB 后使用现有 `cache::data_cache_enabled()` 读回 C 位。未启用时明确 panic，正常路径不增加日志、后台线程或周期探针。D-cache 保持启用，原调度器、异常入口、定时器以及用户态程序均不改。

## 3. 交付边界

本版保留 v27 transport、v26 Error 日志级别以及 v25 bootstrap/rootfs，仅以新的原 xtask 内核 ELF 打包。回退可以直接选择旧 FIRM，不改变 SD FAT32 或 rootfs 镜像。

### 3.1 本地检查

构建与静态检查结果在完成后附于本记录；不以配置有效或编译成功推断硬件稳定性。QEMU 不模拟此处关注的实际 L1 缓存行为，本轮按用户要求不运行 QEMU。

### 3.2 实机判定

需比较短时间重复冷启动是否仍卡住，以及成功进入 Bash 后的响应。若仍失败，应保留为缓存策略未排除问题的结果，不能再宣称某次偶然启动意味着修复。v28 目前无实机结果；根因和上游独立领域审查仍未完成。


本轮本地结果：原 xtask ARMv6K SD release 构建成功，205.01 秒；
原 xtask ax-cpu Clippy 43/43 通过，47 秒，其中包括现有 ARM bootstrap、
context、uspace 编译配置。其余架构的检查不等于 ARM 实机验证。
cargo fmt 和 git diff --check 已执行。打包器验证段边界和摘要，Windows
独立核对 SHA-256；与 v27 比较，仅内核段变化，其余三段摘要相同。
最终 ELF 保留实际 Pte::new_page 符号（本构建 VA c0246060）。
没有运行 QEMU，也没有 v28 实机确认。
FIRM SHA-256: 3808AE9CFF31F539EAB0552D68A8F855F4F827292C55C94B7C5ADD5757C9726A。
