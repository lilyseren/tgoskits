#!/usr/bin/env python3
"""Build a freestanding ELF32 /init and its standard newc initramfs."""
import argparse
from pathlib import Path
import subprocess

src = Path(__file__).resolve().parent
root = src.parents[3]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--fb0-check', action='store_true')
args = parser.parse_args()
out = root / ('target/user/armv6k-fb0-init' if args.fb0_check else 'target/user/armv6k-init')
out.mkdir(parents=True, exist_ok=True)
subprocess.run(['arm-none-eabi-as', *(['--defsym', 'CHECK_FB0=1'] if args.fb0_check else []), str(src / 'init.S'), '-o', str(out / 'init.o')], check=True)
subprocess.run(['arm-none-eabi-ld', '-T', str(src / 'link.ld'), str(out / 'init.o'), '-o', str(out / 'init')], check=True)
archive = bytearray()
def entry(name, mode, data, ino):
    name = name.encode() + b'\0'
    fields = [ino, mode, 0, 0, 1, 0, len(data), 0, 0, 0, 0, len(name), 0]
    archive.extend(b'070701' + b''.join(f'{v:08x}'.encode() for v in fields))
    archive.extend(name)
    archive.extend(b'\0' * (-len(archive) % 4))
    archive.extend(data)
    archive.extend(b'\0' * (-len(archive) % 4))
entry('init', 0o100755, (out / 'init').read_bytes(), 1)
entry('TRAILER!!!', 0, b'', 2)
archive.extend(b'\0' * (-len(archive) % 512))
(out / 'initramfs.cpio').write_bytes(archive)
print(out / 'initramfs.cpio')
