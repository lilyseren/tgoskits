#!/usr/bin/env python3
"""Create a new ext4 image from our newc initramfs; never access a real disk."""
import argparse
import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import tempfile


def unpack(archive, destination):
    offset = 0
    links = []
    names = []
    while offset + 110 <= len(archive):
        header = archive[offset:offset + 110]
        if header[:6] != b'070701':
            raise ValueError('Expected a newc archive')
        fields = [int(header[6 + 8*i:14 + 8*i], 16) for i in range(13)]
        mode, size, name_size = fields[1], fields[6], fields[11]
        offset += 110
        if not name_size or offset + name_size > len(archive):
            raise ValueError('Invalid archive name length')
        raw = archive[offset:offset + name_size]
        if raw[-1] != 0:
            raise ValueError('Archive name has no terminator')
        name = raw[:-1].decode('utf-8')
        offset = (offset + name_size + 3) & ~3
        if offset + size > len(archive):
            raise ValueError('Truncated archive data')
        data = archive[offset:offset + size]
        offset = (offset + size + 3) & ~3
        if name == 'TRAILER!!!':
            break
        relative = PurePosixPath(name)
        if relative.is_absolute() or '..' in relative.parts or not re.fullmatch(r'[A-Za-z0-9_./+,\[\]-]+', name):
            raise ValueError('Unsupported archive path: ' + name)
        path = destination / name
        if not path.resolve().is_relative_to(destination.resolve()):
            raise ValueError('Archive path leaves staging directory')
        path.parent.mkdir(parents=True, exist_ok=True)
        kind = stat.S_IFMT(mode)
        if kind == stat.S_IFDIR:
            path.mkdir(exist_ok=True)
            path.chmod(stat.S_IMODE(mode))
        elif kind == stat.S_IFREG:
            with path.open('xb') as stream:
                stream.write(data)
            path.chmod(stat.S_IMODE(mode))
        elif kind == stat.S_IFLNK:
            target = data.decode('utf-8')
            if not (path.parent / target).resolve().is_relative_to(destination.resolve()):
                raise ValueError('Symlink leaves staging directory')
            links.append((path, target))
        else:
            raise ValueError('Unsupported archive node type')
        names.append(name)
    else:
        raise ValueError('Archive trailer missing')
    # Delay links so no extraction can traverse one of them.
    for path, target in links:
        path.symlink_to(target)
    for name in ['dev', 'proc', 'sys', 'tmp', 'sdcard', 'mnt', 'mnt/rootfs']:
        (destination / name).mkdir(parents=True, exist_ok=True)
        names.append(name)
    (destination / 'tmp').chmod(0o1777)
    return names


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--initramfs', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--size-mib', type=int, default=256)
    args = parser.parse_args()
    if args.output.suffix != '.img' or not 64 <= args.size_mib <= 4096:
        parser.error('Use a new .img file and a size of 64..4096 MiB')
    if args.output.exists() or args.output.is_symlink():
        parser.error('Refusing to overwrite an existing output')
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='old3ds-rootfs-') as temporary:
        staging = Path(temporary) / 'root'
        staging.mkdir()
        names = unpack(args.initramfs.read_bytes(), staging)
        # Exclusive creation prevents accidentally formatting an existing file/device.
        with args.output.open('xb') as stream:
            stream.truncate(args.size_mib * 1024 * 1024)
        subprocess.run(['mkfs.ext4', '-q', '-F', '-O', '^metadata_csum', '-E',
                        'root_owner=0:0', '-m', '0', '-L', 'starry-arm32',
                        '-d', str(staging), str(args.output)], check=True)
        commands = Path(temporary) / 'owners.debugfs'
        commands.write_text(''.join('set_inode_field /' + name + ' uid 0\n' +
                                   'set_inode_field /' + name + ' gid 0\n'
                                   for name in names))
        with (Path(temporary) / 'debugfs.log').open('w') as log:
            subprocess.run(['debugfs', '-w', '-f', str(commands), str(args.output)],
                           stdout=log, stderr=log, check=True)
            if 'not found' in (Path(temporary) / 'debugfs.log').read_text():
                raise RuntimeError('Image inode ownership update failed')
        subprocess.run(['e2fsck', '-f', '-n', str(args.output)], check=True)
    print(str(args.output) + ': ' + str(os.path.getsize(args.output)) + ' bytes')


if __name__ == '__main__':
    main()
