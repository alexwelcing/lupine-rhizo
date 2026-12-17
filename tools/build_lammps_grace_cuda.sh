#!/usr/bin/env bash
# Turnkey C++/Kokkos `lmp + grace-runtime` (`pair_style grace/runtime` & `grace/runtime/kk`)
# builder for Linux CUDA workstations, Google Colab GPU VMs, and HPC SLURM build nodes.
#
# Builds ICAMS's TensorFlow-free `grace-runtime` LAMMPS branch (`yury-lysogorskiy/lammps`
# branch `grace-runtime`), enabling:
#   - `pair_style grace/runtime`    (CPU SIMD + OpenMP)
#   - `pair_style grace/runtime/kk` (NVIDIA CUDA via Kokkos)
#   - `pair_style pace/runtime(/kk)`
#   - `fix <ID> all pair <N> grace/runtime gamma 1` (per-atom CALM extrapolation grade γ)
#
# Usage:
#   bash tools/build_lammps_grace_cuda.sh [--prefix /opt/lammps-grace] [--kokkos-arch AUTO|ADA89|AMPERE80|HOPPER90|...]
#                                         [--cpu-only] [--with-mpi] [--with-manybody] [--jobs 8]
#                                         [--download-model GRACE-2L-OMAT-medium-ft-E] [--smoke-test]
set -euo pipefail

PREFIX="${PREFIX:-/tmp/lammps-grace}"
KOKKOS_ARCH="AUTO"
CPU_ONLY=0
WITH_MPI=0
WITH_MANYBODY=0
JOBS="${JOBS:-$(nproc 2>/dev/null || echo 4)}"
DOWNLOAD_MODEL=""
SMOKE_TEST=0
LAMMPS_GIT_URL="${LAMMPS_GIT_URL:-https://github.com/yury-lysogorskiy/lammps.git}"
LAMMPS_GIT_BRANCH="${LAMMPS_GIT_BRANCH:-grace-runtime}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --prefix)
      PREFIX="$2"
      shift 2
      ;;
    --kokkos-arch)
      KOKKOS_ARCH="$2"
      shift 2
      ;;
    --cpu-only)
      CPU_ONLY=1
      shift
      ;;
    --with-mpi)
      WITH_MPI=1
      shift
      ;;
    --with-manybody)
      WITH_MANYBODY=1
      shift
      ;;
    --jobs|-j)
      JOBS="$2"
      shift 2
      ;;
    --download-model)
      DOWNLOAD_MODEL="$2"
      shift 2
      ;;
    --smoke-test)
      SMOKE_TEST=1
      shift
      ;;
    -h|--help)
      sed -n '2,17p' "$0"
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 2
      ;;
  esac
done

detect_kokkos_arch() {
  if ! command -v nvidia-smi >/dev/null 2>&1; then
    echo ""
    return 0
  fi
  local cap
  cap="$(nvidia-smi --query-gpu=compute_cap --format=csv,noheader,nounits 2>/dev/null | head -n 1 | tr -d '[:space:]' || true)"
  case "$cap" in
    7.0) echo "VOLTA70" ;;
    7.5) echo "TURING75" ;;
    8.0) echo "AMPERE80" ;;
    8.6|8.7) echo "AMPERE86" ;;
    8.9) echo "ADA89" ;;
    9.0) echo "HOPPER90" ;;
    10.0) echo "BLACKWELL100" ;;
    12.0) echo "BLACKWELL120" ;;
    *) echo "" ;;
  esac
}

if [[ "$CPU_ONLY" -eq 0 && "$KOKKOS_ARCH" == "AUTO" ]]; then
  DETECTED="$(detect_kokkos_arch)"
  if [[ -n "$DETECTED" ]] && command -v nvcc >/dev/null 2>&1; then
    KOKKOS_ARCH="$DETECTED"
    echo "[lammps-grace] Auto-detected NVIDIA GPU Kokkos architecture: Kokkos_ARCH_${KOKKOS_ARCH}"
  else
    echo "[lammps-grace] No CUDA nvcc + supported GPU detected; falling back to --cpu-only SIMD build."
    CPU_ONLY=1
  fi
fi

mkdir -p "$PREFIX/bin"
SRC_DIR="$PREFIX/src/lammps"
BUILD_DIR="$PREFIX/build"

if [[ ! -d "$SRC_DIR/.git" ]]; then
  mkdir -p "$(dirname "$SRC_DIR")"
  echo "[lammps-grace] Cloning $LAMMPS_GIT_URL (branch $LAMMPS_GIT_BRANCH)..."
  git clone --depth 1 -b "$LAMMPS_GIT_BRANCH" "$LAMMPS_GIT_URL" "$SRC_DIR"
fi

MPI_FLAG="no"
if [[ "$WITH_MPI" -eq 1 ]]; then
  MPI_FLAG="yes"
