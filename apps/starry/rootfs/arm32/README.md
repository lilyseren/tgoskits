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

## 手动桌面入口

开机先运行原触摸键盘和 PTY/Bash，只有用户执行 ./weston.sh 才进入桌面。
桌面启动后由 Weston 自己的 autolaunch 打开原 weston-terminal，后者运行 /bin/bash。
不自动启动桌面，不加入 glxgears 或额外应用清单。

Weston 16 上游已移除 fbdev；本目录 weston-fbdev 提供源码级后端适配，
保留其原 compositor、desktop-shell、Pixman renderer 和 Wayland 客户端。
后端按原 /dev/fb0 的 FBIO 查询、mmap 和像素格式绘制，不增加内核 KMS 假节点，
不等待通用 ARM32 DRM 完成。只支持固定大小 RGB/BGR888 和 XRGB/XBGR8888，
不支持任意模式切换、HDR、VT 切换或 GPU 加速，遇到不支持的格式明确拒绝。

下屏键盘仍由原前端管理，其真实 PTY 字节由 compositor 的前台 TTY 输入端
转换成原 Wayland keyboard seat 事件。首版支持英文、Ctrl/Alt、方向及功能键，
不是虚构硬件事件或伪造 VT。ASCII TTY 无法完整保留所有修饰键组合；
鼠标、UTF-8 输入和完整物理 evdev/seat 接入仍未完成。

启动助手先通过原 sysfs bind=0 暂停内核文本呈现，再启动后端。
退出时等待 compositor 结束并恢复 bind=1；下屏键盘不被 compositor 接管。
Ctrl+Alt+Q 请求正常退出桌面。SIGKILL/断电不能依靠 shell trap 恢复画面，
首版不宣称完整 VT 所有权与崩溃恢复；需要实机确认正常退出路径。
显示交接至少需要包含可逆文本呈现改动的内核（v24 阶段固件或之后版本）。

## 验证状态

完整 Buildroot 源码构建已通过，包括 Weston16 fbdev 模块和原桌面终端。
已生成 256 MiB ext4 镜像及 tar；e2fsck -fn 五阶段通过，1176 个 inode。
readelf 确认自有前端为 ARMv6K、VFPv2、hard-float 参数 ABI。
实际产物包含 /usr/lib/libweston-16/fbdev-backend.so、weston-terminal
和 starry-terminal；Python、shell 语法与差异检查通过。未运行 QEMU。

v25 FIRM 沿用已编译的显示交接内核，bootstrap 自动只读挂载卡上
/sdcard/starryos/rootfs-v25.img，再进入镜像 /root 下的源码构建 Bash。
旧 rootfs.img 不覆盖。开机不启动桌面，仅 ./weston.sh 手动启动。
生成的包清单随交付提供；镜像及 FIRM 摘要见 docs/design/old3ds-rootfs-v25.md。

以上是构建与静态检查证据，不是 glibc/Wayland/桌面实机通过。
新版 ABI、桌面呈现、触摸键盘进入桌面及正常退出仍待板端验证。
此前随机冷启动卡死仍未修复，按用户约定另行处理。
