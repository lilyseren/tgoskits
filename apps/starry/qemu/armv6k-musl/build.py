#!/usr/bin/env python3
"""Build a normal static ARMv6K musl program and its original-kernel root archive."""
import argparse
from pathlib import Path
import subprocess

src = Path(__file__).resolve().parent
root = src.parents[3]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--sysroot', type=Path, required=True)
a = p.parse_args()
a.sysroot = a.sysroot.resolve()
out = root / 'target/user/armv6k-musl'
out.mkdir(parents=True, exist_ok=True)
lib = a.sysroot / 'lib'
libgcc = subprocess.check_output(['arm-none-eabi-gcc', '-print-libgcc-file-name'], text=True).strip()
subprocess.run(['clang', '--target=arm-linux-musleabi', '-march=armv6k', '-marm', '-mfloat-abi=soft',
    '-O2', '-fno-pie', '-nostdinc', '-isystem', str(a.sysroot / 'include'),
    '-c', str(src / 'init.c'), '-o', str(out / 'init.o')], check=True)
subprocess.run(['clang', '--target=arm-linux-musleabi', '-fuse-ld=lld', '-nostdlib', '-static',
    '-Wl,--image-base=0x10000', '-Wl,-z,max-page-size=4096', '-Wl,--build-id=none',
    str(lib/'crt1.o'), str(lib/'crti.o'), str(out/'init.o'), '-L'+str(lib),
    '-Wl,--start-group', '-lc', libgcc, '-Wl,--end-group', str(lib/'crtn.o'), '-o', str(out/'init')], check=True)
archive = bytearray()
def entry(name, mode, data, ino):
    name = name.encode() + b'\0'
    fields = [ino, mode, 0, 0, 1, 0, len(data), 0, 0, 0, 0, len(name), 0]
    archive.extend(b'070701' + b''.join(f'{v:08x}'.encode() for v in fields))
    archive.extend(name)
    archive.extend(b'\0' * (-len(archive) % 4))
    archive.extend(data)
    archive.extend(b'\0' * (-len(archive) % 4))
entry('init', 0o100755, (out/'init').read_bytes(), 1)
entry('bin', 0o40755, b'', 2)
entry('bin/hello', 0o100755, (out/'init').read_bytes(), 3)
entry('TRAILER!!!', 0, b'', 4)
archive.extend(b'\0' * (-len(archive) % 512))
(out/'initramfs.cpio').write_bytes(archive)
print(out/'initramfs.cpio')
