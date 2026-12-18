# Weston 16 fbdev 适配边界

目标是尽快运行真实桌面与 weston-terminal，保留新版用户态和 Starry 原内核。
全量 ARM32 DRM 尚有原生布局障碍；用户态 fbdev 是现有合法资源渠道。
不复制 3DS Linux 的二进制，不替代原 compositor、renderer、调度器或用户程序。

backend-fbdev 是独立模块，公共枚举追加成员以保留既有值；原后端默认行为不改。
integrate.py 对固定 Weston16 源码检查全部上下文后才写入集成点，
Buildroot POST_PATCH 负责装入文件，Meson 正常构建该模块。需要构建证据，
文本替换检查本身不证明运行成功。

后端独占本进程的 fd0 输入和 fbdev mmap，使用已有单线程 Wayland event loop。
验证可见尺寸、stride、像素位域、映射长度及溢出；只声明实际支持的 SDR 格式。
renderbuffer 通过原 Pixman create/repaint/destroy 生命周期引用该映射。
输出不提供模式切换；输出销毁先释放 renderer buffer，再由 backend 销毁映射。
遵循原 compositor 先释放输出、再销毁 backend 的顺序，不能提前 munmap。
没有 framebuffer 私有物理地址、3DS 寄存器或内核调度代码。

前台 TTY 设置 raw/nonblocking，并在退出和初始化失败时恢复。
读取真实原 PTY 字节，映射为标准键事件，不创建假键盘设备。
Escape 序列有长度和等待上限，未知/不完整序列回送为普通按键而非永久等待。
仅单一 US/ASCII 键盘入口，不承诺鼠标、Unicode、全修饰键或多 seat。
Ctrl+Alt+Q 通过原 compositor binding 正常退出。

启动脚本保存 stdin 后显式传给后台 compositor，避免 shell 将它替换成 /dev/null。
脚本暂停原文本 sink，等待 compositor 结束，然后恢复原文本状态。
不是 Linux VT/KDSETMODE 实现；手动绕过脚本、SIGKILL 或两个 root 图形程序竞争
不具备完整所有权保证。首版需要在原物理板上证明呈现、输入和正常恢复，
不以 fake ioctl、headless 截图或单独测试内核作为成功证据。
