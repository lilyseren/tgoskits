#!/usr/bin/env python3
"""Prepare a new ext4 candidate from xerpi's pinned 3DS Linux release.

This imports user-space files only. It never boots Linux or replaces StarryOS.
"""
import argparse
import hashlib
import io
from pathlib import Path, PurePosixPath
import posixpath
import stat
import subprocess
import tempfile
import zipfile
import zlib

RELEASE_SHA256 = 'a87dd9e15392c49156171b9d488bf088c0ae27b181e151fff53817376091343b'
ROOT = Path(__file__).resolve().parents[1]
LIMIT = 128 * 1024 * 1024


def gzip_payloads(data):
    start = 0
    while (offset := data.find(b'\x1f\x8b\x08', start)) >= 0:
        start = offset + 1
        try:
            decoder = zlib.decompressobj(31)
            payload = decoder.decompress(data[offset:], LIMIT)
            if decoder.eof:
                yield payload
        except zlib.error:
            continue


def records(data):
    offset = 0
    result = {}
    hardlinks = {}
    while offset + 110 <= len(data):
        header = data[offset:offset + 110]
        if header[:6] != b'070701':
            raise ValueError('Expected newc rootfs')
        fields = [int(header[6 + 8*i:14 + 8*i], 16) for i in range(13)]
        mode, size, length = fields[1], fields[6], fields[11]
        offset += 110
        if not length or offset + length > len(data):
            raise ValueError('Invalid archive name')
        raw = data[offset:offset + length]
        if raw[-1] != 0 or b'\0' in raw[:-1]:
            raise ValueError('Invalid archive name terminator')
        name = raw[:-1].decode()
        offset = (offset + length + 3) & ~3
        if offset + size > len(data):
            raise ValueError('Truncated archive data')
        content = data[offset:offset + size]
        offset = (offset + size + 3) & ~3
        if name == 'TRAILER!!!':
            break
        path = PurePosixPath(name)
        if path.is_absolute() or '..' in path.parts:
            raise ValueError('Archive path escapes root')
        name = str(path)
        if name == '.':
            continue
        if name in result:
            raise ValueError('Duplicate archive name: ' + name)
        key = (fields[7], fields[8], fields[0])
        if stat.S_ISREG(mode) and fields[4] > 1 and content:
            hardlinks[key] = content
        if stat.S_ISLNK(mode):
            # Preserve virtual-root meaning, without host-absolute links in staging.
            target = content.decode()
            virtual = posixpath.normpath(posixpath.join('/' + str(path.parent), target))
            content = posixpath.relpath(virtual, '/' + str(path.parent)).encode()
        elif not (stat.S_ISREG(mode) or stat.S_ISDIR(mode)):
            # /dev is supplied by StarryOS's existing bind mount.
            if name != 'dev/console' or not stat.S_ISCHR(mode):
                raise ValueError('Unsupported special node: ' + name)
            continue
        result[name] = (mode, content, key if stat.S_ISREG(mode) and fields[4] > 1 else None)
    else:
        raise ValueError('Archive trailer missing')
    return {name: (mode, hardlinks.get(key, content)) for name, (mode, content, key) in result.items()}


def archive(entries):
    output = bytearray()
    for inode, (name, (mode, content)) in enumerate(
            [*entries.items(), ('TRAILER!!!', (0, b''))], 1):
        encoded = name.encode() + b'\0'
        fields = [inode, mode, 0, 0, 1, 0, len(content), 0, 0, 0, 0, len(encoded), 0]
        output += b'070701' + b''.join(f'{v:08x}'.encode() for v in fields) + encoded
        output += bytes(-len(output) % 4)
        output += content
        output += bytes(-len(output) % 4)
    output += bytes(-len(output) % 512)
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--linux-zip', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if args.output.exists() or args.output.is_symlink() or args.output.suffix != '.img':
        parser.error('Output must be a new .img file')
    package = args.linux_zip.read_bytes()
    if hashlib.sha256(package).hexdigest() != RELEASE_SHA256:
        parser.error('Expected the pinned xerpi linux-3ds-5.10.0+ release')
    with zipfile.ZipFile(io.BytesIO(package)) as bundle:
        image = bundle.read('linux-3ds-5.10.0+/linux/zImage')
    rootfs = None
    for kernel in gzip_payloads(image):
        for payload in gzip_payloads(kernel):
            if payload.startswith(b'070701'):
                if rootfs is not None:
                    raise ValueError('Ambiguous embedded rootfs')
                rootfs = payload
    if rootfs is None:
        raise ValueError('Embedded newc rootfs not found')
    entries = records(rootfs)
    if 'usr/lib/libweston-9/fbdev-backend.so' not in entries:
        raise ValueError('Expected Weston 9 fbdev backend')
    provenance = (
        'Experimental user-space import; not verified to run under StarryOS.\n'
        'Source release: https://github.com/xerpi/linux_3ds/releases/tag/5.10.0%2B\n'
        'Release ZIP SHA-256: ' + RELEASE_SHA256 + '\n'
        'Build recipe: https://gist.github.com/xerpi/3c720d345820691a2985502fcd80268f\n'
        'Buildroot config: https://gist.github.com/xerpi/2cf375bd7d06ae1b2974\n'
        'Keep the complete glibc hard-float library set; do not mix musl shared libraries.\n'
        'Device nodes come from StarryOS /dev; Linux /sbin/init is not launched.\n'
        'Absolute symlinks are made root-relative; regular hardlinks are expanded.\n'
    ).encode()
    entries.setdefault('usr/share/doc', (0o40755, b''))
    entries['usr/share/doc/starryos'] = (0o40755, b'')
    entries['usr/share/doc/starryos/source.txt'] = (0o100644, provenance)
    entries['root/weston.sh'] = (0o100755, b'#!/bin/sh\nset -eu\n'
        b'if [ ! -c /dev/tty1 ]; then\n'
        b'    echo "Weston requires an original kernel VT; /dev/tty1 is unavailable." >&2\n'
        b'    exit 1\nfi\n'
        b'export XDG_RUNTIME_DIR=/tmp/weston-runtime\n'
        b'mkdir -p "$XDG_RUNTIME_DIR"\nchmod 700 "$XDG_RUNTIME_DIR"\n'
        b'exec /usr/bin/weston --backend=fbdev-backend.so --tty=1 --config=/weston.ini "$@"\n')
    with tempfile.TemporaryDirectory(prefix='old3ds-weston-') as temporary:
        cpio = Path(temporary) / 'rootfs.cpio'
        cpio.write_bytes(archive(entries))
        subprocess.run(['python3', str(ROOT / 'scripts/create-old3ds-rootfs.py'),
                        '--initramfs', str(cpio), '--output', str(args.output)], check=True)
    print('Imported Weston/glibc candidate only; VT, input and execution require board validation.')
    print('SHA-256 ' + hashlib.sha256(args.output.read_bytes()).hexdigest())


if __name__ == '__main__':
    main()
