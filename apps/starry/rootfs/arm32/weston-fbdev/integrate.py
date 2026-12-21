#!/usr/bin/env python3
"""Integrate the source fbdev backend into the pinned Weston 16 build."""
from pathlib import Path
import shutil
import sys

root = Path(sys.argv[1])
source = Path(__file__).resolve().parent
changes = {
    # The renderer reverse-looks-up its scanout format on first repaint.
    # Keep both directions in the canonical table, including byte order.
    'libweston/pixel-formats.c': [
        ('\t\tDRM_FORMAT(RGB888),\n',
         '\t\tDRM_FORMAT(RGB888),\n'
         '#if __BYTE_ORDER == __LITTLE_ENDIAN\n'
         '\t\tPIXMAN_FMT(r8g8b8),\n#else\n'
         '\t\tPIXMAN_FMT(b8g8r8),\n#endif\n'),
        ('\t\tDRM_FORMAT(BGR888),\n',
         '\t\tDRM_FORMAT(BGR888),\n'
         '#if __BYTE_ORDER == __LITTLE_ENDIAN\n'
         '\t\tPIXMAN_FMT(b8g8r8),\n#else\n'
         '\t\tPIXMAN_FMT(r8g8b8),\n#endif\n')],
    'include/libweston/libweston.h': [
        ('\tWESTON_BACKEND_X11,\n', '\tWESTON_BACKEND_X11,\n\tWESTON_BACKEND_FBDEV,\n')],
    'libweston/compositor.c': [
        ('\t[WESTON_BACKEND_X11] =\t\t"x11-backend.so",',
         '\t[WESTON_BACKEND_X11] =\t\t"x11-backend.so",\n\t[WESTON_BACKEND_FBDEV] =\t\t"fbdev-backend.so",')],
    'frontend/config-helpers.c': [
        ('\t{ "headless", "headless-backend.so", WESTON_BACKEND_HEADLESS },',
         '\t{ "headless", "headless-backend.so", WESTON_BACKEND_HEADLESS },\n'
         '\t{ "fbdev", "fbdev-backend.so", WESTON_BACKEND_FBDEV },')],
    'frontend/main.c': [
        ('#include <libweston/backend-headless.h>',
         '#include <libweston/backend-headless.h>\n#include <libweston/backend-fbdev.h>'),
        ('static int\nload_backend(struct weston_compositor *compositor,',
         (source / 'frontend.inc').read_text() + 'static int\nload_backend(struct weston_compositor *compositor,'),
        ('\tcase WESTON_BACKEND_HEADLESS:\n\t\treturn load_headless_backend',
         '\tcase WESTON_BACKEND_FBDEV:\n'
         '\t\treturn load_fbdev_backend(compositor, argc, argv, config, renderer);\n'
         '\tcase WESTON_BACKEND_HEADLESS:\n\t\treturn load_headless_backend')],
    'meson_options.txt': [
        ("option(\n\t'backend-headless',",
         "option('backend-fbdev', type: 'boolean', value: false, "
         "description: 'Fixed fbdev output with Pixman and foreground TTY keyboard input')\n"
         "option(\n\t'backend-headless',")],
    'libweston/meson.build': [
        ("subdir('backend-headless')", "subdir('backend-headless')\nsubdir('backend-fbdev')")],
}
modified = {}
# Verify every version-specific anchor before changing any file.
for name, replacements in changes.items():
    text = (root / name).read_text()
    for old, new in replacements:
        if text.count(old) != 1:
            raise ValueError('Weston integration anchor mismatch: ' + name)
        text = text.replace(old, new, 1)
    modified[name] = text
for name, text in modified.items():
    (root / name).write_text(text)
destination = root / 'libweston/backend-fbdev'
destination.mkdir()
for name in ['fbdev.c', 'meson.build']:
    shutil.copyfile(source / name, destination / name)
shutil.copyfile(source / 'backend-fbdev.h', root / 'include/libweston/backend-fbdev.h')
