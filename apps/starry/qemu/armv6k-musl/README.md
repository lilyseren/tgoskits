# ARMv6K musl 用户程序检查点

这是原 StarryOS 的普通静态 C 用户程序，使用正式 musl 启动代码与 libc。
它通过原 initramfs、VFS、ELF 加载器、进程和共享运行时执行，不包含替代内核。

## 构建

使用官方 musl 1.2.5 源码：
https://musl.libc.org/releases/musl-1.2.5.tar.gz

归档 SHA-256：
`a9a118bbe84d8764da0ea0d28b3ab3fae8477fc7e4085d90102b8596fc7c75e4`

把源码解压在仓库外，并选择仓库外的安装目录：

```sh
./configure --target=arm-linux-musleabi --prefix=/absolute/path/musl-armv6k \
  --disable-shared CC='clang --target=arm-linux-musleabi' \
  AR=arm-none-eabi-ar RANLIB=arm-none-eabi-ranlib \
  CFLAGS='-O2 -march=armv6k -marm -mfloat-abi=soft' LDFLAGS='-fuse-ld=lld'
make -j2
make install
```

从 TGOSKits 根目录运行：

```sh
python3 apps/starry/qemu/armv6k-musl/build.py --sysroot /absolute/path/musl-armv6k
CARGO_NET_OFFLINE=true CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_BUILD_JOBS=2 cargo xtask starry build --arch arm --target armv6k-none-eabi --config os/StarryOS/configs/board/qemu-realview-eb-armv6k.toml --smp 1
python3 scripts/run-armv6k-realview.py --elf target/armv6k-none-eabi/release/starryos --board realview-eb-mpcore --workdir ../qemu-musl --initrd target/user/armv6k-musl/initramfs.cpio --gdb-port 12352
```

用户程序还需要 clang、ld.lld 和 arm-none-eabi-gcc 提供的 libgcc。
它是 ELF32 EABI5、ARMv6K ARM 指令、软浮点静态 EXEC；PHDR 位于可加载段内，
含真实 PT_TLS。产物全部放入 target/。

## 实际证据与边界

2026-12-16，原 xtask 内核在 QEMU realview-eb-mpcore 实际输出：

```text
ARM32 musl /init: libc startup reached main, pid=1
ARM32 musl: TLS, malloc, file I/O and metadata ready
ARM32 musl exec child: pid=2 TLS=12345678
StarryOS ARM32 musl /init: libc TLS VFS fork exec wait PASS
```

父进程验证子进程退出码 37、exec 后初始 TLS 与 fork 后父进程 TLS 隔离。
同时检查 malloc、原 VFS 文件读写、stat64 家族布局、超过 4 GiB 的文件偏移、
旧 lseek 的 EOVERFLOW，以及 ARM 私有 get_tls 与硬件 TPIDRURO 一致。

修复前同一程序在子进程退出后停止：GDB 读到 TTBR0=0、递归 Abort。
修复后原退出/地址空间回收/wait 流程返回；调度器与进程算法没有替换。

这是原内核应用集成证据，尚未接入正式 Starry 系统调用测试套件。
不能据此宣称完整 Linux ABI、信号处理、pthread、vfork、动态链接、
发行版启动或 Old 3DS 实机通过。独立设计/unsafe 审查仍待完成。

资源限制扩展：同一 init 直接调用 ARM old_getrlimit(76)、ugetrlimit、
setrlimit，检查八字节结构、旧接口饱和、软限制更新与恢复，以及 EFAULT 优先级。
完整权限/并发与正式套件覆盖仍未完成。

## BusyBox 与 Bash 用户环境

可选参数需要一起提供：

```sh
python3 apps/starry/qemu/armv6k-musl/build.py --sysroot ../userland/musl-armv6k \
  --busybox ../userland/busybox-1.37.0/busybox --bash ../userland/bash-5.2.37/bash
```

生成的原 newc 包含 /bin/busybox、/bin/sh 链接、/bin/bash 和
/etc/shell-milestone.sh。原 /init 依次 fork/exec 两种 shell，父进程检查退出状态；
脚本使用真实信号 trap、管道、重定向、命令替换、外部命令和非零子进程退出。
最终持续显示 STARRY_ARM32_BUSYBOX_BASH_MILESTONE_PASS。
这不是交互终端、完整作业控制、OpenRC 或发行版启动证明。

