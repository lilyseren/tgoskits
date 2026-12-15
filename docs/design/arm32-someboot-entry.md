# ARM32 someboot 静态入口接入中

本批加入 head.S、页表策略适配和地址布局源码。尚未装配 arch/mod.rs 与 __arm_primary_entry，原版内核不能链接或启动；这些文件不进入独立诊断 FIRM。

固定 Linux ARM 直接入口：SVC、小端、MMU/I/D cache 关闭，r2 指向保留的 FDT。装载位置由已有 SOMEBOOT_ARM_KERNEL_LOAD_PADDR/VADDR 配置提供，不在 CPU 后端写 3DS 地址。
汇编先按物理地址清 BSS，再构建 16 KiB 根表和向量 L2，保留最初 1 GiB 的身份映射与 0x80000000 RAM 窗口，独立映射最终高地址镜像。切换前不执行 Rust、不读 TLS 或栈保护。
启用 XP 短描述符、domain 0 client 和低向量页，仍关闭缓存。转入链接地址后才安装启动栈并把 FDT 交给 __arm_primary_entry。

初始身份/RAM 映射仅用于进入共享启动代码，不能直接作为最终用户地址空间，也不能在 Normal 映射上访问设备。后续 primary_entry 必须在控制台访问前建立精确 Device 映射；最终页表按 FDT RAM/保留区重建，并移除普通低地址身份映射。
PTE 适配只将原 PteConfig 翻译给 ax-cpu::Pte，不复制硬件描述符算法。一级 4096 项、二级 256 项、4 KiB 页和 1 MiB section，沿用原通用页表分配器。

下一步：完成 ArchTrait/primary_entry、FDT 资源、早期 Device 映射与硬件时钟，接原 prepare_primary/finish_primary/prime_entry。不能用空 timer、返回固定时间或新调度器绕过这些缺口。SMP 唤醒仍未实现。
