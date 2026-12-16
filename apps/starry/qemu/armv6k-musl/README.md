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
