# ARM32 C 依赖接入检查点

本批针对原 StarryOS 构建实际暴露的 C ABI 缺口，不改变原调度/进程算法。

## setjmp 存储声明

原 POSIX 头文件没有 ARM 分支，bindgen 因未知 __jmp_buf 无法编译。采用 musl ARM EABI 的 `unsigned long long[32]` 存储定义，保持 256 字节、8 字节对齐；外层信号掩码结构保留原字段，ARM32 下总大小 392 字节。
来源：https://git.musl-libc.org/cgit/musl/plain/arch/arm/bits/setjmp.h （2026-12-15 核对）。
扩展原公开 C 头文件测试：原 ARM32 头文件确定失败，修复后 ARM32/AArch64 编译通过。此处只完善真实 ABI 存储声明，不声称 setjmp/longjmp 的 ARM 执行实现已完成。

## lwprintf 构建与绑定

原 lwprintf-rs 0.3.3 在裸机 arm 上主动 panic，且无可直接升级的已发布 ARM 版本。保留实际格式化实现，使用原版本的最小本地组件修补 C 交叉编译与绑定；来源、差异和恢复上游依赖的条件见 components/lwprintf-rs/PORTING.md。
不能通过改变目标架构名、关闭内核功能或注入空格式化器绕过此问题。
ARM 专有 C 规则留在依赖构建分支，StarryOS 只选择依赖；没有 3DS 地址、设备或调度策略。

## 所有权与风险

C 与 Rust 的指针、整数、size_t、va_list 必须匹配目标 ABI；header 查询失败或 hard-float 裸机目标请求明确失败。调用方仍须保证 C 字符串、可变参数类型和独占输出缓冲区有效。
宿主调用测试只证明宿主 ABI，ARM 目标检查只证明相应 C/Rust 代码编译。ARM 上的真实调用、原内核启动及用户态均待后续验证，不能用绿色宿主测试代替。
本地代码可按提交回滚；正式上游合入前仍需对应领域审查。此批没有设备写入或持久数据迁移。
