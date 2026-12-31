#!/usr/bin/env python3
"""Build ARMv6K musl applications and an original-kernel initramfs."""
import argparse
import hashlib
from pathlib import Path
import re
import shlex
import subprocess

src = Path(__file__).resolve().parent
root = src.parents[3]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--sysroot', type=Path, required=True)
p.add_argument('--busybox', type=Path)
p.add_argument('--bash', type=Path)
p.add_argument('--interactive', action='store_true')
p.add_argument('--sd-rootfs', choices=['off', 'ro', 'rw'], default='off',
               help='enter the SD image after terminal startup; keep bootstrap shell on failure')
p.add_argument('--nano', type=Path)
p.add_argument('--neofetch', type=Path)
p.add_argument('--terminfo', type=Path)
p.add_argument('--shared-libc', type=Path)
p.add_argument('--musl-license', type=Path)
p.add_argument('--dynamic-busybox', type=Path)
source = p.add_mutually_exclusive_group()
source.add_argument('--sd-rootfs-image', default='/sdcard/starryos/rootfs.img')
source.add_argument('--sd-rootfs-partition', help='direct ext4 source, e.g. /dev/mmcblk0p2')
p.add_argument('--weston-fbdev', type=Path, help='bundle ARM fbdev module for automatic SD launch')
p.add_argument('--sd-readcheck', action='store_true',
               help='read-only SD diagnostic instead of entering the partition shell')
p.add_argument('--python-archive', type=Path, help='pin an optional FAT CPython archive for manual desktop shells')
p.add_argument('--manual-desktop', action='store_true', help='interactive partition shell with managed Weston and power commands')
p.add_argument('--weston-sd-log', action='store_true',
               help='launch Weston once from p2 and export RAM logs to FAT p1 after exit')
p.add_argument('--output-dir', type=Path, default=root / 'target/user/armv6k-musl')
p.add_argument('--touch-calibration', type=Path, help='embed four validated ADC coordinates for this device')
a = p.parse_args()
if a.python_archive and not a.manual_desktop:
    p.error('--python-archive requires --manual-desktop')
if a.touch_calibration and not a.interactive:
    p.error('--touch-calibration requires --interactive')
calibration_data = None
if a.touch_calibration:
    try:
        tokens = a.touch_calibration.read_text(encoding='ascii').split()
        if len(tokens) != 4 or any(not re.fullmatch(r'[0-9]{1,4}', value) for value in tokens):
            raise ValueError('expected four decimal ADC coordinates')
        values = list(map(int, tokens))
        if any(value > 4095 for value in values) or abs(values[2]-values[0]) <= 256 or abs(values[3]-values[1]) <= 256:
            raise ValueError('coordinates must be 0..4095 with both spans greater than 256')
        calibration_data = (' '.join(map(str, values)) + '\n').encode('ascii')
    except (OSError, UnicodeError, ValueError) as error:
        p.error('invalid touch calibration: ' + str(error))
if not re.fullmatch(r'/sdcard/[A-Za-z0-9_./-]+[.]img', a.sd_rootfs_image) or '..' in Path(a.sd_rootfs_image).parts:
    p.error('--sd-rootfs-image must name an image below /sdcard')
if a.weston_fbdev:
    module = a.weston_fbdev.read_bytes()
    if not (a.weston_sd_log or a.manual_desktop) or module[:6] != b'\x7fELF\x01\x01' or module[16:20] != b'\x03\x00\x28\x00':
        p.error('--weston-fbdev requires a desktop mode and a little-endian ARM ELF shared object')
if a.sd_readcheck and (a.sd_rootfs != 'ro' or a.sd_rootfs_partition != '/dev/mmcblk0p2'
                       or a.weston_sd_log or a.weston_fbdev or a.manual_desktop):
    p.error('--sd-readcheck requires only the read-only MMC partition 2')
if a.manual_desktop and (a.weston_sd_log or not a.weston_fbdev or a.sd_rootfs != 'rw' or
                         a.sd_rootfs_partition != '/dev/mmcblk0p2'):
    p.error('manual desktop needs the module, rw partition 2 and no automatic launch')
if a.weston_sd_log and a.sd_rootfs_partition != '/dev/mmcblk0p2':
    p.error('--weston-sd-log requires --sd-rootfs-partition /dev/mmcblk0p2')
if a.sd_rootfs_partition is not None:
    if a.sd_rootfs not in ('ro', 'rw') or not re.fullmatch(r'/dev/mmcblk[0-9]+p[1-9][0-9]*', a.sd_rootfs_partition):
        p.error('--sd-rootfs-partition requires --sd-rootfs ro/rw and an MMC partition device')
if a.sd_rootfs != 'off' and not a.interactive:
    p.error('--sd-rootfs requires interactive mode')
if bool(a.busybox) != bool(a.bash):
    p.error("--busybox and --bash must be supplied together")
