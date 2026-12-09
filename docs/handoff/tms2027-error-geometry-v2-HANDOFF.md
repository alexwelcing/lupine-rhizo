# HANDOFF — TMS 2027 Error-Geometry v2 (read this first)

Written 2026-12-08 by the outgoing agent for the next agent (Codex / Hermes). Everything needed to continue is in
this repo, on branch `feat/tms2027-error-geometry-v2`. Nothing has been pushed or merged to `main`.

## 1. What this is

The accepted TMS 2027 poster (Orlando, March 14–18, 2027) is **“From Transferability to Prediction: The Error Geometry
of Interatomic Potentials.”** Only the abstract was submitted, so the work may improve on it; the rule is to pursue what
is true and report it plainly. The v2 study has four tracks:

| Track | Question | Status |
|---|---|---|
| A | All-electron PBE and r²SCAN cubic elastic constants for 17 metals, used as the reference that separates MLIP fitting error from DFT functional error (pre-registered test R2-B plus closures C1/C2/C3) | **Not done.** Convergence problem found; fix and queue ready (§4) |
| B | Multi-family MLIP panel: FP32 vs FP64 drift, error geometry vs the Track A references, parameter-Jacobian spectra | Script written, never run |
| C | Prospective 3-component stiffness correction on 452 de Jong cubic crystals with cluster conformal coverage and a Born-stability gate | Script written, never run (splits are pre-registered and locked) |
| D | TensorLean `sm_90` PTX proofs for the three kernels, Lean certificates, paper package, merge | Specs and lowered MemSpec build; proofs need the PTX from the B/C run |

The checklist in order: (1) preregister ✅ → (2) converge k-mesh → (3) Track A anchor → (4) Track B → (5) Track C →
(6) TensorLean proofs → (7) Lean certificates → (8) package + local `--no-ff` merge.

## 2. Where things are

| What | Path / ref |
|---|---|
| Main repo (worktree) | `/var/lib/agentdata/workspaces/lupine-rhizo-volcano`, branch `feat/tms2027-error-geometry-v2` (base `main` = `5f478f9`) |
| TensorLean repo | `/var/lib/agentdata/workspaces/tensorlean-mlip`, branch `feat/tms2027-error-geometry-v2` (`556eadc`) |
| TensorLean proofs submodule | `…/tensorlean-mlip/proofs`, branch `lupine/tms2027-error-geometry-v2` (`5c667e2`). Its `d89e0d9`/`97faebb` (Targets 2–3) previously existed only on a detached HEAD; they are now on that branch. |
| Read-only sources, **do not modify** | `/home/alex/Dev/lupine/lupine-rhizo` (main checkout, has unrelated dirty work), `/home/alex/Dev/lupine/lupine` (the `replication/error-geometry` kit: `analyze_r2b_anchor.py`, `references.py`, MLIP cell JSONs) |
| Earlier reports (context only) | `/home/alex/.gemini/antigravity-cli/brain/59d6718a-2841-417b-a5b8-d092c54d0f18/` — `tms2027_error_geometry_gpu_reinforcement_plan.md`, `halide_theta_formalgen_tensorlean_results.md` |

### Files in this branch