本地源与工具链均在仓库外解压，未把第三方源码或二进制加入本仓库：

| 下载 | SHA-256 |
| --- | --- |
| https://busybox.net/downloads/busybox-1.37.0.tar.bz2 | 3311dff32e746499f4df0d5df04d7eb396382d7e108bb9250e7b519b837043a4 |
| https://ftp.gnu.org/gnu/bash/bash-5.2.37.tar.gz | 9599b22ecd1d5787ad7d3b7bf0c59f312b3396d1e281175dd1f8a4014da621ff |
| https://musl.cc/arm-linux-musleabi-cross.tgz | d70c607101fee5330083463feacf5992892a85b826d1626094500e0c37ec7d25 |

工具链 URL 为可变下载名，应先检查记录的归档摘要；摘要只标识本批实际使用的文件。
BusyBox 1.37.0 使用 ARCH=arm defconfig，关闭 SHA1_HWACCEL 与 SHA256_HWACCEL，
保留普通软件哈希；ARM11 不提供配置要求的 SHA 指令。构建示例：

```sh
make ARCH=arm defconfig
sed -i 's/CONFIG_SHA1_HWACCEL=y/# CONFIG_SHA1_HWACCEL is not set/; s/CONFIG_SHA256_HWACCEL=y/# CONFIG_SHA256_HWACCEL is not set/' .config
make -j2 ARCH=arm CROSS_COMPILE=/absolute/path/arm-linux-musleabi-cross/bin/arm-linux-musleabi- CONFIG_STATIC=y EXTRA_CFLAGS='-march=armv6k -marm -mfloat-abi=soft'
```

Bash 使用工具链 bin 加入 PATH 后：

```sh
CC=arm-linux-musleabi-gcc CFLAGS='-O2 -march=armv6k -marm -mfloat-abi=soft' LDFLAGS=-static \
  ./configure --host=arm-linux-musleabi --build=x86_64-pc-linux-gnu \
  --enable-static-link --without-bash-malloc --disable-nls --disable-readline
make -j2
```

禁用的是 Bash 的 readline 编辑界面，并未禁用脚本、管道、信号或进程功能。
本批 BusyBox 是无外部解释器的静态 PIE，由其 libc 自行处理重定位；
不能据此推断已验证独立动态加载器及共享库应用。

## 双屏交互终端

--interactive选择terminal.c作为/init，而不是循环打印PASS的工作负载init。
它建立原PTY并启动带Readline的GNU Bash，底屏键盘只通过evdev/fb1访问硬件。
传入--nano、--neofetch、--terminfo以及原--busybox/--bash路径；
BusyBox二进制旁的include/applet_tables.h用于准确安装已编译的applet链接。
Neofetch必须保持官方脚本字节不变，旁边提供neofetch-LICENSE.md。
/usr/bin是指向/bin的链接，使原脚本#!/usr/bin/env bash正常解析。
TERM=vt100，TERMINFO=/usr/share/terminfo；归档同时包含linux/xterm条目。
可选/etc/terminal-startup.sh由普通/root/.bashrc读取，默认归档不含此文件。

本次外部用户程序：
BusyBox1.37.0、Bash5.2.37、Nano8.3、ncurses6.5和Neofetch7.1.0。
C程序均以-march=armv6k -marm -mfloat-abi=soft静态链接。
BusyBox禁用SHA1/SHA256硬件加速；Bash启用其自带Readline、不使用自带malloc、
禁用NLS。ncurses使用--enable-widec --without-shared --with-normal，
Nano指定目标ncurses include和lib目录，--disable-nls --disable-libmagic。
源码与大型工具链在仓库外userland目录；不将代理或凭据写进构建产物。

键盘统一使用DejaVu Sans Mono 13px的8x16二值栅格，许可随源码与rootfs提供。
符号页和三页Fn通过用户程序切换，Ctrl/Shift/Alt为一次性等待组合键。
Fn第三页或实体Select三次后按X可进行两点触摸校准；校准文件在当前内存根中，
没有承诺重启持久化。A/Start=Enter，B=Backspace，X=Tab，Y=Esc，
方向键=光标，L=Ctrl，R=Shift，Select=Fn页面；第三页X特指校准。
默认快速顶屏，/root/enable-fb0.sh做一次性交接；重启恢复早期默认所有者。

详细分层、失败行为、实机限制与运行证据见docs/old3ds-terminal.md。
