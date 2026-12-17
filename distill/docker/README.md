# Native C++/Kokkos `LAMMPS + grace-runtime` & Zero-Python `lupinectl` Bundle

This bundle packages **TensorFlow-free, PyTorch-free C++/Kokkos `LAMMPS`** (`pair_style grace/runtime` and `pair_style grace/runtime/kk` from ICAMS `grace-runtime`) alongside Lupine's **pure-Rust `lupinectl` sidecar** so laboratories can execute and live-stream foundation-MLIP trajectories with `0` Python runtime overhead and `0` exported atomic coordinates.

## What `lupinectl` Instruments Automatically on `pair_style grace/runtime`

When `lupinectl attach-lammps` or `lupinectl compare-lammps` inspects an input deck using `pair_style grace/runtime`, `grace/runtime/kk`, `grace`, `grace/fs`, or `pace/runtime(/kk)`:

1. **Per-Step `CALM` Extrapolation Grade (`γ`):** Injects `fix lupine_pair_gamma all pair 1 <style> gamma 1` and `compute lupine_calm_max all reduce max f_lupine_pair_gamma`, streaming the maximum per-atom latent-space extrapolation grade `γ` into `ood_score` at every frame.
2. **Selective `FP64` Extensive Readout (`T4` Elimination):** Upgrades LAMMPS's default 7-digit (`%.7g`) single-precision thermo output to full IEEE-754 17-digit (`%.17g`) `binary64` subtract-first energy-delta tracking while computing on-site `SHA-256` coordinate commitments inside a private `0700` scratch sandbox.
3. **Fail-Closed `Active` Guards:** Injects `fix lupine_calm_guard all halt 1 v_lupine_calm_max > <LIMIT> error soft message yes` (`--calm-gamma-limit`, default `2.50`) alongside adaptive close-contact displacement sub-cycling (`fix dt/reset`, `xmax = 0.015 Å`) for NVE/NVT dynamics or backtracking line-search caps (`min_modify dmax 0.04 line backtrack`) for structural relaxations.
4. **Live Cloud Terminal Streaming (`--stream-live`):** Pushes incremental `dev.lupine.simulator-comparison/v1` checkpoints directly to a durable Cloudflare control plane (`Live follow cloud (2s)` in Lupine Desktop).

---

## 1. Google Colab GPU or Linux Workstation Build (`tools/build_lammps_grace_cuda.sh`)

Auto-detects the local NVIDIA GPU's compute capability (`ADA89` on L4/L40S/RTX 40xx, `AMPERE80` on A100, `HOPPER90` on H100/H200, `TURING75` on T4, or falls back to `--cpu-only` SIMD + OpenMP):

```bash
bash tools/build_lammps_grace_cuda.sh \
  --prefix /opt/lammps-grace \
  --download-model GRACE-2L-OMAT-medium-ft-E \
  --smoke-test
```

Run a side-by-side `Passive` vs `Active` 5-element Cantor HEA recoil comparison on the GPU and stream live checkpoints to Lupine Desktop:

```bash
LUPINE_WORKER_URL="https://<YOUR_CONTROL_PLANE_HOST>" \
LUPINE_TENANT_TOKEN="<YOUR_SCOPED_TENANT_TOKEN>" \
lupinectl compare-lammps \
  --lammps-bin /opt/lammps-grace/bin/lmp \
  --kokkos-cuda \
  --lammps-args "-var model $HOME/.cache/grace/GRACE-2L-OMAT-medium-ft-E/kokkos.npz" \
  --input distill/docker/examples/in.cantor_grace_kokkos.lmp \
  --calm-gamma-limit 2.5 \
  --stream-live \
  --stream-every-steps 4 \
  --push-run-id live-kokkos-grace-cantor-01 \
  --output cantor_grace_kokkos.lupine.json
```

---

## 2. Reproducible Docker / Apptainer HPC Container

Build the multi-stage container from the repository root (pass `KOKKOS_ARCH` matching your target GPU node):

```bash
docker build -f distill/docker/Dockerfile.lammps-grace-cuda \
  --build-arg KOKKOS_ARCH=ADA89 \
  -t lupine-lammps-grace:cuda12 .
```

Run on a workstation with NVIDIA Container Toolkit (`~/.cache/grace` mounted read-only):

```bash
docker run --rm --gpus all \
  -v "$HOME/.cache/grace:/models:ro" \
  -e LUPINE_WORKER_URL="https://<YOUR_CONTROL_PLANE_HOST>" \
  -e LUPINE_TENANT_TOKEN="<YOUR_SCOPED_TENANT_TOKEN>" \
  lupine-lammps-grace:cuda12 \
  compare-lammps \
    --lammps-bin /usr/local/bin/lmp \
    --kokkos-cuda \
    --lammps-args "-var model /models/GRACE-2L-OMAT-medium-ft-E/kokkos.npz" \
    --input /opt/lupine/examples/in.cantor_grace_kokkos.lmp \
    --calm-gamma-limit 2.5 \
    --stream-live \
    --push-run-id hpc-grace-cantor-01
```

On SLURM clusters using Apptainer / Singularity:

```bash
apptainer build lupine-lammps-grace.sif docker-daemon://lupine-lammps-grace:cuda12
apptainer exec --nv --bind "$SCRATCH/grace-models:/models:ro" lupine-lammps-grace.sif \
  lupinectl compare-lammps --kokkos-cuda \
  --lammps-args "-var model /models/GRACE-2L-OMAT-medium-ft-E/kokkos.npz" \
  --input /opt/lupine/examples/in.cantor_grace_kokkos.lmp \
  --output "$SCRATCH/cantor_grace_kokkos.lupine.json"
```
