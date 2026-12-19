# 自建 rootfs 缺失 Bash 的修复

用户的 v27 实机照片显示 SD 与 ext4 镜像均已挂载，却退回 bootstrap shell。后续命令确认 `/mnt/rootfs` 是挂载点，`/mnt/rootfs/bin/bash` 不存在；这与随机启动停滞是两个问题。

## 1. 确定的原因

旧版入口脚本将挂载失败和 Bash 缺失合并为同一条提示，掩盖了镜像内容缺失。主机对实际交付的 v25 ext4 文件执行 `debugfs stat`，也确认 `/bin/bash`、`/usr/bin/bash` 均不存在。

### 1.1 配置依赖

Buildroot 的 Bash 选项受 `BR2_PACKAGE_BUSYBOX_SHOW_OTHERS` 控制。原 defconfig 写了 `BR2_PACKAGE_BASH=y`，但未启用前置项，解析后的 `.config` 没有 Bash，交付包清单也没有 Bash。此前宣称 v25 会进入源码构建 Bash 不准确，旧交付记录已补充勘误。

### 1.2 最小修正

`starry_arm11_glibc_defconfig` 现在开启前置项；`scripts/build-starry-arm32-rootfs.py` 验证解析后配置中的前置项、Bash 和 `/bin/sh` 选择。复用原 Buildroot Bash/readline 包，重新源码编译，没有从其他系统复制 Bash 二进制，也没有修改内核 stat 或挂载逻辑。

## 2. 验收边界

构建退出成功不足以证明目标镜像包含启动契约要求的文件，因此本修正检查实际归档与实际 ext4 内容。

### 2.1 打包门禁

`verify_rootfs_archive()` 对当前未合并 `/usr` 的 rootfs 布局检查 Bash、Weston、weston-terminal、starry-terminal、Fastfetch、Nano、启动脚本与 fbdev 后端，并检查 Bash 为 ARM ELF32 hard-float。该检查先在旧归档上确定性失败于 `/bin/bash`，新归档通过。

### 2.2 实际产物

最终镜像内的八个关键文件经 debugfs 导出，与 tar 中对应文件逐字节一致；Bash 的动态加载器存在，readelf 显示 ARMv6K、VFPv2 和 VFP 参数 ABI。ext4 经 e2fsck -fn 五阶段检查通过。新包清单包含 Bash 5.2.37、readline 8.3；这些证据不等于 glibc Bash 或 Weston 已在 3DS 实机运行。
