#!/usr/bin/env python3
"""Package an original xtask-built Starry ARM32 ELF as a Luma FIRM v2 payload.

No diagnostic kernel is involved. This tool only transports the original kernel,
board FDT, optional initramfs and framebuffer mailbox to their reserved addresses.
"""
import argparse
import hashlib
import json
import re
from pathlib import Path
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[1]
ARM9 = 0x08080000
KERNEL = 0x21000000
SHIM = 0x23E00000
FDT = SHIM + 0x1000
INITRD = SHIM + 0x10000
MAILBOX = 0x23EF0000
RESERVED_END = 0x23F00000
STAGING = 0x20001000


def digest(data):
    return hashlib.sha256(data).hexdigest()


def checked_elf(path):
    data = path.read_bytes()
    if len(data) < 52:
        raise ValueError('truncated ELF header')
    header = struct.unpack_from('<16sHHIIIIIHHHHHH', data)
    if header[0][:6] != b'\x7fELF\x01\x01' or header[1:3] != (2, 40):
        raise ValueError('expected a static little-endian ARM ELF32 EXEC')
    if header[9] != 32 or header[5] + header[9] * header[10] > len(data):
        raise ValueError('invalid ELF program-header table')
    loads = [struct.unpack_from('<8I', data, header[5] + i * 32)
             for i in range(header[10])]
    loads = [segment for segment in loads if segment[0] == 1]
    if len(loads) != 1:
        raise ValueError('direct-boot kernel must contain exactly one PT_LOAD')
    _, offset, vaddr, paddr, filesz, memsz, flags, align = loads[0]
    if (paddr != KERNEL or vaddr != 0xC0000000 or not 0 < filesz <= memsz
            or paddr + memsz >= SHIM or offset + filesz > len(data)
            or not flags & 1 or not vaddr <= header[4] < vaddr + filesz
            or header[4] & 3):
        raise ValueError('ELF entry, segment or BSS does not fit Old 3DS layout')
    return data[offset:offset + filesz], paddr + header[4] - vaddr, memsz


def assemble(work, name, address, definitions=()):
    obj, elf, binary = (work / f'{name}.{ext}' for ext in ('o', 'elf', 'bin'))
    command = ['arm-none-eabi-as']
    for definition in definitions:
        command += ['--defsym', definition]
    command += [str(ROOT / 'scripts/axbuild/support' / f'{name}.S'), '-o', str(obj)]
    subprocess.run(command, check=True)
    subprocess.run(['arm-none-eabi-ld', f'-Ttext={address:#x}', '-e', '_start',
                    str(obj), '-o', str(elf)], check=True)
    subprocess.run(['arm-none-eabi-objcopy', '-O', 'binary', str(elf), str(binary)], check=True)
    return binary.read_bytes()


def assemble_monitor(work):
    support = ROOT / 'scripts/axbuild/support'
    obj, elf, binary = (work / f'old3ds-arm9.{ext}' for ext in ('o', 'elf', 'bin'))
    monitor = work / 'old3ds-arm9-monitor.o'
    subprocess.run(['arm-none-eabi-gcc', '-Os', '-mcpu=arm946e-s', '-marm',
                    '-mfloat-abi=soft', '-ffreestanding', '-fno-builtin',
                    '-fno-stack-protector', '-fno-unwind-tables',
                    '-fno-asynchronous-unwind-tables', '-Wall', '-Wextra', '-Werror',
                    '-c', str(support / 'old3ds-arm9-monitor.c'), '-o', str(monitor)], check=True)
    subprocess.run(['arm-none-eabi-as', '--defsym', 'BOOT_MONITOR=1',
                    str(support / 'old3ds-arm9.S'), '-o', str(obj)], check=True)
    subprocess.run(['arm-none-eabi-ld', '-T', str(support / 'old3ds-arm9-monitor.ld'),
                    str(obj), str(monitor), '-o', str(elf)], check=True)
    subprocess.run(['arm-none-eabi-objcopy', '-O', 'binary', str(elf), str(binary)], check=True)
    return binary.read_bytes()


