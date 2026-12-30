#!/bin/bash
set -eu
u=$(realpath ../userland)
b=$u/starry-arm32-build/host/bin
archive=$u/buildroot-2026.11/dl/python3/Python-3.14.10.tar.xz
echo "de414a57119abef52784d8993e341d53aed635fc2b05c2607d9f98a2c5b72032  $archive" | sha256sum -c -
mkdir -p target/diagnostics/v54/python-arm
cd target/diagnostics/v54/python-arm
if ! test -f configure;then tar -xf "$archive" --strip-components=1;fi
export PATH="$b:$PATH"
export CC=$b/arm-linux-gcc AR=$b/arm-linux-ar RANLIB=$b/arm-linux-ranlib READELF=$b/arm-linux-readelf
export CFLAGS="-Os -g0" PKG_CONFIG=$b/pkg-config py_cv_module__uuid=n/a
export ac_cv_file__dev_ptmx=yes ac_cv_file__dev_ptc=no ac_cv_buggy_getaddrinfo=no
./configure --build=$(./config.guess) --host=arm-linux-gnueabihf --with-build-python="$b/python3" --prefix=/tmp/starry-python --disable-test-modules --without-ensurepip --without-static-libpython >../configure.log 2>&1 || { tail -11 ../configure.log;exit 1; }
make -j10 >../make.log 2>&1 || { tail -12 ../make.log|cut -c1-150;exit 1; }
tail -9 ../make.log|cut -c1-126