if a.interactive and not all([a.busybox, a.nano, a.neofetch, a.terminfo]):
    p.error("interactive mode requires BusyBox, Bash, Nano, Neofetch and terminfo")
if any([a.shared_libc, a.musl_license, a.dynamic_busybox]):
    if not all([a.interactive, a.shared_libc, a.musl_license, a.dynamic_busybox]):
        p.error('dynamic BusyBox requires interactive mode, shared libc and its license')
    for image in [a.shared_libc, a.dynamic_busybox]:
        header = image.read_bytes()[:52]
        if (len(header) != 52 or header[:7] != b'\x7fELF\x01\x01\x01'
                or int.from_bytes(header[18:20], 'little') != 40
                or int.from_bytes(header[36:40], 'little') & 0x400):
            raise ValueError('expected an ARM ELF32 little-endian soft-float image: ' + str(image))
a.sysroot = a.sysroot.resolve()
out = a.output_dir.resolve()
out.mkdir(parents=True, exist_ok=True)
lib = a.sysroot / 'lib'
libgcc = subprocess.check_output(['arm-none-eabi-gcc', '-print-libgcc-file-name'], text=True).strip()
def compile_static(name, source):
    subprocess.run(['clang', '--target=arm-linux-musleabi', '-march=armv6k', '-marm',
        '-mfloat-abi=soft', *(['-DWITH_SHELLS'] if a.busybox else []), '-O2', '-Wall',
        '-Wextra', '-Werror', '-fno-pie', '-nostdinc', '-isystem', str(a.sysroot / 'include'),
        '-c', str(src / source), '-o', str(out / (name + '.o'))], check=True)
    subprocess.run(['clang', '--target=arm-linux-musleabi', '-fuse-ld=lld', '-nostdlib', '-static',
        '-Wl,--image-base=0x10000', '-Wl,-z,max-page-size=4096', '-Wl,--build-id=none',
        str(lib/'crt1.o'), str(lib/'crti.o'), str(out/(name + '.o')), '-L'+str(lib),
        '-Wl,--start-group', '-lc', libgcc, '-Wl,--end-group', str(lib/'crtn.o'),
        '-o', str(out/name)], check=True)
compile_static('init', 'terminal.c' if a.interactive else 'init.c')
if a.manual_desktop:
    compile_static('bench', 'bench.c')
    compile_static('starry-stat', 'starry-stat.c')
if a.sd_readcheck:
    compile_static('readcheck', 'readcheck.c')
archive = bytearray()
ino = 0
def entry(name, mode, data=b''):
    global ino
    ino += 1
    name = name.encode() + b'\0'
    fields = [ino, mode, 0, 0, 1, 0, len(data), 0, 0, 0, 0, len(name), 0]
    archive.extend(b'070701' + b''.join(f'{v:08x}'.encode() for v in fields))
    archive.extend(name)
    archive.extend(b'\0' * (-len(archive) % 4))
    archive.extend(data)
    archive.extend(b'\0' * (-len(archive) % 4))
def file(name, data, mode=0o100755):
    entry(name, mode, data)
entry('init', 0o100755, (out/'init').read_bytes())
for name in ['bin', 'etc', 'root', 'usr', 'usr/share',
             'usr/share/terminfo', 'usr/share/licenses']:
    entry(name, 0o40755)
entry('usr/bin', 0o120777, b'../bin')
if calibration_data is not None:
    file('etc/3ds-touch-calibration.conf', calibration_data, 0o100444)
if not a.interactive:
    file('bin/hello', (out/'init').read_bytes())
if a.busybox:
    file('bin/busybox', a.busybox.read_bytes())
    entry('bin/sh', 0o120777, b'busybox')
    file('etc/shell-milestone.sh', (src/'shell-milestone.sh').read_bytes())
if a.bash:
    file('bin/bash', a.bash.read_bytes())