```
campaigns/v1/tms2027-error-geometry-v2.campaign-manifest.v1.json(.sha256)   pre-registration (locked)
data/candidates/tms2027_v2/
  dejong2015_cubic_452.lock.json(.sha256)        452 crystals, 63 clusters 21/21/21 + 3 unary OOD clusters (locked)
  formalgen_born_mechanism_screen.v1.json(.sha256)  Z3 Born-cone results, legacy-screen counterexample (10,-8,5)
  subq_preinference_audit.md(.sha256)            hostile design audit used to set the protocol
  protocol_amendment_001_track_a_numerics.md     READ: what changed in Track A numerics and why
  sources/elastic_tensor_2015.json.gz            de Jong 2015 (Figshare 7108787) sha256 8c3b342f…8183
  queues/queue_conv.jsonl                        85-job k-mesh convergence queue (ready to run)
python/scripts/
  tms2027_track_a_jobs.py        LOCAL: deformations, job generation, fitting (gen-conv / analyze-conv)
  elk_ckpt_pool.py               REMOTE: checkpointed Elk SCF pool (one JSON per finished job; restart-safe)
  colab_elk_setup.sh             REMOTE: install deps, build or install cached Elk 9.2.12 + Libxc 6.2.2
  colab_run_reliable.mjs         LOCAL: run a shell command on the Colab VM detached, stream its log over HTTP
  run_tms2027_track_a_all_electron_anchor.py   OLD in-memory Track A driver — reuse its closure code, not its runner
  run_tms2027_tracks_bc_mlip_fisher_theta_ptx.py  Tracks B + C + PTX compilation (GPU VM, after Track A)
  formalgen_tms2027_elastic_discovery.py          produced the Born screen + split lockfile (done)
lean-spec/OpenDistillationFactory/Materials/Theory/BornConeVectorGate.lean   compiles (0 sorry), not yet imported
```
TensorLean: `specs/CUDA/lupine/tms2027_born_vector_gate.lean` and
`proofs/Lowered/CUDA/lupine/tms2027_born_vector_gate/sm90/…` build cleanly (`lake -d proofs build`, 2,676 jobs).

## 3. Track A: what is known

**Toolchain (works):** Elk 9.2.12 built against official Libxc 6.2.2 (the Ubuntu `elk-lapw` binary is linked to Libxc 5
and rejects it). PBE = `xctype 100 101 130`, r²SCAN = `100 497 498`; both SCF-converge on Al.

**What went wrong, with evidence:**
- **k-mesh not converged.** Cu PBE C44: 94.4 GPa (15³) → 77.4 GPa (18³). Al PBE C44: 52.2 GPa at 18³ vs ~32 published.
  Cu at 18³ (C11 181.9, C12 123.7, C44 77.4) is plausible for PBE; Al is the known worst case and needs denser meshes.
- **Γ-centred meshes on the 1-atom FCC cell gave a stiff, wrong shear** for both Elk and GPAW; shifted meshes
  (`vkloff 0.5`) behave better. Keep shifted meshes.
- **Tiny middle strain points (1e-5, 1e-4) change the symmetry the code detects**, so energies jump. Use the zero
  point plus symmetric ± pairs only, as `tms2027_track_a_jobs.py` does.
- **`trimvg` and a non-existent `cfdamp` keyword** were tried in Elk and are not used.
- **GPAW:** the pip wheel has no LibXC (no r²SCAN). `PW(…, dedecut='estimate')` gave a negative C44 — don't use it.
  GPAW is only an independent PBE check.
- **Colab VMs disappeared twice mid-run (~30 min, no browser attached; cause not identified)**, and the old driver kept
  results in memory, so the runs were lost. That is why compute now goes through `elk_ckpt_pool.py`.

Published PBE sanity values (de Jong 2015, PAW): Al 103.9/73.0/31.9, Cu 146.5/131.1/71.2, Pt 286.8/222.2/64.6,
Mo 471.9/157.7/106.4 GPa (C11/C12/C44). All 28 unaries are in the lockfile under `ood_unary_holdout`. Expect
all-electron values to differ by several GPa; flag anything off by tens.

## 4. Next action: run the k-mesh convergence study

Queue: Al at 18³/24³/30³, Cu at 18³/24³, PBE, fixed lattice (Al 4.040 Å, Cu 3.630 Å). Each mesh has 17 SCFs: one
zero-strain point plus ±0.007 and ±0.014 for each of `iso`, `ortho`, `trig`, `mono`. Rough estimate: 1–1.5 h on ~10
workers.

