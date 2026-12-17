# Old 3DS 原生显存绘制替换方案

## 实机问题和验收目标

v8用户实测：下屏初绘约数分钟，fb0不到1fps，终端提示符逐字迟缓。
这是当前适配未达标，不是StarryOS本体或3DS性能不足的结论。
目标是复现3DSLinux直接显存路径的交互速度，以用户同机对照验收；
QEMU只验证接线、映射、方向和数据，不能代替显存带宽或刷新率测量。
不得修改调度器、VFS、进程或VM算法来弥补显示错误。

## 固定参考

Linux-3DS提交7071ec29fd3ebd55d00a70cb6482e98d4702c5f2：
simplefb.c用ioremap_wc映射扫描存储，DT声明原生240x400、stride720、RGB888，
fbcon旋转字体；没有每个显示周期先制作完整RAM快照、转置并比较旧图。
现有ARM32显存Normal-NC属性对应这类非缓存、可缓冲的存储；
D-cache仍关闭，不能把本次路径替换解释为启用了数据缓存。

- https://github.com/linux-3ds/linux/blob/7071ec29fd3ebd55d00a70cb6482e98d4702c5f2/drivers/video/fbdev/simplefb.c
- https://github.com/linux-3ds/linux/blob/7071ec29fd3ebd55d00a70cb6482e98d4702c5f2/arch/arm/boot/dts/nintendo3ds.dtsi
- https://docs.mikage.app/GPU/External_Registers/ 记载PDC地址、格式、stride和控制字段。

## 沿用的正规通道

FDT → 原ax-driver登记 → RDIF Backing/current_state →
原ax-gpu单一设备所有者 → ax-display → 原fbdev/read/write/mmap2 → 用户终端。
共享调度、任务、VFS、页表算法、syscall编号和设备权限均不新增绕过入口。
没有/dev/mem路径、专用syscall、ARM9内核或用户物理地址直访。

RDIF Backing增加可选的、带unsafe所有权证明的CPU映射描述及对称CPU写入。
默认没有此能力；其他GPU保留原DMA分配和呈现路径。
ax-gpu只在已有current_state的Backing明确提供有效CPU映射时接管；
检查地址/长度/页对齐/溢出/rotation及帧范围，Arc保留Backing完整生命周期。
Framebuffer原UNCACHED共享映射和权限检查保持原实现，不改VM逻辑。

## 删除的昂贵路径

3DS驱动删除整屏staging、previous、rotated三个Vec，以及全帧复制、转置、
memcmp、差异块和逐刷新显存复制。原生scanout不再启动fb-refresh线程。
现有其他GPU仍使用其原刷新任务，不统一改成3DS专用策略。
上屏字体按原生连续列批量写；清屏用连续u32，不逐像素调用。
用户键盘通过原fb1 mmap直接画进Native VRAM，不制作旧帧比较缓存；
绘制坐标处做一次原生地址换算，没有后处理转置循环。

fb0原生240x400、fb1原生240x320，均stride720，FBIOGET_VSCREENINFO.rotate=1。
键盘显示逻辑仍320x240；内核文字Surface提供逻辑400x240。
这是Linux同类原生布局，旧的400x240/320x240影子帧布局不再作为新驱动ABI。

## 资源、失败与回滚

上屏选择固件保留的页对齐扫描缓冲，仍在早期输出写入集合内。
PDC0/PDC1资源来自FDT，仅统一其扫描地址，不重设LCD时序/颜色模式。
要求已配置RGB888、stride720；不满足则明确拒绝。
底屏若原缓冲不页对齐，在FDT完整显存范围内选择不与全部保留帧重叠的
空闲页对齐区域，清黑后把两个bank均指向该区域，避免mmap映射错位。
所有填充页都属于显存，绝不向用户暴露内核RAM或寄存器。

CPU物理地址与原someboot已验证显存VA通过同一连续资源换算；
CPU映射均Normal-NC，PDC寄存器仍Device，只用32位寄存器访问。
Backing不创建与用户mmap重叠的Rust引用，读写用受检volatile字/字节；
PDC只读扫描内存，存储永久保留，不承诺热拔插或回收活跃显存。
格式、资源或映射错误不伪造高速支持。保留v8原文件用于回滚。

## 验证与审查边界

高风险unsafe/设备资源与公共能力边界仍需独立领域审查，不能以应用PASS替代。
本地实验提交不表示已经合入上游。先完成原xtask ARM构建、相关包Clippy，
在原Starry QEMU检查映射后实际扫描内存中的字体和键盘，以及手动绑定；
交付新FIRM及SHA-256，由用户实测整帧、输入响应与Linux同机比较。
未获实机速度反馈前，不得写“达到3DSLinux速度”。

## v9启动流程

按用户最新要求，Old3DS取消fbcon=manual，恢复原devfs就绪后的自动接管。
早期仍用原替代文字输出；原生fbdev注册后由原install_framebuffer_console安装输出。
默认不需要enable脚本；脚本仅在显式手动模式中仍可使用。
QEMU已从实际扫描内存读回正确方向的上下屏画面，并确认fb1用户映射绘制和fb0绑定。
相关4包21项Clippy通过。实机速度必须由v9测试确认，不能把这些检查当作Linux速度达标。

### v9交付记录

原xtask Old3DS目标构建成功。FIRM 13662720字节，
SHA-256 d7871f36d4c024de74b2069af435b3ef411d49847817cb847afc13cf68d5b620。
打包器验证分段、地址、BSS和摘要；Windows Get-FileHash独立复核一致。
原生显存路径QEMU上下屏实际存储读回方向正确，键盘像素仅0/255；
本版没有实机速度达标结论。保留v8，不覆盖或更改原固件。