if a.interactive:
    header = a.busybox.parent/'include/applet_tables.h'
    applets = re.findall(r'^"([^"]+)" "\\0"', header.read_text(), re.M)
    if not applets:
        raise ValueError("BusyBox generated applet list is required")
    for name in applets:
        if name not in ['busybox', 'sh', 'bash', 'nano', 'neofetch']:
            entry('bin/'+name, 0o120777, b'busybox')
    file('bin/diagnose', (src/'diagnose.sh').read_bytes())
    if a.dynamic_busybox:
        entry('lib', 0o40755)
        file('lib/libc.so', a.shared_libc.read_bytes())
        entry('lib/ld-musl-arm.so.1', 0o120777, b'libc.so')
        file('bin/busybox-dynamic', a.dynamic_busybox.read_bytes())
        file('usr/share/licenses/musl.txt', a.musl_license.read_bytes(), 0o100644)
    file('bin/nano', a.nano.read_bytes())
    file('bin/neofetch', a.neofetch.read_bytes())
    file('usr/share/licenses/neofetch.txt', a.neofetch.with_name('neofetch-LICENSE.md').read_bytes(), 0o100644)
    for terminal in ['vt100', 'linux', 'xterm']:
        relative = Path(terminal[0])/terminal
        entry('usr/share/terminfo/'+terminal[0], 0o40755)
        file('usr/share/terminfo/'+str(relative), (a.terminfo/relative).read_bytes(), 0o100644)
    file('etc/os-release', b'NAME="StarryOS"\nID=starryos\nPRETTY_NAME="StarryOS ARM32"\n', 0o100644)
    file('etc/passwd', b'root:x:0:0:root:/root:/bin/bash\n', 0o100644)
    file('etc/group', b'root:x:0:\n', 0o100644)
    file('root/.bashrc', b'export PS1="starry:\\w# "\nexport TERM=vt100\nexport TERMINFO=/usr/share/terminfo\n'
        b'export LC_ALL=C\nprintf "\\nTry: neofetch --off, nano /tmp/note, ls, ps, free\\n"\n'
        b'if [ -x /etc/power.sh ]; then poweroff() { /etc/power.sh poweroff; }; reboot() { /etc/power.sh reboot; }; fi\n'
        b'if [ -f /etc/terminal-startup.sh ]; then . /etc/terminal-startup.sh; fi\n', 0o100644)
    file('root/enable-fb0.sh', b'#!/bin/sh\nset -e\nprintf "1\\n" > /sys/class/vtconsole/vtcon1/bind\n')
    file('bin/enable-fb0', b'#!/bin/sh\nexec /root/enable-fb0.sh\n')
    for helper in ['mount-sd.sh', 'mount-rootfs.sh', 'rootfs-shell.sh', 'unmount-rootfs.sh',
                   'sd-rootfs.sh', 'unmount-sd.sh']:
        file('root/'+helper, (src/helper).read_bytes())
    if a.weston_fbdev:
        overlay = root/'apps/starry/rootfs/arm32/board/overlay'
        file('etc/fbdev-backend.so', module)
        config = (overlay/'etc/xdg/weston/weston.ini').read_bytes()
        if a.manual_desktop:
            config = config.replace(b'/usr/bin/starry-desktop-terminal', b'/tmp/starry-tools/gui-terminal')
        file('etc/weston.ini', config, 0o100644)
        file('etc/weston-launch.sh', (overlay/'root/weston.sh').read_bytes())
    if a.manual_desktop:
        file('bin/bench', (out/'bench').read_bytes())
        if a.python_archive:
            digest = hashlib.sha256(a.python_archive.read_bytes()).hexdigest()
            file('etc/python3', (src/'python3.sh').read_bytes().replace(b'@SHA256@', digest.encode()))
        file('bin/starry-stat', (out/'starry-stat').read_bytes())
        file('root/bench.sh', (src/'bench.sh').read_bytes())
        for helper in ['desktop.rc', 'desktop.sh', 'power.sh', 'gui-shell', 'gui-terminal', 'gui.rc', '3ds-panel.sh']:
            file('etc/'+helper, (src/helper).read_bytes())
    if a.weston_sd_log:
        file('etc/weston-sd-log.sh', (src/'weston-sd-log.sh').read_bytes())
    if a.sd_readcheck:
        file('bin/readcheck', (out/'readcheck').read_bytes())
        file('etc/power.sh', (src/'power.sh').read_bytes())
        file('root/readcheck.sh', (src/'readcheck.sh').read_bytes())
        file('etc/terminal-startup.sh', b'/root/readcheck.sh || echo "SD READCHECK FAILED"\n', 0o100644)
    elif a.sd_rootfs != 'off':
        rootfs_args = shlex.quote(a.sd_rootfs_image)
        if a.sd_rootfs_partition:
            rootfs_args = shlex.quote(a.sd_rootfs_partition) + ' starry-partition'
        file('etc/terminal-startup.sh',
             ('# The bootstrap root and PID 1 remain alive.\n'
              'if [ "$' + '{STARRY_SD_ROOTFS:-0}" != 1 ]; then\n'
              '    if ! /root/sd-rootfs.sh ' + a.sd_rootfs + ' ' + rootfs_args + '; then\n'
              '        echo "SD rootfs unavailable; continuing in bootstrap shell."\n'
              '    fi\n'
              'fi\n').encode(), 0o100644)
    file('usr/share/licenses/keyboard-font.txt', (src/'keyboard-font-LICENSE.txt').read_bytes(), 0o100644)
    for name, license_file in [('busybox',a.busybox.parent/'LICENSE'),
                               ('bash',a.bash.parent/'COPYING'),
                               ('nano',a.nano.parent.parent/'COPYING')]:
        file('usr/share/licenses/'+name+'.txt', license_file.read_bytes(), 0o100644)
entry('TRAILER!!!', 0)
archive.extend(b'\0' * (-len(archive) % 512))
(out/'initramfs.cpio').write_bytes(archive)
print(out/'initramfs.cpio')
