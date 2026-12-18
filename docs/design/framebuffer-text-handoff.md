# 原 framebuffer 文本终端的可逆交接

为桌面使用原 fbdev/DRM 绘制做准备：原 fb0 文本终端安装后只能永久启用，
不能撤销，会覆盖用户态图形。新增 TextConsole suspend/resume：
暂停时仍解释文本、滚动、清屏和游标，只更新原有单元格；完全不写 Surface。
恢复时清黑边、重画保留的单元格和游标；重复恢复不刷新。
这是原共享文本渲染器的能力，不含 3DS 地址或调度策略，不是新的终端实现。

Starry 原 sink 安装仍是一次性：早期输出不会恢复，也不创建第二条输出路径。
ACTIVE 只发布 sink 已安装，实时呈现状态属于 RENDERER 内的 TextConsole，
sysfs bind 查询也读取该同一状态。INSTALL 任务锁串行安装/暂停/恢复，
锁序固定 INSTALL -> RENDERER IRQ-safe spinlock；写入只取后者。
暂停返回前会等待已有文本写入完成，之后的 IRQ/任务写入仍取同一锁但不画屏，
不存在“检查原子状态后仍继续画”的竞态。恢复重画期间沿用原关 IRQ 的绘图边界，
没有新增线程、队列或永久每帧刷新。全屏重画仅在暂停后的恢复发生。

原 /sys/class/vtconsole/vtcon1/bind 写 0 现在真正暂停，读回 0；
写 1 复用原 renderer 恢复，读回 1。首次写 1 的安装约束与错误保留。
未安装的 fb console 写 0 幂等，不让早期 sink 冒充 fb console。
不代表 KDSETMODE、完整 Linux VT、seat 或输入独占已实现。
用户已明确 rootfs 须由我们自己的源码配置构建，旧 3DS Linux 仅作参考，
与本显示准备工作独立，不改其原内核、SD 路由或共享调度器。

Linux 基准为 v6.6 drivers/tty/vt/vt.c 的 show_bind/store_bind 与 vt_bind/vt_unbind：
https://github.com/torvalds/linux/blob/v6.6/drivers/tty/vt/vt.c#L3667
本实现目前只有一个原 framebuffer sink，没有 Linux 多 VT/driver 映射，
对输入解析仍只接受原有 0/1，不宣称与 Linux 所有 sysfs 输入语义等价。

验证：cargo fmt、git diff --check 通过；原 xtask 的 axfb-console Clippy 通过。
starry-kernel Clippy 矩阵第一项 aarch64 因缺少相应 C 交叉编译器失败，
后续83项未执行，不能宣称内核矩阵通过。原 xtask ARMv6K SD release
构建通过（292.59 秒）。未运行 QEMU、启动模拟或实机暂停恢复。
上游合入前仍需领域审查和实际图形交接证据；本地为开发候选。

板端可观察标准：暂停前安排稍后恢复，暂停期间文字不得覆盖 fb0 图形，
恢复后应显示最新文本、清屏效果与游标，而不是回到旧快照或丢掉输出。
无需新增常驻 probe。首次接入 Weston 时使用此原有绑定入口再完成真实 VT 交接。
