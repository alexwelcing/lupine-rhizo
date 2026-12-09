#!/usr/bin/env bash
# Prepare a fresh Colab VM for elk_ckpt_pool.py. Idempotent.
# If /content/elk-libxc6 was pushed from the local cache, install it; otherwise build
# Libxc 6.2.2 + Elk 9.2.12 once and leave a copy at /content/elk-libxc6 for pulling.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
sed -i 's/^Types: deb$/Types: deb deb-src/' /etc/apt/sources.list.d/ubuntu.sources 2>/dev/null || true
apt-get update -qq >/dev/null 2>&1 || true
apt-get install -y -qq gfortran libblas-dev liblapack-dev libfftw3-dev elk-lapw >/dev/null

if [ -x /usr/local/bin/elk-libxc6 ]; then
  echo "[setup] elk-libxc6 already installed"
elif [ -f /content/elk-libxc6 ]; then
  install -m 0755 /content/elk-libxc6 /usr/local/bin/elk-libxc6
  echo "[setup] installed cached elk-libxc6"
else
  echo "[setup] building Libxc 6.2.2 + Elk 9.2.12 (one-time)"
  apt-get install -y -qq build-essential cmake dpkg-dev >/dev/null
  B=/tmp/build_ae; rm -rf "${B:?}"; mkdir -p "$B"; cd "$B"
  curl -sL https://gitlab.com/libxc/libxc/-/archive/6.2.2/libxc-6.2.2.tar.gz | tar xz
  (cd libxc-6.2.2 && cmake -B build -DCMAKE_INSTALL_PREFIX=/usr/local -DENABLE_FORTRAN=ON \
     -DBUILD_TESTING=OFF -DCMAKE_BUILD_TYPE=Release >/dev/null && cmake --build build -j"$(nproc)" >/dev/null \
     && cmake --install build >/dev/null)
  apt-get source elk-lapw >/dev/null 2>&1
  cd elkcode-9.2.12
  cat > make.inc <<'MK'
MAKE = make
F90 = gfortran
F90_OPTS = -O3 -ffast-math -funroll-loops -fopenmp -fallow-argument-mismatch -I/usr/local/include
F77 = gfortran
F77_OPTS = -O3 -ffast-math -funroll-loops -fopenmp -fallow-argument-mismatch
AR = ar
F90_LIB = -llapack -lblas -lfftw3 -lfftw3f
SRC_MPI = mpi_stub.f90
SRC_MKL = mkl_stub.f90
SRC_OBLAS = oblas_stub.f90
SRC_BLIS = blis_stub.f90
SRC_LIBXC = libxcf90.f90 libxcifc.f90
LIB_LIBXC = /usr/local/lib/libxcf90.a /usr/local/lib/libxc.a
SRC_FFT = zfftifc_fftw.f90 cfftifc_fftw.f90
SRC_W90S = w90_stub.f90
MK
  make -C src -j1 >build.log 2>&1 || { tail -n 30 build.log; exit 1; }
  install -m 0755 src/elk /usr/local/bin/elk-libxc6
  cp src/elk /content/elk-libxc6
  cd /; rm -rf "${B:?}"
fi
ldd /usr/local/bin/elk-libxc6 | grep -i "not found" && { echo "[setup] missing shared libs"; exit 1; } || true
echo "[setup] ready: $(nproc) vCPUs, $(free -g | awk '/Mem/{print $2}') GiB RAM"
