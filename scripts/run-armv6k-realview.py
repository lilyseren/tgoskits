#!/usr/bin/env python3
"""Boot an original xtask-built ARM32 Starry ELF on QEMU RealView EB.

Only transports the ELF, truthful board FDT and Linux ARM register handoff.
All kernel initialization and scheduling remain in someboot/ArceOS/StarryOS.
"""
import argparse
import os
from pathlib import Path
import signal
import struct
import subprocess
import time

root = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--board', choices=['realview-eb', 'realview-eb-mpcore'], default='realview-eb')
p.add_argument('--elf', type=Path, default=root / 'target/armv6k-none-eabi/release/starryos')
p.add_argument('--workdir', type=Path, default=root / 'target/qemu-armv6k-realview')
p.add_argument('--uart-log', type=Path)
p.add_argument('--serial-socket', type=Path, help='Interactive UART socket, also recorded in uart.log')
p.add_argument('--manual-fbcon', action='store_true', help='Keep early screen output until explicit fbcon binding')
p.add_argument('--initrd', type=Path)
p.add_argument('--ram-framebuffer', action='store_true', help='Model retained Luma scanout in reserved RealView RAM, with no UART console')
p.add_argument('--keep-uart', action='store_true', help='Retain real PL011 console alongside synthetic RAM scanout')
p.add_argument('--framebuffer-io', action='store_true', help='Exclude synthetic scanout from FDT RAM to exercise the retained framebuffer I/O mapping path')
p.add_argument('--hal-console-only', action='store_true', help='Keep early PL011 output in the HAL without a runtime UART or RX IRQ')
p.add_argument('--restart', action='store_true')
p.add_argument('--gdb-port', type=int)
p.add_argument('--paused', action='store_true')
a = p.parse_args()
if a.keep_uart and not a.ram_framebuffer:
    p.error('--keep-uart requires --ram-framebuffer')
if a.framebuffer_io and not a.ram_framebuffer:
    p.error('--framebuffer-io requires --ram-framebuffer')
work = a.workdir.resolve()
work.mkdir(parents=True, exist_ok=True)
uart = (a.uart_log or work / 'uart.log').resolve()
uart.parent.mkdir(parents=True, exist_ok=True)
pidfile = work / 'qemu.pid'
if pidfile.exists():
    pid = int(pidfile.read_text())
    try:
        cmd = Path(f'/proc/{pid}/cmdline').read_bytes().split(b'\0')
    except FileNotFoundError:
        cmd = []
    if cmd and cmd[0]:
        if not a.restart:
            raise SystemExit(f'QEMU PID {pid} exists; use --restart for this owned instance')
        if not cmd[0].endswith(b'qemu-system-arm') or not any(f'file:{uart}'.encode() in arg or f'logfile={uart}'.encode() in arg for arg in cmd):
            raise SystemExit('Refusing to stop a process that does not own this UART log')
        os.kill(pid, signal.SIGTERM)
        for _ in range(30):
            time.sleep(.1)
            try:
                if not Path(f'/proc/{pid}/cmdline').read_bytes().strip(b'\0'):
                    break
            except FileNotFoundError:
                break
        else:
            raise SystemExit(f'QEMU PID {pid} did not terminate')

with a.elf.open('rb') as f:
    h = struct.unpack('<16sHHIIIIIHHHHHH', f.read(52))
    if h[0][:6] != b'\x7fELF\x01\x01' or h[1] != 2 or h[2] != 40:
        raise SystemExit('Expected a statically linked little-endian ARM ELF32 EXEC')
    loads = []
    for i in range(h[10]):
        f.seek(h[5] + i * h[9])
        ph = struct.unpack('<8I', f.read(32))
        if ph[0] == 1:
            loads.append(ph)
if len(loads) != 1:
    raise SystemExit('This ARM direct-boot transport expects one PT_LOAD segment')
seg = loads[0]
load, end = seg[3], seg[3] + seg[5]
if not (0x100000 <= load < end <= 0x08000000 and seg[2] <= h[4] < seg[2] + seg[5]):
    raise SystemExit('ELF does not fit the RealView EB RAM/load configuration')
entry = load + h[4] - seg[2]
subprocess.run(['dtc', '-I', 'dts', '-O', 'dtb', '-o', str(work / 'board.dtb'), str(root / f'os/StarryOS/configs/board/qemu-{a.board}-armv6k.dts')], check=True)
if a.hal_console_only:
    subprocess.run(['fdtput', '-t', 's', str(work / 'board.dtb'), '/chosen', 'bootargs', 'earlycon=pl011,mmio,0x10009000 init=/init'], check=True)
    # Explicit earlycon retains ownership. The runtime must not discover a UART,
    # so the original raw HAL exposes output but correctly refuses IRQ-backed RX.
    subprocess.run(['fdtput', '-t', 's', str(work / 'board.dtb'), '/uart@10009000', 'status', 'disabled'], check=True)
