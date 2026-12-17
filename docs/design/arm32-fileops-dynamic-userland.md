# ARM32 文件管理与动态用户环境

## 问题、范围和成功标准

已有 BusyBox 的 rm/mv/ln/chmod 使用 ARM 的旧式路径入口，Starry 只开放了
x86_64 的对应薄包装。musl ftruncate/truncate 使用 ARM 194/193，却没有分派。
继续用程序侧替代命令会掩盖内核 ABI 缺口。本批接通这些入口，复用原 VFS、
凭据、文件描述符、memfd seals 与通知；不复制文件管理或修改共享调度器。
成功标准是实机普通文件创建、链接、改名、权限、截断与删除可用。

固定 Linux v6.6 arch/arm/tools/syscall.tbl、fs/namei.c 和 fs/open.c 对照：
link9/unlink10/chmod15/rename38/rmdir40/symlink83；truncate64 193、ftruncate64
194 的 loff_t 遵守 EABI 偶数寄存器对：r0为path/fd，r1为padding，r2低r3高。
共享截断入口内部长度使用i64；旧truncate92在分派处按native有符号off_t扩展；ftruncate93按Linux的unsigned
long读取，并在原打开文件对象上检查O_LARGEFILE与2GiB限制，memfd继续经过
原seal路径。其他64位架构ftruncate保持原宽度。负truncate长度在路径复制前
返回EINVAL，匹配Linux检查顺序。不借接入宣称全部权限/竞争均已通过；表中
保留无法确认。

## 所有权、替代方案与风险

所有用户指针继续由原vm_load_path_string处理。路径相对当前进程FS上下文；
原at实现持有凭据、挂载边界与VFS对象。失败返回原错误，不伪造成功。
删除通知仍只在原删除成功后发布，rename/link使用原VFS锁和资源所有权。
仅扩大ARM编译条件，x86_64参数/逻辑保持原状；64位长度不经usize截断。
不新增后台任务、缓存、硬件路径或持久格式。二进制接口属高风险；独立领域
审查仍是上游合入前置项，本地实验适配已获授权。

## 动态链接用户程序

原 ELF loader 已有PT_INTERP与auxv装配，不另写ARM加载器。提供同一BusyBox
源码构建的动态程序和musl 1.2.5共享libc作为可选命令，保留默认静态BusyBox、
静态Bash与/init。动态程序失败不会替换登录链。共享库不从其他发行版混入，
遵守ARMv6K/ARM指令/soft-float；提供musl许可证。程序先执行普通uname/ls，
而非将定制测试程序作为“发行版兼容”证据。仅接入musl不等于glibc兼容完成。

## 验证、回退与未完成

按用户要求优先给实机FIRM，不编译QEMU；使用原xtask Old3DS release、受影响
内核Clippy（如既有C交叉工具链阻塞则如实记录）、ARM用户态构建、脚本语法及
打包ELF依赖检查。完整正式ARM系统调用套件尚未运行，构建与用户普通程序都
不能替代完整语义回归。用户可在/tmp测试，v14 FIRM保留回退。动态程序仅在
手动调用时运行；rootfs仍为initramfs，不增加SD/NAND持久写入。

依据（固定版本）：
https://github.com/torvalds/linux/blob/v6.6/arch/arm/tools/syscall.tbl
https://github.com/torvalds/linux/blob/v6.6/fs/namei.c
https://github.com/torvalds/linux/blob/v6.6/fs/open.c


## 运行库构建记录

沿用已安装的 ARMv6K soft-float musl 1.2.5 源码与静态sysroot。共享目标须链接
编译器运行库，不能接受残留的未定义__aeabi_*或复数运算helper：

```sh
cd ../userland/musl-1.2.5
make -j4 LIBCC="$(arm-none-eabi-gcc -print-libgcc-file-name)" lib/libc.so
```

回到仓库，link-dynamic-busybox.py --busybox-build指向原BusyBox1.37.0已构建目录，
--sysroot指向该musl安装目录，--shared-libc指向新lib/libc.so，--output选择独立
busybox-dynamic。脚本只读取BusyBox生成的对象/库清单，不执行其中记录的shell。
输入对象沿用原ARMv6K/soft-float构建；重新链接为依赖libc.so的ET_EXEC，明确
PT_INTERP=/lib/ld-musl-arm.so.1。原静态BusyBox不改写。

发布副本在target/user/armv6k-musl/shared/libc.so strip-unneeded，原musl构建
文件保留。musl COPYRIGHT与编译器运行库copyright合并到发布许可证文件。
build.py新增可选--shared-libc/--musl-license/--dynamic-busybox参数，必须同时
提供且interactive才打包；检查ARM ELF32 little-endian、拒绝hard-float标志。
运行时libc.so、ld-musl-arm.so.1符号链接与busybox-dynamic都在原initramfs内。

实际构建的动态BusyBox PT_INTERP与NEEDED分别是上述路径与libc.so，ABI属性
没有超出ARMv6K能力；共享libc无未解析的强外部符号。这是链接/装配证据，
不是实机运行证明。直接运行 `busybox-dynamic uname -a`、`busybox-dynamic ls /`
和`/lib/ld-musl-arm.so.1 --list /bin/busybox-dynamic`确认后再扩大默认动态环境。


## 本批实际验证

原xtask最终Old3DS release构建通过，Cargo阶段114.03s，总123.72s。ARM C使用
-Wall -Wextra -Werror成功打包；动态BusyBox链接与解释器/依赖检查通过。格式、
差异与Python语法检查通过。内核Clippy在AArch64首项因缺aarch64-linux-musl-gcc
受阻，余83项未运行；没有把它记录为通过。按用户要求没有QEMU运行，v15
文件操作与动态BusyBox实机尚待确认。正式ARM syscall套件与独立领域审查待完成。
FIRM 15596544字节，SHA256
8295c6f37dfcf09dd831e5539b9fbd9a5c3e76165b3e7c7858cff8587ca261ea。