fi
MANYBODY_FLAG="no"
if [[ "$WITH_MANYBODY" -eq 1 ]]; then
  MANYBODY_FLAG="yes"
fi

CMAKE_GEN_ARGS=()
if command -v ninja >/dev/null 2>&1; then
  CMAKE_GEN_ARGS=(-G Ninja)
fi

if [[ "$CPU_ONLY" -eq 1 ]]; then
  echo "[lammps-grace] Configuring CPU SIMD + OpenMP grace/runtime build (MPI=$MPI_FLAG, MANYBODY=$MANYBODY_FLAG, jobs=$JOBS)..."
  cmake "${CMAKE_GEN_ARGS[@]}" -S "$SRC_DIR/cmake" -B "$BUILD_DIR" \
    -D CMAKE_BUILD_TYPE=Release \
    -D CMAKE_CXX_FLAGS="-O3 -march=native" \
    -D BUILD_MPI="$MPI_FLAG" \
    -D BUILD_OMP=yes \
    -D PKG_ML-PACE=yes \
    -D PKG_MANYBODY="$MANYBODY_FLAG"
else
  echo "[lammps-grace] Configuring Kokkos CUDA grace/runtime/kk build (Kokkos_ARCH_${KOKKOS_ARCH}=yes, MPI=$MPI_FLAG, MANYBODY=$MANYBODY_FLAG, jobs=$JOBS)..."
  cmake "${CMAKE_GEN_ARGS[@]}" -S "$SRC_DIR/cmake" -B "$BUILD_DIR" \
    -C "$SRC_DIR/cmake/presets/kokkos-cuda.cmake" \
    -D CMAKE_BUILD_TYPE=Release \
    -D "Kokkos_ARCH_${KOKKOS_ARCH}=yes" \
    -D BUILD_MPI="$MPI_FLAG" \
    -D BUILD_OMP=yes \
    -D PKG_ML-PACE=yes \
    -D PKG_MANYBODY="$MANYBODY_FLAG"
fi

cmake --build "$BUILD_DIR" -j "$JOBS"
cp -f "$BUILD_DIR/lmp" "$PREFIX/bin/lmp"
chmod 0755 "$PREFIX/bin/lmp"
echo "[lammps-grace] Built binary: $PREFIX/bin/lmp"

MODEL_NPZ=""
if [[ -n "$DOWNLOAD_MODEL" ]]; then
  echo "[lammps-grace] Ensuring grace-runtime checkpoint '$DOWNLOAD_MODEL' is cached..."
  if ! command -v grace-runtime >/dev/null 2>&1; then
    python3 -m pip install --quiet "grace-runtime>=0.1.4"
  fi
  grace-runtime models download "$DOWNLOAD_MODEL"
  CACHE_ROOT="${GRACE_CACHE:-$HOME/.cache/grace}"
  MODEL_NPZ="$CACHE_ROOT/$DOWNLOAD_MODEL/kokkos.npz"
  if [[ ! -f "$MODEL_NPZ" ]]; then
    echo "[lammps-grace] ERROR: Expected checkpoint at $MODEL_NPZ" >&2
    exit 1
  fi
  echo "[lammps-grace] Model ready: $MODEL_NPZ"
fi

if [[ "$SMOKE_TEST" -eq 1 ]]; then
  if [[ -z "$MODEL_NPZ" ]]; then
    echo "[lammps-grace] --smoke-test requires --download-model <NAME> (e.g. GRACE-2L-OMAT-medium-ft-E)" >&2
    exit 2
  fi
  SMOKE_DIR="$(mktemp -d)"
  trap 'rm -rf "${SMOKE_DIR:?}"' EXIT
  cat >"$SMOKE_DIR/in.smoke.lmp" <<'EOF'
units        metal
atom_style   atomic
boundary     p p p
newton       on
lattice      bcc 3.165
region       box block 0 3 0 3 0 3
create_box   2 box
create_atoms 1 box
set          type 1 type/fraction 2 0.5 4928459
mass         1 183.84
mass         2 95.95
pair_style   grace/runtime
pair_coeff   * * ${model} W Mo
fix          gfix all pair 1 grace/runtime gamma 1
compute      gmax all reduce max f_gfix
velocity     all create 300.0 4928459
fix          1 all nve
thermo       1
thermo_style custom step temp pe press c_gmax
run          4
EOF
  if [[ "$CPU_ONLY" -eq 1 ]]; then
    "$PREFIX/bin/lmp" -log none -in "$SMOKE_DIR/in.smoke.lmp" -var model "$MODEL_NPZ"
  else
    "$PREFIX/bin/lmp" -k on g 1 -sf kk -pk kokkos newton on neigh half -log none -in "$SMOKE_DIR/in.smoke.lmp" -var model "$MODEL_NPZ"
  fi
  echo "[lammps-grace] Smoke test PASSED."
fi
