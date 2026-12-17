# Old3DS SD 与 rootfs 接入

## 问题与选择

内置FIRM受16MiB staging约束，不能承载完整图形rootfs；用户要求SD作为rootfs。
复用sdmmc-protocol的卡初始化、rdif块控制器与原块运行时，不复制协议或调度器。
新增可复用TMIO主控制器核心及ax-driver FDT适配。Old3DS是第一个消费者。

比较：沿用ARM9 VirtIO/PXI固件需要新的传输与FIFO RPC/IRQ桥；直接映射controller3
可省该层。CFG9_SDMMCCTL(0x10000020)设bit8、清bit9和SD掉电bit0，把SD接至
ARM11 0x10100000；无线SDIO仍为独立0x10122000。IRQ候选0x42/0x43来自3dbrew，
其中命令/数据IRQ仍须实机确认。不因读到地址就声明可用。

ARM9仅在既有FIRM交接处做一次板级路由/供电配置，再发布原mailbox ready；
ARM11 FDT提供MMIO、时钟、IRQ。ARM9不运行新内核，也不服务磁盘请求。
TMIO核心不含3DS地址、FDT、OS调度或文件系统策略。

## 所有权和执行上下文

- 原SD/MMC事务持有唯一请求、缓冲区与错误状态；核心最多一个在途事务。
- 硬IRQ端点只读取status、mask全部completion、W0C确认、以AtomicU32发布状态；
  不读写FIFO、不分配、不完成请求。原rdif IRQ适配唤醒原块任务。
- 任务只在AcknowledgedIrq消费快照，进行一块最多512字节的16位FIFO拷贝，
  然后写固定completion mask重新使能；两端不RMW共享mask，避免IRQ抢占竞争。
  清理旧status/mailbox后才能发新命令，清理顺序阻止旧完成归属新请求。
- PIO缓冲区保持CPU所有权，绝不把DMA总线地址当CPU指针。PreparedDma在没有
  硬件DMA时转回CpuDmaBuffer，新增CPU完成入口返回CompletedDma，不伪造device
  DMA完成、也不在CPU写入后执行可能丢脏数据的失效。无DMA引擎可继续触碰内存。
- 错误/取消屏蔽IRQ并复位CMD/FIFO，恢复时钟/位宽，之后才能释放原事务。
  CMD/DAT只由IRQ推进；RegisterRetry仅用于时钟/供电等定时寄存器阶段。
- 首版只声明1/4位、3.3V、<=25MHz及单块<=512字节，块限额交原运行时拆分。
  不支持多块CMD12/UHS/SDIO中断时明确拒绝，不提供空实现。

## rootfs、验证与回退

原块层发现卡后走原分区与文件系统；先挂载可读文件并读取rootfs，再按实际
SD格式选择根切换。保留现有FAT32及全部文件；用户授权在保留文件前提下缩减FAT32新建分区，
或使用FAT32上的img/dd rootfs镜像。不得擅自格式化或覆盖现有文件。默认/initramfs保留回退。
暂不把热拔插、写入耐久性或完整rootfs声明为已通过。

使用原xtask目标构建、定向Clippy、必要的状态/所有权检查；不编译QEMU，按用户
偏好给实机FIRM。新硬件/unsafe边界需上游合入前领域独立审查；本地为实验适配。
成功标准：真实SD容量、分区、文件读取与rootfs装载，编译不能替代这些证据。

硬件依据：linux-3ds ctr_sdhc.c/.h核对TMIO寄存器、R2响应移位、W0C、16位FIFO；
独立Rust实现，不复制其GPL实现。3dbrew CONFIG9 Registers oldid22213及ARM11
Interrupts核对路由/资源；参考arm9linuxfw 206978444c04c65d1fc9e5a841196f7bd1623926。

## 当前实现与保留边界

v20异常返回修复候选已生成，用户要求暂缓实机测试，先继续SD。
现有TMIO实现单块读写（每次最多512字节）、1/4位、固定3.3V、默认速度。
不支持多块、UHS、SDIO或切断外部固定电源，明确返回Unsupported。
默认板级块设备read_only=true，禁止任何卡写入；原FAT32内容保持原样。
CMD/DAT成功或失败只由AcknowledgedIrq推进；协议原定时路径推进寄存器延时。
CPU-only完成保留PIO写入的脏数据，不走设备DMA完成时的失效路径。
请求归属Arc和单调事务号阻止错宿主/过期/重复推进；硬IRQ不借用请求。
同一控制器一次一个事务，无新OS任务或自定义调度。

