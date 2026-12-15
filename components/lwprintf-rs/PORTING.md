# lwprintf-rs 临时本地依赖修补

来源：crates.io lwprintf-rs 0.3.3，Rust 上游提交 `6a42a77b968bd5da5e92788ee5d219c20c798d6f`，发布包 SHA-256 `eaa1793daa377959c5d73ee413228fe8f8ebfbac58f02b14d662da7d115a0222`。
原仓库：https://github.com/Godones/lwprintf-rs 。保留原作者、许可证及实际使用的 C 源码/头文件；不复制无关文档图片与未启用的 OS 后端。新增文件不代表重新实现格式化器。

当前已发布版本和核对的上游 main 均未支持裸机 ARM。StarryOS 通过 path + version 依赖该本地组件，使修补可重复构建；不修改用户 Cargo registry 缓存，不要求未发布的远程提交。

改动范围：

- 裸机 soft-float ARM 使用 cc 的目标 CC/CFLAGS 配置；未指定 CC 时使用通用 arm-none-eabi-gcc，兼容自定义 Rust target 名称。通过实际 C 编译器查询头文件搜索路径，传给 bindgen，而非硬编码 3DS 路径或伪装为 AArch64。
- ARM bindgen 使用真实目标，不修改全局 TARGET；原四架构的 musl 构建分支保留。尚未验证其他架构的交叉 C 工具链运行。
- 绑定仅包含 lwprintf 公共 API，避免将 string.h 中无关 libc 符号导入本库。
- 按项目固定工具链去掉已稳定 c_variadic 的过时 feature 属性；保留公开 i32 SIZE_MAX 哨兵 -1，转换为 usize 后仍为最大缓冲区大小。
- 保留原 C 格式化实现；加入一个 Rust 到 C 的指针/整数/64 位可变参数宿主调用测试，并由原 xtask std 入口持续执行。

验证分开报告：宿主格式化执行；标准 ARMv6 及项目自定义 ARMv6K 目标的 C/Rust 编译检查。ARM 检查不等于 ARM 上的格式化运行验证，后者需在真实原内核接通后补齐。

后续将此依赖修补提交其原维护者审查。上游发布包含所需 ARM 支持的版本后，核对 ABI、编译与执行结果，再将 StarryOS 恢复为普通版本依赖并删除本地副本。本地修补不涉及 StarryOS 调度器、进程管理或板级启动逻辑。
