# Old3DS：3DS Linux Weston 用户态研究记录（已停止产品使用）

用户最新要求：构建我们自己的、采用较新软件的 rootfs，3DS Linux 只作为实现参考。
旧候选镜像不再作为产品交付，导入工具已从源码移除；下文保留为历史静态研究证据。
当前产品构建入口为 scripts/build-starry-arm32-rootfs.py，配置见
apps/starry/rootfs/arm32/README.md。不复制旧二进制 rootfs。

## 已核对的实际发布包

用户指出 3DS Linux 自带 Weston。已下载并静态检查 xerpi 的 5.10.0+ 发布 ZIP，
没有启动它的 Linux 内核。ZIP 内只有 FIRM、ARM9 固件、DTB 和 zImage；
rootfs 是 zImage 解压后的内嵌 gzip/newc，不是独立附件。
提取结果包含 Weston 9、libweston-9、fbdev-backend.so、Pixman、libinput、
libudev 与 glibc 2.31；原脚本为 openvt -c 2，再运行 Weston fbdev。
原 weston.ini 使用 transform=90。readelf 确认 weston 为 ARM ELF32 little-endian，
EABI5 hard-float、ARMv6KZ、VFPv2，依赖 libexec_weston.so.0 和 libc.so.6。

固定来源：
- https://github.com/xerpi/linux_3ds/releases/tag/5.10.0%2B
- https://gist.github.com/xerpi/3c720d345820691a2985502fcd80268f
- https://gist.github.com/xerpi/2cf375bd7d06ae1b2974
- https://gist.github.com/xerpi/b4f7e02076497032ca83d2a9a2bbc8ae

ZIP SHA-256：A87DD9E15392C49156171B9D488BF088C0AE27B181E151FFF53817376091343B

Old3DS ARM11 有 VFPv2，无 NEON；当前 Starry ARM 后端已有可选 VFPv2 状态，
Starry 内核依赖也启用了 fp-simd。当前 AT_HWCAP 仅广告 TLS，不把静态配置当作
glibc/Weston 已通过。内核软浮点 ABI 与用户程序硬浮点 ABI 可以共存；
用户共享库必须保持同一套 ABI，不能把 musl libc 替换进该 glibc 依赖集合。

## 导入与所有权

scripts/create-old3ds-weston-rootfs.py 只接受上述固定 SHA 的本地 ZIP，
在内存中检查 gzip、新 cpio 边界和路径，使用原 create-old3ds-rootfs.py
创建全新的 ext4 镜像，拒绝覆盖现有输出。整个流程不访问实卡。
先读入并验证 ZIP，再从同一份字节解析，避免校验后重新读取另一份包。

保留完整第三方用户态及原 start-weston.sh、西文字体和配置；
仅将绝对符号链接变为在虚拟根内含义相同的相对链接，展开常规文件硬链接，
跳过 Linux 的 dev/console 节点。设备通过现有 rootfs-shell 的 /dev 绑定提供。
保留其他特殊节点时不能随意伪造，本版对非预期节点明确拒绝。
增加来源记录和 /root/weston.sh，不运行第三方安装脚本或 Linux /sbin/init。
不改用户已有 FAT32、分区、rootfs 或 Starry 内核。

## 当前可用范围与后续顺序

这是供后续 glibc 与桌面接入使用的候选数据镜像，不是“桌面已启动”交付。
使用已有挂载助手指定另一镜像路径，避免覆盖当前可用 rootfs.img：
./mount-rootfs.sh /sdcard/starryos/weston9.img ro
./rootfs-shell.sh
进入后的 /bin/bash 本身就是该包的 glibc hard-float 程序，首先须有它的运行证据。
导入工具没有替换 /bin/bash 或混入软浮点 musl 库来掩盖兼容性问题。

/root/weston.sh 使用原 Weston fbdev 和 --tty=1，缺少 /dev/tty1 明确报错。
即使节点存在，原 Weston 的 VT ioctl 或设备打开失败也会正常返回错误。
没有增加假 VT、LD_PRELOAD 绕过、占位 ioctl 或替代 compositor。

后续工作：
1. 证明该 glibc loader、Bash 与 Weston --version 可运行，按真实错误补 ABI。
2. 在原共享终端层补 VT/seat 所需的真实状态与图形模式交接。
   Weston 9 launcher-direct 需要真实 tty major/minor、KDGETMODE、KDSETMODE、
   KDGKBMODE、KDSKBMUTE/KDSKBMODE、VT_ACTIVATE/WAITACTIVE/SETMODE 等。
   当前 Starry tty 已有 PTY、termios 与作业控制，但未实现这些 VT 状态机。
3. 核对 libudev/sysfs 与 evdev 能力枚举、输入所有权、退出后的归还。
4. 用原 /dev/fb0 mmap、RGB888 布局和 Pixman 旋转呈现，再接桌面与终端客户端。

对应上游源码固定版本：
https://github.com/wayland-mirror/weston/blob/9.0/libweston/launcher-direct.c
https://github.com/wayland-mirror/weston/blob/9.0/libweston/backend-fbdev/fbdev.c

本路线不以通用 ARM32 DRM 为首版前提。DRM 的原生宽度与布局工作仍保留，
未启用不受支持的 ARM32 DRM，也不分叉 Starry 调度器。

## 本批实际证据

导入工具 Python 编译检查、差异检查通过；实际生成新 ext4 镜像，
e2fsck -fn 五阶段通过（1453 个节点）；debugfs 确认 fbdev-backend.so
为普通文件，提取已安装的启动助手并通过 sh -n。
未运行 QEMU、Linux、Starry 启动模拟、glibc 或 Weston；无实机 GUI 证据。
仅修改宿主导入工具和文档，不改变内核系统调用实现。

IMG SHA-256：F6A7D3E936092C0EF287B3497C4E996DB5A79BDA7D95D1991E7B762E2DEA860B
ZIP SHA-256：8E6D8FB45EE312D1EBC2187444A914FCBB814C8F6B06FB30329C41CF76D59301