if a.ram_framebuffer:
    tree = str(work / 'board.dtb')
    def fdt_set(node, name, values, kind='x'):
        subprocess.run(['fdtput', '-p', '-t', kind, tree, node, name, *values], check=True)
    fdt_set('/reserved-memory', '#address-cells', ['1'])
    fdt_set('/reserved-memory', '#size-cells', ['1'])
    fdt_set('/reserved-memory', 'ranges', [])
    fdt_set('/reserved-memory/console@4f00000', 'reg', ['4f00000', '300000'])
    fdt_set('/framebuffer@4ff0000', 'compatible', ['nintendo,luma-firm-framebuffer'], 's')
    fdt_set('/framebuffer@4ff0000', 'reg', ['4ff0000', '20', '5000000', '100000'])
    if a.framebuffer_io:
        # QEMU still backs scanout with RAM, but the guest sees the same
        # non-RAM framebuffer resource contract as physical 3DS VRAM.
        fdt_set('/memory@0', 'reg', ['0', '5000000', '5100000', '2f00000'])
        fdt_set('/reserved-memory/console@4f00000', 'reg', ['4f00000', '100000'])
    fdt_set('/chosen', 'bootargs', ['init=/init'], 's')
    # Retain the framebuffer through the original early platform console.
    # With no stdout-path, runtime console selection can then configure ttyS0.
    subprocess.run(['fdtput', '-d', tree, '/chosen', 'stdout-path'], check=True)
    if not a.keep_uart:
        fdt_set('/uart@10009000', 'status', ['disabled'], 's')
    (work / 'mailbox.bin').write_bytes(struct.pack('<8I', 0x33445352, 0x5000000, 0x5000000, 0x5050000, 0x5000000, 0x5000000, 0x5050000, 0))
if a.manual_fbcon:
    subprocess.run(['fdtput', '-t', 's', str(work/'board.dtb'), '/chosen', 'bootargs',
                    'init=/init fbcon=manual'], check=True)
initrd_address = 0x06000000
if a.initrd:
    a.initrd = a.initrd.resolve()
    initrd_end = initrd_address + a.initrd.stat().st_size
    if not end <= initrd_address < initrd_end <= 0x08000000:
        raise SystemExit('Initramfs overlaps the kernel or exceeds RealView RAM')
    for name, value in [('linux,initrd-start', initrd_address), ('linux,initrd-end', initrd_end)]:
        subprocess.run(['fdtput', '-t', 'x', str(work / 'board.dtb'), '/chosen', name, f'{value:x}'], check=True)
subprocess.run(['arm-none-eabi-objcopy', '-O', 'binary', str(a.elf), str(work / 'starry.bin')], check=True)
subprocess.run(['arm-none-eabi-as', '--defsym', f'KERNEL_ENTRY={entry}', '--defsym', 'FDT_PADDR=0x10000', str(root / 'scripts/axbuild/support/arm-direct-boot.S'), '-o', str(work / 'handoff.o')], check=True)
subprocess.run(['arm-none-eabi-ld', '-Ttext=0x8000', '-e', '_start', str(work / 'handoff.o'), '-o', str(work / 'handoff.elf')], check=True)
if uart.exists() and uart.stat().st_size:
    i = 1
    while (work / f'previous-uart-{i}.log').exists():
        i += 1
    uart.rename(work / f'previous-uart-{i}.log')
args = ['qemu-system-arm', '-M', a.board, '-cpu', 'arm11mpcore', '-smp', '1', '-m', '128M', '-display', 'none', '-serial', f'file:{uart}', '-monitor', f'unix:{work}/monitor.sock,server=on,wait=off', '-audiodev', 'none,id=none', '-global', 'pl041.audiodev=none', '-nic', 'none', '-no-reboot', '-no-shutdown', '-device', f'loader,file={work}/starry.bin,addr={load:#x},force-raw=on', '-device', f'loader,file={work}/board.dtb,addr=0x10000,force-raw=on', '-device', f'loader,file={work}/handoff.elf,cpu-num=0']
if a.serial_socket:
    socket = a.serial_socket.resolve()
    if socket.exists():
        raise SystemExit(f'Serial socket already exists: {socket}')
    index = args.index('-serial')
    args[index:index+2] = ['-chardev', f'socket,id=terminal,path={socket},server=on,wait=off,logfile={uart}',
                           '-serial', 'chardev:terminal']
if a.ram_framebuffer:
    args += ['-device', f'loader,file={work}/mailbox.bin,addr=0x4ff0000,force-raw=on']
if a.initrd:
    args += ['-device', f'loader,file={a.initrd},addr={initrd_address:#x},force-raw=on']
if a.gdb_port:
    args += ['-gdb', f'tcp:127.0.0.1:{a.gdb_port}']
if a.paused:
    if not a.gdb_port:
        raise SystemExit('--paused requires --gdb-port')
    args += ['-S']
with (work / 'process.log').open('w') as out:
    child = subprocess.Popen(args, stdout=out, stderr=subprocess.STDOUT, start_new_session=True)
pidfile.write_text(str(child.pid))
time.sleep(.3)
if child.poll() is not None:
    raise SystemExit((work / 'process.log').read_text())
print(f'QEMU PID {child.pid}; physical entry {entry:#x}; UART {uart}')
