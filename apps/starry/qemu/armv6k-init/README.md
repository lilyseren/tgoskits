# ARMv6K first userspace init

This is a small, persistent Linux ARM EABI program for the original Starry
initramfs/VFS/ELF/process path. It uses `write` and time32 `nanosleep` once per
second. It contains no kernel, scheduler, allocator or board driver.

Build on the Linux development host:

```sh
python3 apps/starry/qemu/armv6k-init/build.py
```

The result is `target/user/armv6k-init/initramfs.cpio`, containing executable
`/init`. Its ELF32 ARM-state entry and program headers are mapped above the
ARM32 user lower bound; it has no libc, dynamic linker or floating-point ABI
dependencies. The archive is standard uncompressed `newc`.

Build the original kernel with its RealView board configuration, then boot:

```sh
python3 scripts/run-armv6k-realview.py --initrd target/user/armv6k-init/initramfs.cpio
```

For the existing desktop UART window, pass the same `--workdir` and `--uart-log`
used by that window. `--restart` replaces only the matching owned QEMU instance.

Observed on QEMU ARM11: the original kernel enters user space at 0x10054, the
program writes its line, and the original nanosleep/timer/scheduler path wakes
it to repeat. This covers an actual user process, not full libc, signals,
exec/fork/exit coverage, shell compatibility or Old 3DS hardware startup.