def monitor_resource(dtb):
    # Device memory must never overlap an active cached RAM alias. Reject other
    # board layouts rather than changing the architecture mapper's contract.
    def get(node, prop):
        return subprocess.check_output(['fdtget', '-t', 'x', str(dtb), node, prop], text=True).strip()
    if get('/memory@20000000', 'reg') != '20000000 8000000':
        raise ValueError('monitor requires the exact Old 3DS RAM layout')
    cpus = subprocess.check_output(['fdtget', '-l', str(dtb), '/cpus'], text=True).split()
    if cpus != ['cpu@0'] or get('/cpus/cpu@0', 'reg') != '0':
        raise ValueError('monitor requires the single-CPU Old 3DS handoff')
    for prop in ('#address-cells', '#size-cells'):
        if get('/', prop) != '1':
            raise ValueError('monitor requires one-cell root resources')
    # Reserved is not overwritable by Mmio in the original memory-map owner.
    # Keep every transport RAM byte reserved, with the Device page as a hole.
    source = subprocess.check_output(['dtc', '-I', 'dtb', '-O', 'dts', str(dtb)], text=True)
    source, count = re.subn(
        r'/memreserve/\s+0x0000000023e00000\s+0x0000000000100000;',
        '/memreserve/ 0x23e00000 0x000f1000;\n/memreserve/ 0x23ef2000 0x0000e000;', source)
    if count != 1:
        raise ValueError('monitor requires the original transport reservation')
    reserved = dtb.with_name('old3ds-monitor-reservations.dts')
    reserved.write_text(source)
    subprocess.run(['dtc', '-I', 'dts', '-O', 'dtb', '-o', str(dtb), str(reserved)], check=True)
    subprocess.run(['fdtput', '-t', 'x', str(dtb), '/memory@20000000', 'reg',
                    '20000000', '3ef1000', '23ef2000', '410e000'], check=True)
    node = '/boot-monitor@23ef1000'
    subprocess.run(['fdtput', '-c', str(dtb), node], check=True)
    subprocess.run(['fdtput', '-t', 's', str(dtb), node, 'compatible',
                    'nintendo,3ds-boot-monitor-v1'], check=True)
    subprocess.run(['fdtput', '-t', 'x', str(dtb), node, 'reg', '23ef1000', '1000'], check=True)
    assert get('/memory@20000000', 'reg') == '20000000 3ef1000 23ef2000 410e000'


