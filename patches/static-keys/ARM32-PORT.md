# ARM32 本地补丁

来源：crates.io static-keys 0.8.2，原实现与许可保留。
新增 ARM-state/little-endian B imm24 与 MOV r0,r0 标签，记录使用三个 32 位相对字段，JumpEntry 明确 repr(C)。分支偏移考虑 PC+8，拒绝未对齐、超出范围及 Thumb 模式。
none 后端沿用原代码所有权约定，新增 ARM11 D-cache clean、写缓冲完成、I-cache 失效及取指同步。没有替换成另一套静态键算法，也未改变其他架构的指令实现。
当前只按 StarryOS 原版 ARM32 构建验证编译，运行切换与链接后的标签边界待独立验证。

工作区通过统一 crates.io patch 选择同一份 static-keys，避免 Starry 与模块加载器各自初始化同一跳转表。
