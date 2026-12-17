# TMS 2027 Extended Manuscript — Three-Tier Epistemic Qualification & Proof-Carrying Runtime Guards

**Title:** *From Transferability to In-Flight Qualification: Three-Tier Epistemic Decomposition and Proof-Carrying Runtime Guards for Open-Weights Interatomic Potentials*

> **Provenance note:** The frozen September 9, 2026 TMS 2027 poster-proceedings submission record in `../tms2027-proceedings/` is preserved untouched. This companion directory contains the December 2026 extended full-paper write-up, deterministic figure/table builder, and compiled reviewer PDF incorporating the 4-architecture open-weights CUDA factorial (`GRACE-2L`, `MACE`, `PET-MAD-S v1.6.0`, `CHGNet v0.3.0`), `0 sorry` Lean 4 proof certificates (`OpenWeightsEpistemic` + `Certificates_OpenWeights_4Arch`), and zero-Python pure-Rust `lupinectl` + C++/Kokkos `LAMMPS` (`pair_style grace/runtime(/kk)`) live runtime qualification.

## Reproducible Build & Claim Verification

From the `lupine-rhizo` repository root:

```bash
# 1. Recompute SHA-256-locked results_ledger.json, LaTeX macros/tables, and 4 PDF/PNG figures:
uv run --no-project --with matplotlib python3 paper/tms2027-epistemic-qualification/build_figures_and_tables.py

# 2. Verify zero drift against committed SHA-256 sources:
python3 paper/tms2027-epistemic-qualification/build_figures_and_tables.py --check

# 3. Verify compliance with repository ClaimContract & Lean count linters:
python3 tools/check_publication_claims.py paper/tms2027-epistemic-qualification/manuscript.tex
node scripts/check-stale-lean-counts.mjs

# 4. Compile LaTeX PDF (Tectonic 0.15.0):
(cd paper/tms2027-epistemic-qualification && SOURCE_DATE_EPOCH=1797484800 FORCE_SOURCE_DATE=1 tectonic manuscript.tex)
```
