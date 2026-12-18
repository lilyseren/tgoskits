#!/usr/bin/env python3
"""Build the source-owned StarryOS ARM32 rootfs with pinned Buildroot."""
import argparse
import os
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
EXTERNAL = ROOT / 'apps/starry/rootfs/arm32'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--buildroot', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--configure', action='store_true', help='regenerate the saved defconfig')
    args = parser.parse_args()
    source = args.buildroot.resolve()
    output = args.output.resolve()
    if output == source or output == ROOT or output.is_relative_to(EXTERNAL):
        parser.error('Use a separate generated output directory')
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
                     'BR2_PACKAGE_STARRY_TERMINAL=y', 'BR2_PACKAGE_STARRY_FASTFETCH=y',
                     'BR2_PACKAGE_WESTON=y']:
        if required + '\n' not in config:
            parser.error('Output configuration is missing ' + required)
    for forbidden in ['BR2_LINUX_KERNEL=y', 'BR2_TARGET_UBOOT=y']:
        if forbidden + '\n' in config:
            parser.error('Userspace-only configuration must not enable ' + forbidden)
    subprocess.run(command, env=env, check=True)
    print('Built rootfs images: ' + str(output / 'images'))
    print('Build success is not StarryOS ABI or physical-device validation.')


if __name__ == '__main__':
    main()
