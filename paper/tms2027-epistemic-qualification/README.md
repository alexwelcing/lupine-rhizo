# TMS 2027 Extended Manuscript — Three-Tier Epistemic Qualification & Proof-Carrying Runtime Guards

**Title:** *From Transferability to In-Flight Qualification: Three-Tier Epistemic Decomposition and Proof-Carrying Runtime Guards for Open-Weights Interatomic Potentials*

> **Provenance note:** The frozen September 9, 2026 TMS 2027 poster-proceedings submission record in `../tms2027-proceedings/` is preserved untouched. This companion directory contains the December 2026 extended full-paper write-up, deterministic figure/table builder, and compiled reviewer PDF incorporating the 4-architecture open-weights CUDA factorial (`GRACE-2L`, `MACE`, `PET-MAD-S v1.6.0`, `CHGNet v0.3.0`), the 15-metal paired `PBE` & `r²SCAN` first-principles 0 K DFT + `Elk` `FP-LAPW` all-electron elastic anchor (`desktop/research/paired_dft_pbe_r2scan_15metal_elastic_anchor.json`), the complete 12-kernel `TensorLean` (`arXiv:2612.05654v1`) `sm_90` PTX proof & counterexample disproof suite across Phase 1, Phase 1b, and Phase 2 (`exports/ptx-kernel-certificates.v1.json`, `desktop/research/tensorlean_phase1_ptx_t4_audit.json`, `desktop/research/tensorlean_phase1b_phase2_ptx_audit.json`, `data/ptx/`), `0 sorry` Lean 4 proof certificates (`OpenWeightsEpistemic`, `Certificates_OpenWeights_4Arch`, `Certificates_PairedDftElasticAnchor`, and `Certificates_TensorLeanPhase1Ptx`), and zero-Python pure-Rust `lupinectl` + C++/Kokkos `LAMMPS` (`pair_style grace/runtime(/kk)`) + `Lupine Desktop v0.6.1` live runtime qualification.

## Reproducible Build & Claim Verification

From the `lupine-rhizo` repository root:

```bash
# 0. Verify harmonic continuum elasticity & IEEE-754 PTX witness formulas:
python3 tools/execute_paired_dft_pbe_r2scan_anchor.py --self-test-only
python3 tools/execute_tensorlean_phase1_ptx_audit.py --self-test-only
python3 tools/execute_tensorlean_phase1b_phase2_ptx_audit.py --self-test-only

# 1. Recompute SHA-256-locked results_ledger.json, LaTeX macros/tables, and 6 PDF/PNG figures:
uv run --no-project --with matplotlib python3 paper/tms2027-epistemic-qualification/build_figures_and_tables.py

# 2. Verify zero drift against committed SHA-256 sources:
python3 paper/tms2027-epistemic-qualification/build_figures_and_tables.py --check

# 3. Verify compliance with repository ClaimContract & Lean count linters:
python3 tools/check_publication_claims.py paper/tms2027-epistemic-qualification/manuscript.tex
node scripts/check-stale-lean-counts.mjs

# 4. Compile LaTeX PDF (Tectonic 0.15.0):
(cd paper/tms2027-epistemic-qualification && SOURCE_DATE_EPOCH=1797484800 FORCE_SOURCE_DATE=1 tectonic manuscript.tex)
```