def verify_firm(data, kernel_memory_size):
    if data[:4] != b'FIRM' or len(data) % 512:
        raise ValueError('invalid FIRM framing')
    ranges = []
    sections = []
    expected_offset = 512
    for index in range(4):
        offset, address, size, method, sha = struct.unpack_from('<IIII32s', data, 0x40 + index * 48)
        if (not size or offset != expected_offset or offset % 512 or size % 512
                or address % 4 or method != 2 or offset + size > len(data)):
            raise ValueError(f'invalid section {index}')
        if hashlib.sha256(data[offset:offset + size]).digest() != sha:
            raise ValueError(f'section {index} digest mismatch')
        memory_size = max(size, kernel_memory_size) if address == KERNEL else size
        end = address + memory_size
        valid = ((ARM9 <= address < end <= 0x08100000) or
                 (KERNEL <= address < end < SHIM) or
                 (SHIM <= address < end <= MAILBOX) or
                 (MAILBOX == address and end <= RESERVED_END))
        if not valid or any(address < right and left < end for left, right in ranges):
            raise ValueError(f'section {index} overlaps or leaves reserved memory')
        # Luma checkFirm uses inclusive comparisons for staging overlap.
        if address <= STAGING + len(data) and STAGING <= end:
            raise ValueError(f'section {index} overlaps the Luma staging buffer')
        ranges.append((address, end))
        sections.append(dict(address=f'{address:#x}', file_size=size,
                             memory_size=memory_size, sha256=sha.hex()))
        expected_offset += size
    if expected_offset != len(data) or STAGING + len(data) >= KERNEL:
        raise ValueError('FIRM size exceeds staging capacity before the kernel')
    for entry in struct.unpack_from('<II', data, 8):
        if not any(left <= entry < right for left, right in ranges):
            raise ValueError('FIRM entry lies outside loaded sections')
    return sections


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--elf', type=Path, default=ROOT / 'target/armv6k-none-eabi/release/starryos')
    parser.add_argument('--initrd', type=Path)
    parser.add_argument('--dts', type=Path, default=ROOT / 'os/StarryOS/configs/board/old3ds-armv6k.dts')
    parser.add_argument('--output', type=Path, default=ROOT / 'target/old3ds/StarryOS-old3ds.firm')
    parser.add_argument('--boot-monitor', action='store_true',
                        help='opt-in ARM9 independent hang snapshot, no SD writes')
    args = parser.parse_args()
    args.output = args.output.resolve()
    work = args.output.parent
    work.mkdir(parents=True, exist_ok=True)
    kernel, entry, memsz = checked_elf(args.elf)
    arm9 = assemble_monitor(work) if args.boot_monitor else assemble(work, 'old3ds-arm9', ARM9)
    arm11 = assemble(work, 'old3ds-arm11', SHIM,
                     [f'KERNEL_ENTRY={entry}', f'FDT_PADDR={FDT}'])
    dtb = work / 'old3ds.dtb'
    subprocess.run(['dtc', '-I', 'dts', '-O', 'dtb', '-o', str(dtb),
                    str(args.dts)], check=True)
    if args.boot_monitor:
        monitor_resource(dtb)
    initrd = args.initrd.read_bytes() if args.initrd else b''
    initrd_address = INITRD
    inline_initrd = bool(initrd)
    if args.initrd:
        if not initrd:
            raise ValueError('initramfs is empty')
        if INITRD + len(initrd) >= MAILBOX:
            # Large userlands follow the kernel BSS in the same FIRM section.
            # Never place archive bytes inside BSS, which the original head clears.
            initrd_address = (KERNEL + memsz + 4095) & ~4095
            if initrd_address + len(initrd) >= SHIM:
                raise ValueError('initramfs overlaps the ARM11 transport')
            kernel += bytes(initrd_address - KERNEL - len(kernel)) + initrd
            inline_initrd = False
        for name, value in [('linux,initrd-start', initrd_address), ('linux,initrd-end', initrd_address + len(initrd))]:
            subprocess.run(['fdtput', '-t', 'x', str(dtb), '/chosen', name, f'{value:x}'], check=True)
    tree = dtb.read_bytes()
    if len(arm11) > FDT - SHIM or len(tree) > INITRD - FDT:
        raise ValueError('ARM11 shim or FDT exceeds its reservation')
    transport = bytearray((INITRD - SHIM + len(initrd)) if inline_initrd else (FDT - SHIM + len(tree)))
    transport[:len(arm11)] = arm11
    transport[FDT - SHIM:FDT - SHIM + len(tree)] = tree
    if inline_initrd:
        transport[INITRD - SHIM:] = initrd
    header = bytearray(512)
    struct.pack_into('<4sIII', header, 0, b'FIRM', 0, SHIM, ARM9)
    header[0x10] = 1  # Luma screen initialization and FIRM v2 framebuffer argv.
    payload = bytearray()
    for index, (address, content) in enumerate([(ARM9, arm9), (KERNEL, kernel),
                                                (SHIM, transport), (MAILBOX, bytes(8192 if args.boot_monitor else 512))]):
        content = content + bytes(-len(content) % 512)
        struct.pack_into('<IIII32s', header, 0x40 + index * 48, 512 + len(payload),
                         address, len(content), 2, hashlib.sha256(content).digest())
        payload.extend(content)
    firm = header + payload
    sections = verify_firm(firm, memsz)
    args.output.write_bytes(firm)
    manifest = dict(sha256=digest(firm), bytes=len(firm), kernel_entry=f'{entry:#x}',
                    kernel_elf_sha256=digest(args.elf.read_bytes()),
                    initramfs_sha256=digest(initrd) if initrd else None,
                    initramfs_paddr=f'{initrd_address:#x}' if initrd else None,
                    sections=sections, boot_monitor=args.boot_monitor, hardware_confirmed=False)
    args.output.with_suffix('.json').write_text(json.dumps(manifest, indent=2) + '\n')
    print(f'{args.output}: {len(firm)} bytes; SHA-256 {manifest["sha256"]}')


if __name__ == '__main__':
    main()
