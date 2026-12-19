# 自有源码 rootfs v25 交付记录

后续勘误：实机和交付镜像复核确认 v25 未包含 /bin/bash，不能按原说明完成
进入 SD Bash。原因是 Bash 的 BusyBox 前置配置未开启，Kconfig 静默取消了
Bash 选项；v29 修复配置并检查实际归档与镜像内容。本页保留原交付摘要。

完整 Buildroot2026.11 源码构建通过；glibc2.44、GCC15.3、Weston16、
Fastfetch2.72、Nano9.2、BusyBox1.38，以及原自有触摸/PTY 前端。
没有导入 3DS Linux 二进制。软件版本与依赖清单在交付 JSON 中。

FIRM SHA-256：D5568AC08940719C4FDD826C730F486C9D7EF54A8512D5FF791651B504663196
IMG SHA-256：2C7D53DE7D52CE55E2326D647DE77B7B4D7AF157F010F52376056393BD1BF2B1
ZIP SHA-256：662F9A29B72441774F339E148DCDFAD28395E8D9D7AF7D3F94AD9CE533F0D0A0

ZIP 解压为 rootfs-v25.img，作为新文件放在 SD 的 starryos 目录。
不覆盖现有 rootfs.img，不改 FAT32/分区。FIRM 自动只读进入该新镜像，
失败保留原 bootstrap 终端。rootfs-shell 改为进入 /root 并加载其 .bashrc；
新增 --sd-rootfs-image 构建参数明确选择新文件，路径经过校验和 shell 引用。
仅运行 ./weston.sh 才启动桌面和原 weston-terminal，不自动进入桌面。
Ctrl+Alt+Q 正常退出后恢复文本；失败日志在 /tmp/weston.log。

静态证据：完整源码构建成功；后端 C 与 frontend 集成实际参与439项Weston构建；
目标前端 readelf 为 ARMv6K/VFPv2/VFP 参数 ABI；镜像 e2fsck -fn 五阶段通过；
安装的 fbdev 模块、桌面终端和自身前端存在；FIRM 分段/大小/摘要校验通过。
没有执行 QEMU、模拟启动、实卡写入或物理 GUI 测试。
仍需板端验证 glibc Bash、桌面、键盘与正常退出；随机冷启动卡死仍存在。

下载中途使用 Windows 原有代理转送部分源文件，代理配置与辅助脚本位于
仓库外 userland，未纳入源码或交付。上游归档仍由原 Buildroot 校验摘要。
dist 不纳入 Git。所有源码变更以 Codex 身份本地提交，无推送或历史重写。
