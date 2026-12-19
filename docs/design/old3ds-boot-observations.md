# Old3DS 随机启动停滞：新增实机观察

## 1. 启动停滞

本记录区分用户实机观察与源码事实，避免将最后一条可见日志直接当作卡死原因。

### 1.1 实机观察

用户反馈最新版仍随机卡死。卡死被观察为集中在 Boot at 1970-... UTC 后很短时间；
长期不开机后首次启动似乎较正常，几分钟内关机再启动更易卡死，
但用户明确指出这个时间关联尚不确定。未提供本次测试固件 SHA，不能将观察
当作已经隔离出某一具体代码修订或硬件根因。

### 1.2 源码范围

源码事实：`os/arceos/modules/axruntime/src/bootstrap.rs` 在 Boot at 前已经发布 scheduler CPU、
启动 ktimer 服务、启用 IRQ、完成设备 probe 和 runtime console 激活。
Boot at 后依次进入原 fs::init、GPU、input、net、vsock 等初始化。
因此该行是范围标记，不能据其时间字符串判定 RTC/1970 就是卡死原因。
后续应以已有调用链和硬件初始化所有权检查缩小范围，不继续刷屏或虚构修复结果。

## 2. 日志降噪

本次仅调整板级日志配置，优先恢复普通终端可读性，随机启动停滞仍未解决。

### 2.1 配置行为

用户要求关闭当前干扰普通终端的调试输出。`old3ds-armv6k-sd.toml` 和 `old3ds-armv6k.toml` 两份板级构建配置
log 改为 Error，关闭 Info/Warning/Debug/Trace 的普通日志，保留 error 和 panic。
ddebug0.5.5 的 DebugSite 默认 flags=0，未改共享动态调试实现。
原 ASCII banner 和 Boot at 这类显式启动提示不属于持续日志，仍保留。
不改调度、中断、计时或设备初始化逻辑；此变更不代表卡死已修复。

### 2.2 验证边界

SD 配置通过原 `cargo xtask starry build --arch arm --target armv6k-none-eabi`
release 构建（106.23 秒），随后由 `scripts/package-old3ds-starry.py` 打包。
未运行 QEMU，未作实机确认；不能将构建成功作为随机卡死修复证据。


## 3. 后续实机事实

后续信息需要区分启动停滞、切入 SD shell 失败及实验变量之间的因果边界。

### 3.1 速度与缓存

用户指出开启缓存也会加快执行，可能暴露中断交错、共享状态发布或外设时序
缺陷。这个解释尚未排除；v28 改缓存策略也可能改变速度，结果只能作为线索，
不能单凭成功或失败断定缓存硬件或属性就是根因。

### 3.2 独立的 rootfs 错误

v27 照片至少证明一次已进入 bootstrap Bash，SD 与 ext4 镜像只读挂载成功。
用户确认 mountpoint 能识别 /mnt/rootfs，而 /mnt/rootfs/bin/bash 不存在。
主机复核 v25 镜像也缺少 Bash，已定位为 Buildroot 依赖配置问题；它不解释
先前在 Boot at 附近出现的所有随机停滞。修正记录见 old3ds-rootfs-bash-gate.md。