设备归入原MMC设备命名，预期/dev/mmcblk0及其分区；FAT已有原内核支持。
新增可选用户脚本./mount-sd.sh [块设备]，只读VFAT挂载到/sdcard。
./mount-rootfs.sh [镜像]使用原loop设备和ext4接口，只读挂载/mnt/rootfs，
默认/sdcard/starryos/rootfs.img，不创建或修改卡上镜像，不自动切换init。
独立分区rootfs也可复用原mount；镜像/挂载/真实根切换仍需后续实机确认。
不要把块节点注册日志当作识别了卡：应确认协议返回的真实容量、分区和文件。

## 本批验证记录

最终原xtask ARMv6K SD配置release构建通过（170.70秒），FIRM打包校验通过。
TMIO/dma-api的xtask Clippy共4项通过，ax-fs-ng共4项通过。
ax-driver矩阵前45项通过，随后在非SD的sg2002-dwc2项因离线缓存缺少
bit-struct 0.3.2而停止；包括tmio-sd在内的剩余矩阵项未完成，不把它写成全矩阵通过。
TMIO适配器已随最终ARMv6K完整内核构建。未运行QEMU，未访问或写入任何实卡。
脚本语法检查、Python编译检查通过，最终256MiB ext4镜像e2fsck只读检查通过。
抽查镜像/bin/bash为0755、uid/gid=0；这是镜像静态证据，不是3DS运行证据。

v21 FIRM: 613302C1FC428AC7BD5FEFF891538ECC47AA6E0521926CA6833EA7008B8C8660
用户暂不测试：真实IRQ路由、卡容量、分区、VFAT/loop/ext4实机挂载未确认；
v20随机冷启动修复同样未实机确认。默认FAT32不格式化、不缩容，rootfs先使用镜像。
设备节点的原始read/write当前仍是上游PhysicalBlock的EIO边界，不能用dd/blkid
读取块节点判定本驱动失败；原mount入口直接通过卷租约读取并挂载。

## v22 rootfs 交互环境与写入策略

新增rootfs-shell.sh通过原chroot系统调用进入已挂载镜像，复用原/dev、/proc、
/sys、/sdcard，镜像内/tmp用tmpfs。退出回到原终端，不替换PID 1，不删除initramfs。
绑定挂载作为显式准备状态保留，可重复进入；失败或退出后用unmount-rootfs.sh
按顺序卸载，先sync，不强制/懒卸载，busy和flush错误直接返回。
脚本限制根路径在/mnt下并检查已挂载及/bin/bash，防止误把原根当目标。
BusyBox已编入mountpoint、chroot、mount、umount、sync，ARM32 chroot分派原本已存在。
没有改动系统调用语义或共享内核。

可选old3ds-armv6k-sd-rw.dts只删除控制器read-only属性，复用同一内核和原队列。
两种FIRM均不自动挂载或写文件；正常DTS及RO交付仍保留只读。后续在RW策略下
可显式./mount-sd.sh /dev/mmcblk0p1 rw，./mount-rootfs.sh /sdcard/starryos/rootfs.img rw，
再./rootfs-shell.sh。实际持久化、sync、卸载及重启后保留文件仍须板端确认。
RW镜像更新作用于新建rootfs.img；不提供格式化、缩容或覆盖现有文件的命令。

v22验证：shell语法检查通过，BusyBox生成表确认包含所需五个applet；DTС编译并
检查可写DTB仅移除read-only，原资源属性保留。复用v21已构建的kernel ELF，
只重建用户态归档与FIRM，不重复内核/QEMU构建。新镜像e2fsck只读检查通过。
RO FIRM: 26A931C56E829FE57B67393000C74E0F973795CE27C08567CC05053F805D3768
RW FIRM: CC8C2732185585C7A62427CE0B3170D740B341AE0406B3B5F10E5E3DC1775353
IMG: 715302FA5D2DFAEC6CDC7D1256D863FC3E68FCFB8845D2C0B9A00F2ADCF641E1
以上均未实机验证；可写候选不等于已证明SD写入正确或持久化可用。
