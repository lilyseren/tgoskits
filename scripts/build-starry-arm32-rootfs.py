#!/usr/bin/env python3
"""Build the source-owned StarryOS ARM32 rootfs with pinned Buildroot."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[1]
EXTERNAL = ROOT / 'apps/starry/rootfs/arm32'


def verify_rootfs_archive(path):
    """Check delivered contents, not just successful package-build stamps."""
    required = ['bin/bash', 'usr/bin/weston', 'usr/bin/weston-terminal',
                'usr/bin/starry-terminal', 'usr/bin/fastfetch', 'usr/bin/nano',
                'root/weston.sh', 'usr/lib/libweston-16/fbdev-backend.so']
    with tarfile.open(path, 'r:*') as archive:
        members = {item.name.removeprefix('./'): item for item in archive}
        for name in required:
            item = members.get(name)
            if item is None or not item.isfile() or (not name.endswith('.so') and not item.mode & 0o111):
                raise ValueError('Rootfs missing executable artifact: /' + name)
        bash = archive.extractfile(members['bin/bash']).read(52)
        if (len(bash) != 52 or bash[:7] != b'\x7fELF\x01\x01\x01'
                or int.from_bytes(bash[18:20], 'little') != 40
                or not int.from_bytes(bash[36:40], 'little') & 0x400):
            raise ValueError('Rootfs /bin/bash is not ARM ELF32 hard-float')
    print('Rootfs archive verified: Bash, desktop, terminal, backend and utilities')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--buildroot', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--configure', action='store_true', help='regenerate the saved defconfig')
    args = parser.parse_args()
    source = args.buildroot.resolve()
    output = args.output.resolve()
    if (output in [Path('/'), Path.home(), ROOT, EXTERNAL]
            or output.is_relative_to(source) or source.is_relative_to(output)
            or output.is_relative_to(EXTERNAL)):
        parser.error('Use a separate generated output directory')
    if output.exists() and not (output / '.config').is_file() and any(output.iterdir()):
        parser.error('Refusing to initialize an unrelated nonempty directory')
    makefile = (source / 'Makefile').read_text()
    if not re.search(r'^export BR2_VERSION := 2026[.]11$', makefile, re.M):
        parser.error('Expected Buildroot 2026.11')
    output.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    # WSL imports Windows PATH entries containing spaces; Buildroot rejects them.
    env['PATH'] = '/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin'
    command = ['make', '-C', str(source), 'O=' + str(output),
               'BR2_EXTERNAL=' + str(EXTERNAL)]
    if args.configure or not (output / '.config').exists():
        subprocess.run(command + ['starry_arm11_glibc_defconfig'], env=env, check=True)
    config = (output / '.config').read_text()
    for required in ['BR2_arm11mpcore=y', 'BR2_ARM_EABIHF=y', 'BR2_ARM_FPU_VFPV2=y',
                     'BR2_TOOLCHAIN_BUILDROOT_GLIBC=y', 'BR2_INIT_NONE=y',
                     'BR2_PACKAGE_BUSYBOX_SHOW_OTHERS=y', 'BR2_PACKAGE_BASH=y',
                     'BR2_SYSTEM_BIN_SH_BASH=y',
                     'BR2_PACKAGE_STARRY_TERMINAL=y', 'BR2_PACKAGE_STARRY_FASTFETCH=y',
                     'BR2_PACKAGE_WESTON=y']:
        if required + '\n' not in config:
            parser.error('Output configuration is missing ' + required)
    for forbidden in ['BR2_LINUX_KERNEL=y', 'BR2_TARGET_UBOOT=y']:
        if forbidden + '\n' in config:
            parser.error('Userspace-only configuration must not enable ' + forbidden)
    subprocess.run(command, env=env, check=True)
    images = output / 'images'
    images.mkdir(exist_ok=True)
    verify_rootfs_archive(images / 'rootfs.tar')
    package_info = subprocess.check_output(
        command + ['--no-print-directory', '-s', 'show-info'], env=env, text=True)
    package_info = json.loads(package_info)
    (images / 'starry-package-info.json').write_text(
        json.dumps(package_info, indent=2) + chr(10))
    manifest = {'buildroot': '2026.11', 'cpu': 'ARM11 MPCore',
                'float_abi': 'hard', 'fpu': 'VFPv2',
                'source_owned_rootfs': True, 'hardware_confirmed': False,
                'files': {}}
    for name in ['rootfs.ext4', 'rootfs.ext2', 'rootfs.tar']:
        path = images / name
        if path.is_file():
            digest = hashlib.sha256()
            with path.open('rb') as stream:
                for block in iter(lambda: stream.read(1024 * 1024), b''):
                    digest.update(block)
            manifest['files'][name] = {'bytes': path.stat().st_size,
                                       'sha256': digest.hexdigest()}
    (images / 'starry-rootfs-manifest.json').write_text(json.dumps(manifest, indent=2) + chr(10))
    print('Built rootfs images: ' + str(images))
    print('Build success is not StarryOS ABI or physical-device validation.')


if __name__ == '__main__':
    main()
