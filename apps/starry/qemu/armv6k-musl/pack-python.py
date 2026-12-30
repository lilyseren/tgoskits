"""Pack the cross-built CPython runtime, excluding tests and IDE packages."""
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZipInfo
import argparse
import gzip
import shutil
import subprocess
import tarfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('build', type=Path)
parser.add_argument('output', type=Path)
parser.add_argument('--strip', required=True)
args = parser.parse_args()
src = args.build
with TemporaryDirectory() as tmp:
    root = Path(tmp)
    (root/'bin').mkdir()
    dyn = root/'lib/python3.14/lib-dynload'
    dyn.mkdir(parents=True)
    shutil.copyfile(src/'LICENSE', root/'LICENSE')
    for obj in [src/'python', *sorted((src/'Modules').glob('*.so'))]:
        dest = root/'bin/python3' if obj.name == 'python' else dyn/obj.name
        subprocess.run([args.strip, '--strip-unneeded', '-o', dest, obj], check=True)
        dest.chmod(0o755)
    # Stored entries let the interpreter import encodings before loading zlib.
    with ZipFile(root/'lib/python314.zip', 'w') as archive:
        for path in sorted((src/'Lib').rglob('*.py')):
            name = path.relative_to(src/'Lib')
            if not set(name.parts).intersection({'test', 'tests', 'idlelib', 'tkinter', 'ensurepip', 'turtledemo'}):
                archive.writestr(ZipInfo(name.as_posix()), path.read_bytes())
        for path in sorted((src/'build').glob('lib.*/_sysconfigdata*.py')):
            archive.writestr(ZipInfo(path.name), path.read_bytes())
    with gzip.GzipFile(str(args.output), 'wb', mtime=0) as compressed:
        with tarfile.open(fileobj=compressed, mode='w|', format=tarfile.USTAR_FORMAT) as tar:
            for item in sorted(root.rglob('*')):
                if not item.is_file():
                    continue
                meta = tarfile.TarInfo(item.relative_to(root).as_posix())
                meta.size = item.stat().st_size
                meta.mode = item.stat().st_mode & 0o777
                with item.open('rb') as data:
                    tar.addfile(meta, data)
