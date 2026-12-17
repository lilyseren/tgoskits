#!/usr/bin/env python3
"""Relink an existing ARMv6K BusyBox build against the matching shared musl."""
import argparse
from pathlib import Path
import shlex
import subprocess

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--busybox-build', type=Path, required=True)
p.add_argument('--sysroot', type=Path, required=True)
p.add_argument('--shared-libc', type=Path, required=True)
p.add_argument('--output', type=Path, required=True)
a = p.parse_args()
build = a.busybox_build.resolve()
sysroot = a.sysroot.resolve()
libc = a.shared_libc.resolve()
output = a.output.resolve()
if libc.name != 'libc.so':
    p.error('--shared-libc must name libc.so, which becomes the runtime dependency')
# Read the normal BusyBox link inputs without executing its recorded command.
metadata = (build / '.busybox_unstripped.cmd').read_text()
args = shlex.split(metadata.split(':=', 1)[1].split(' && ', 1)[0])
if len(args) != 9 or Path(args[0]).name != 'trylink' or args[1] != 'busybox_unstripped':
    raise ValueError('unsupported BusyBox generated link metadata')
inputs = []
for name in shlex.split(args[5]) + shlex.split(args[6]):
    path = (build / name).resolve()
    if not path.is_relative_to(build) or not path.is_file() or path.suffix not in ['.o', '.a']:
        raise ValueError('invalid BusyBox object/archive: ' + name)
    inputs.append(str(path))
libgcc = subprocess.check_output(['arm-none-eabi-gcc', '-print-libgcc-file-name'], text=True).strip()
output.parent.mkdir(parents=True, exist_ok=True)
lib = sysroot / 'lib'
subprocess.run([
    'clang', '--target=arm-linux-musleabi', '-march=armv6k', '-marm', '-mfloat-abi=soft',
    '-fuse-ld=lld', '-nostdlib', '-no-pie', '-Wl,--gc-sections',
    '-Wl,--image-base=0x10000', '-Wl,-z,max-page-size=4096', '-Wl,--build-id=none',
    '-Wl,--dynamic-linker,/lib/ld-musl-arm.so.1',
    str(lib / 'crt1.o'), str(lib / 'crti.o'), '-Wl,--start-group',
    *inputs, '-L' + str(libc.parent), '-lc', libgcc, '-Wl,--end-group',
    str(lib / 'crtn.o'), '-o', str(output),
], check=True)
subprocess.run(['llvm-strip', str(output)], check=True)
print(output)