```bash
cd /var/lib/agentdata/workspaces/lupine-rhizo-volcano
ln -sf ~/.local/bin/colab-gpu python/scripts/colab_gpu_lib.mjs          # once; do NOT git-add this symlink
RUN="node python/scripts/colab_run_reliable.mjs"
colab-gpu up --gpu l4                                                   # L4 = 12 vCPU; H100/A100 often unavailable
colab-gpu push python/scripts/colab_elk_setup.sh /content/colab_elk_setup.sh
colab-gpu push python/scripts/elk_ckpt_pool.py   /content/elk_ckpt_pool.py
colab-gpu push data/candidates/tms2027_v2/queues/queue_conv.jsonl /content/queue_conv.jsonl
[ -f ~/.cache/tms2027/elk-libxc6 ] && colab-gpu push ~/.cache/tms2027/elk-libxc6 /content/elk-libxc6
$RUN "bash /content/colab_elk_setup.sh"                                 # first time builds Elk (~6-8 min)
mkdir -p ~/.cache/tms2027 && colab-gpu pull /content/elk-libxc6 ~/.cache/tms2027/elk-libxc6   # cache the binary
$RUN "setsid nohup python3 /content/elk_ckpt_pool.py /content/queue_conv.jsonl /content/ckpt 10 > /content/pool.log 2>&1 < /dev/null & echo launched"

# poll every 10-15 min (each pull is a plain HTTP request; no long-lived connection)
CK=data/candidates/tms2027_v2/ckpt_conv; mkdir -p "$CK"
colab-gpu pull /content/pool.log /tmp/tms_pool.log && tail -5 /tmp/tms_pool.log
colab-gpu pull /content/ckpt "$CK"
python3 python/scripts/tms2027_track_a_jobs.py analyze-conv "$CK" --json data/candidates/tms2027_v2/kmesh_convergence.v1.json

# if `colab-gpu status` shows 0 runtimes: `up` again, push setup + pool + queue + cached binary + the local
# $CK/*.json into /content/ckpt/, rerun setup, relaunch the pool. Finished jobs are skipped automatically.
colab-gpu down && colab-gpu status                                      # ALWAYS end at 0.00 CCU/hr
```

**Acceptance (from the amendment):** `C44[trig]` and `C44[mono]` within 2 GPa, and a < 2 GPa (or < 3%) change from the
chosen mesh to the next one. If Al fails at 30³, add 36³, or raise smearing to 0.010–0.015 Ha and report it. If `trig`
and `mono` disagree on a converged mesh, treat it as a bug before going further.

## 5. After convergence: production Track A (to implement)

1. Add `gen-anchor` / `analyze-anchor` to `tms2027_track_a_jobs.py`:
   phase 1 = 5-point EOS per element/functional → a0; phase 2 = ±0.007/±0.014 for `iso`, `ortho`, `trig`
   (keep `mono` for a few elements as a running check). 17 metals × {PBE, r²SCAN}. Magnetism: Fe and Ni ferromagnetic;
   V checked for a moment (expect it to collapse to non-magnetic); Cr computed both non-magnetic and as a 2-atom
   antiferromagnet, keeping the lower-energy one (`structure="b2"`, `spin="b2_afm"`; the pool supports it). Ca and Sr
   are FCC. r²SCAN costs ~2–3× PBE; budget a few hours, and use the pool so nothing is lost.
