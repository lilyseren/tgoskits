# StarryOS ARM32 自有 rootfs

本目录是独立维护的 Buildroot external 配置、程序配方和 rootfs overlay。
它从上游源码构建用户态，不导入 3DS Linux 的二进制、rootfs 或启动文件。
3DS Linux 仅用于参考 ARM11/VFPv2、显示旋转及历史 fbdev 使用方式。

## 固定基线

- Buildroot 2026.11；官方源码包：
  https://buildroot.org/downloads/buildroot-2026.11.tar.xz
- 源码包 SHA-256：
  55ca95e9c864403ebd87e346110a68d8c079644e9922cd886872674e4797d616
- 内部工具链 GCC 15.3.0、glibc 2.44 带 Buildroot 固定修订，从源码构建。
- BusyBox 1.38.0、Bash 5.2.37、Nano 9.2、Weston 16.0.0。
- 自定义 Fastfetch 2.72.0 配方，归档和许可证均有 SHA-256。
- 我们已有的触摸键盘/PTY 前端从原 terminal.c 用同一工具链重新编译，
  安装为 /usr/bin/starry-terminal；/init 指向它，不引入另一套内核或调度器。

这些是固定的构建版本，不表示每个软件都是各自最新版，也不以构建配置
作为运行成功证据。ARM11 配置明确启用 VFPv2、ARM 指令和 hard-float ABI，
不启用 NEON。其他 ARM32 板可以复用配方和 overlay，但 ARM946 等没有 VFP
的 CPU 不能运行这份硬浮点二进制，需要另一份软浮点 defconfig。

## 构建

在独立的 Buildroot 2026.11 源码树及生成目录上运行：

    python3 scripts/build-starry-arm32-rootfs.py \
        --buildroot ../userland/buildroot-2026.11 \
        --output ../userland/starry-arm32-build

第一次调用应用本目录的 starry_arm11_glibc_defconfig，后续恢复构建；
显式 --configure 才重建配置。工具验证硬浮点、glibc、前端和软件选择，
拒绝构建 Linux 内核或 U-Boot。构建只生成新镜像，不触碰实卡。
宿主依赖由 Buildroot 检查；已安装 gcc/g++、make、bison、flex、cpio、
unzip、gawk、rsync、bc、Python、ncurses/SSL 开发文件等。

WSL 导入的 Windows PATH 含空格，工具只为本次子进程提供 Linux PATH，
不改用户全局环境、网络模式或代理。代理凭据不写入源码。
源代码包由 Buildroot 原下载/摘要校验处理；构建与下载缓存位于生成树，
不纳入 Git。请根据实际可用空间保留构建产物，不把虚拟磁盘显示的空闲
容量误当作 Windows 所在分区的真实空闲。

## rootfs 行为

/init 是我们的用户态前端，使用原内核 framebuffer、evdev 和 PTY 接口；
/bin/bash 为本 rootfs 源码构建的 glibc 硬浮点 Bash。
StarryOS 标识、shell 配置和 Weston 启动入口由本目录 overlay 管理。
不自动运行 Linux init、systemd、内核模块加载或联网服务。

生成 256 MiB ext4 镜像和 tar 归档。镜像禁用 metadata_csum，
沿用已接入的原 VFAT + loop/ext4 路径；不重新分区或覆盖原 FAT32。
可把生成的新镜像作为单独文件放到卡上，再使用已有挂载/chroot 入口；
完整接管启动仍需其用户态和 ABI 的板端证据。当前 initramfs 保留回退。

新版 Weston 不再有 fbdev 后端。本配置使用原 DRM/KMS 与 Pixman 软件绘制，
不是复制旧版 Weston 9，也不自行补造 KMS。/root/weston.sh 对缺少
/dev/dri/card0 明确报错。ARM32 原 DRM 仍有布局等未完成适配，
因此本次构建即使成功，也不能声明桌面可显示或输入已完整可用。
较新 libc/应用还可能暴露未完成的 ARM Linux ABI，须按真实错误继续补齐，
不降低到旧软件包掩盖差异。

## 验证状态

配置展开已确认 ARM11/VFPv2/hard-float/glibc，以及 Weston/自有前端/Fastfetch
均被选中。Python 编译和脚本语法检查通过。完整源码构建正在进行，
当前不得标记为镜像交付成功、glibc 运行成功或 Weston 实机启动成功。
没有运行 QEMU；按项目约定区分构建、静态检查与实机确认。
