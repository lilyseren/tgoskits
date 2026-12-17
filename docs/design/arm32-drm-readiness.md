# ARM32 DRM 与 Weston 路线记录

## 已有交付与分支

old3ds-armv6k保留v22 rootfs/SD交付（dedb370），RO/RW候选使用同一份v21内核。
用户暂缓实机测试；启动稳定性、SD识别/写入、rootfs挂载/执行均未实机确认。
codex/arm32-drm是独立本地准备分支，不推送。DRM启用的两个构建改动单独stash
为arm32-drm-enablement-build-experiment，生产分支仍明确禁用未完成的ARM32 DRM。

## 当前共享核心的范围

kdrm-core自己明确声明当前只面向64位小端目标。首次启用原DRM链路时，
原xtask ARMv6K构建在kdrm-core报告1166条错误：1144条固定布局断言，22条类型不符。
这不是1166个独立算法问题，也不能靠删除布局断言宣布32位支持。
本分支改IRQ flags和通知/驱动回调为native c_ulong，页索引/长度按native C类型，
mock File零初始化不假设padding长度；VMA入口的32位页号无损扩宽到原64位分配器。
保留所有原64位布局断言及原对象/锁/调度/分配算法。诊断构建剩1144条布局断言
和2条类型错误：dma_resv超时参数c_long、vblank mod_timer截止值c_ulong。
下一步需核对native jiffies回绕/超时哨兵语义，不做可能截断或变负的盲目强转。

布局工作须区分Linux UAPI wire结构和内核内部对象。保留原64位参照，补ARM EABI
独立C布局依据，审计硬编码padding及所有分配/container_of边界；不能仅把Rust
编译器算出的结果回填为断言而冒充独立ABI证明。当前尚无ARM32 DRM可运行结果。

## 显示设备能力缺口

原ax-drm GEM dumb路径支持CPU backing回退，使用Xrgb8888；Luma驱动目前只接受
其既有Rgb888 VRAM backing。即使核心编译通过，也还要在原DisplayController
驱动层提供合法的呈现能力，不能把有/dev/dri节点当成Weston能显示。

## 可行的初次GUI路线

Weston 10的上游fbdev后端通过标准/dev/fb0、mmap和FBIO ioctl使用Pixman绘制；
构建选项deprecated-backend-fbdev仍存在。Old3DS首个桌面可先评估这一既有用户态
路径，同时将通用ARM32 DRM作为独立后续贡献，不重写内核或假造KMS支持。
仍需核对VT/seat/evdev能力、旋转与RGB布局，构建实际依赖；当前未编译或运行Weston。
https://github.com/wayland-mirror/weston/blob/10.0/libweston/backend-fbdev/fbdev.c
https://github.com/wayland-mirror/weston/blob/10.0/meson_options.txt

本批类型修正的kdrm-core原xtask Clippy四个既有目标配置全部通过。
ARM诊断构建仍失败，不生成DRM固件；所有布局断言保留。DRM启用实验已隔离在
stash，未改变可交付内核的能力声明。共享C类型准备可独立审查和复用。