2. Write `results-elastic-AE-{pbe,r2scan}-v1.json` in the schema `analyze_r2b_anchor.py` reads
   (`results: [{element, C11, C12, C44, …}]`). Copy the kit from `/home/alex/Dev/lupine/lupine/replication/error-geometry`
   into a temp dir (it's read-only at source), put the files in `data/anchors/dft_ae/`, run `analyze_r2b_anchor.py`.
   Note that its C2 section is a placeholder; the real C1/C2/C3 closure is `compute_cross_layer_closure()` in the old
   `run_tms2027_track_a_all_electron_anchor.py`. Reuse it.
3. GPAW PBE cross-check on Al, Cu, Mo with the same deformations and the converged mesh.
4. Save JSONs plus `.sha256` under `data/candidates/tms2027_v2/anchors/`. Report R2-B pass/fail/kill as it comes out.

## 6. Tracks B and C, then D

- `run_tms2027_tracks_bc_mlip_fisher_theta_ptx.py` runs on a CUDA VM. It reads Track A JSONs from
  `/content/tms2027_track_a_out/` and `/content/tms2027_bc_in/{elastic_tensor_2015.json.gz,dejong2015_cubic_452.lock.json}`
  (hash-asserted). It has **never been run**. Untested assumptions to check first, with a short smoke run: the `wsl-theta`
  package API (`WeightSpacePipeline.from_pretrained("weightspacelabs/theta-3B")`, `encode/decode/prepare_state`), MACE
  internals (`_atoms_to_batch`, `node_feats`), CHGNet `return_crystal_feas`, SevenNet/Orb availability. It uses the same
  finite-strain style as the old harness for the MLIPs (that is intended: it matches the published MLIP numbers).
  It is long and monolithic; consider splitting it into checkpointed stages like Track A.
- It writes three `.cu` kernels and compiles `nvcc -O3 -arch=sm_90 --fmad=false --ptx` (works on any CUDA toolkit;
  an H100 is not required). Pull `out/ptx/*.sm90.ptx` and `.sha256`.
- **TensorLean proofs (step 6):** copy the PTX to `proofs/Lupine/<kernel>/sm90_<sha10>/kernel.ptx` and model the
  proof files on `Lupine/halide_barrier_readout_fp64/sm90_37b0d88708/` (fp64 readout),
  `…/halide_barrier_readout_buggy_fp32/sm90_1af284f92a/BugDisproof.lean` (fp32 counterexample), and
  `…/theta_mlp_halide_gate_fp64/sm90_fd5b8293b2/` (MLP gate with refusal / zero-mutation). Use
  `set_option exponentiation.threshold 4096` and `(square := false)` on `rule_fbinArith`. The vector-gate spec
  dropped the `0 < |magSum|` margin precondition (kept for the others); B/C nudges outputs away from all gate
  boundaries by >2e-6. Check: `python3 proofs/tools/verify.py` and
  `LEAN_NUM_THREADS=2 HEAVY_MEM=7G HEAVY_SWAP=2G heavy ~/.elan/bin/lake -d proofs build <modules>`, 0 `sorryAx`.
- **Lean certificates (step 7):** write `lean-spec/…/Validation/Tms2027ErrorGeometryV2Certificates.lean` from real
  numbers only, import it and `BornConeVectorGate` in `lean-spec/OpenDistillationFactory.lean`, then
  `heavy lake build`, `bash lean-spec/scripts/check_no_sorry.sh`, `node lean-spec/scripts/generate-lean-count.mjs`,
  `node scripts/check-stale-lean-counts.mjs`, `python3 paper/tms2027-proceedings/check_claims.py`.
- **Package (step 8):** `paper/tms2027-error-geometry-v2/` (keep `paper/tms2027-proceedings/` intact),
  `~/.local/bin/lab-sanitize-check` CLEAN on both repos, then a local `git merge --no-ff` into `main` in each repo.

## 7. Rules that apply here

- **Never push.** Merge only locally, `--no-ff`, after all gates pass.
- Wrap Lean/Lake builds in `LEAN_NUM_THREADS=2 HEAVY_MEM=7G HEAVY_SWAP=2G heavy …`, one heavy build at a time.
- No Gemini/AI-Studio API keys and no `agy` gateway routes. The model gateway is `127.0.0.1:4000` (`subq/*` rejects
  `temperature`; it fails over to `reason`).
- Scratch lives in `/var/lib/agentdata/scratch/<task>/` and is swept after 7 days, so keep anything durable in the repo.
  Use `rm -rf "${VAR:?}"`. Never walk `/bulk`. Kill only your own processes, by PID.
- Science repos stay clean of anything unrelated to the science (run `lab-sanitize-check`).
- **Colab:** `colab-gpu exec` streams through a TTY and hangs or drops on long jobs. Use `colab_run_reliable.mjs` for
  anything over a minute and the pool for anything over 10 minutes. Always finish with `colab-gpu down`.
- Report honestly: R2-B may fail, coverage may miss, Track C may not beat the baselines. Write that up as found.
  Don't claim a converged anchor before §4 passes.
