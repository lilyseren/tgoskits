# v36 Weston 实机场景断言诊断

## 依据与判断边界

实机视频 3:08 启动成功，3:34 出现 rootfs Bash，3:50 输入 weston.sh，5:30 黑屏，5:33–5:39 断言退出。截图中 initial script 的 empty scene graph at repaint / 134，与后续裸 weston 的 XDG_RUNTIME_DIR 未设置是两个问题。unmapped surface/view 警告是线索，不能直接认定为 buffer 已释放或客户端已退出。

延迟 desktop-shell 25 秒、保留原 fade 的 QEMU 对照未复现断言，因此撤回将 startup-animation=none 作为修复的方案。本版恢复上游默认启动动画。实机 surface 的身份及失效来源尚未确认，不能宣布实机桌面已修复。

## 本轮改动

- 保留原重绘非空断言。在 libweston 用户态增加固定 128 条环形记录；正常记录不分配内存、不写日志。只在断言前输出最近记录及当时 view 状态。
- 记录 client commit 当前/待提交 buffer、surface map/unmap/destroy、view map/unmap/destroy/layer change、buffer 引用实际变化及被过滤的 invalid view。记录对象数值身份、label、role、map 状态、尺寸、output mask 和 layer；历史不解引用已销毁对象。
- 失败现场只快照当前有效 view；历史 buffer ref 地址可与 surface buffer_ref 对应，区分客户端撤销内容、销毁、引用变化和输出不匹配。有限环形历史可能覆盖较早事件，不宣称是完整协议追踪。
- Weston 独立打开 /dev/tty，避免修改父 Bash 共用的文件状态。启动脚本保存/恢复 termios，设可写 XDG font cache，并保存当前及上一次 compositor/client stderr 日志。恢复机制不证明最初桌面崩溃消失。
- 沿用原 v34 xtask 生成的 Old 3DS 内核，无本轮内核改动；保留冷启动、ARM9 和输入问题的未完成状态。

## 有区分力的对照

新增 diagnostics/null-background.c 是只用于诊断的真实 Wayland 客户端，不装入产品镜像。它绑定 desktop-shell，提交真实 SHM 背景，等第一帧回调后提交 NULL buffer。测试专用 initrd 将它替换为 privileged desktop-shell 客户端，禁用测试终端自动启动以避免另一个窗口掩盖空场景；原 fade 保留。

QEMU 原 StarryOS ARMv6K、PL011 与预留 RAM framebuffer 上：第一帧成功 → 同一 background surface 的 client-commit 从非空 buffer 到 NULL → surface-unmap → fade view destroy/unmap → SCENE_FAILURE ready=1 → 原断言。最新记录共 27 条。这验证对象历史可区分合法撤销内容导致的空场景；没有复现实机特有的 invalid-view 警告，因此不能据此称实机同源。

构建诊断客户端：使用自建 host/bin/arm-linux-gcc，包含 Weston buildroot-build/protocol，编译 null-background.c 和同目录 weston-desktop-shell-protocol.c，链接 -lwayland-client。只在测试 rootfs 用它替换 /usr/libexec/weston-desktop-shell。测试必须观察第一帧标记、SCENE_FAILURE 和原断言，缺任一即失败。

正常桌面同一 guest 启动成功，实际 Wayland Terminal 显示 AAAABBBB，写入证明文件，再 Ctrl+Alt+Q 正常退出，父 Bash 读回 input-ok。图片 v36-desktop-qemu.png 是该 guest 的真实扫描缓冲区，不是绘制示意。不能证明实机 fbcon/cache/SD/touch。

干净 weston-16.0.0 源码重新运行 integrate.py 后，compositor.c、scene-trace.inc、pixel-formats.c 与编译树逐字节一致；库交叉编译通过。rootfs ext4/tar/target 关键文件一致，e2fsck -fn 及 ZIP 完整 CRC/解压 SHA 校验通过。v36 没有 Rust 改动，不新增 Rust 构建或 Clippy 通过声明；v34 已记录的门禁限制仍成立。

## 唯一必要的实机采集

使用 v36 FIRM 和 rootfs-v36.img，进入 rootfs 后仅运行一次 ./weston.sh。若仍断言，暂不重启；日志保留在 RAM，重启会丢失。记录 /tmp/weston.log 中 SCENE_FAILURE 后的 SCENE 行，以及 /tmp/weston-clients.log 中断言或客户端退出信息。重点对照 invalid-scene-view 的 label、map、buffer/ref、mask/layer，与此前同一 surface 的 commit/unmap/destroy 顺序。

可先运行：grep -E 'SCENE_FAILURE|invalid-scene-view|client-commit|surface-unmap|surface-destroy|view-destroy' /tmp/weston.log，再 cat /tmp/weston-clients.log。若文本太长，分段拍照，保留行中 SCENE 序号。完整日志仍保留，第二次尝试前会将旧日志另存 -previous.log。现有实机截图不含对象状态，继续靠 QEMU 无异常无法补出该证据，这是剩余阻塞。

异常恢复复验：同一 guest 中对真实 Weston 发 SIGABRT，检查退出码 134、父 Bash F_GETFL 不变、stty -g 前后完全一致及测试 bind 文件恢复为 1，结果通过。测试 bind 是 UART 环境中的私有替代文件，仅验证脚本清理，不能声称实机 fbcon 交接通过。首次复验因精简 QEMU rootfs 缺 cp 命令别名退出 127；补充已有 BusyBox cp 后才通过，产品 rootfs 原本已有 /bin/cp。没有据此改动产品逻辑。

交付校验：FIRM SHA-256 03b7e2fc43886b6c60f0eba333adfaa1f693e8f91fb4a7320a014214ad50a8ff，15,718,912 字节；rootfs ZIP SHA-256 c7bf83fe033950f813c7bbe99523d9081e9d20903795bd832ea072bb23319391；解压镜像 SHA-256 2840847c1b3ee4a1440f6e8f04f0f8177a732e6ce8d1cb07d640062fb6010b11，268,435,456 字节。FIRM 不包含 SD 上完整桌面软件，必须配套 rootfs-v36.img。
