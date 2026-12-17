# Old3DS 后续里程碑

v14用户实机确认速度明显恢复，2.027秒约191次定时服务/s，sleep30可由Ctrl+C
立即终止。旧trace采集停顿仍待查。v15文件ABI、动态musl/BusyBox构建通过，
动态程序运行仍待用户实测；v18键盘按最后确认的 . / - _ 与L Ctrl/R Tab布局。

执行顺序：
1. 动态BusyBox由用户空闲后手动确认，保留现有静态登录链。
2. SD卡接原块设备/分区/文件系统，读取SD上的rootfs；保留内置initramfs回退。
3. 完整Weston及依赖放SD rootfs，目标/root/weston.sh，用户./weston.sh进入。
4. 图形输入通过原渠道：D-pad方向、A Enter、B Backspace、L Ctrl、R Tab，
   Y左/X右，摇杆模拟相对指针，下屏触摸键盘继续服务。
5. 无线网卡核实芯片、SDIO、固件和可复用驱动后接原网络框架，真实收发待证。

SD研究：Linux使用ARM9 SDMMC服务与VirtIO-over-PXI。ARM11无线SDIO节点不能
直接当SD插槽；参考固件README还指出可切换控制器到ARM11，地址/无线并用与
中断条件需进一步核实。先确定资源、DMA/缓存、IRQ完成、错误和复位契约，
不另写块调度器或生产请求轮询。当前只有参考源码，没有Starry SD运行证据。

参考只读克隆在Windows dist/research，不纳入源码提交：
- firm_linux_loader ecb0f0d5a8d8aaafaf5edca279098b52ecfa71a0
- arm9linuxfw 206978444c04c65d1fc9e5a841196f7bd1623926，GPLv2
后者SD设备声明RO，读错误及状态上报需要审计，不能直接当作验收实现。
https://github.com/linux-3ds/arm9linuxfw/tree/206978444c04c65d1fc9e5a841196f7bd1623926

Weston上游已有DRM/Pixman，但当前3DS仅有保留扫描存储fbdev，驱动拒绝创建
新GPU buffer，尚不等于具备DRM dumb-buffer/KMS能力。不创建假card0或改写
原调度器来绕过；先核对原显示/输入渠道及32位ABI，再决定最小接入方案。
计划不等于完成，SD/rootfs、鼠标、Weston和Wi-Fi均尚未交付。
