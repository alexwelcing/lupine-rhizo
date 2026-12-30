# Which data would actually test the alloy hypothesis?

The [lattice replay](README.md) tests a specific ordering of gaps. A stronger
question is whether the same model makes larger **force** errors when more
elements occupy the same sites. That needs predictions and DFT forces at
identical coordinates in each configuration. None of the sources audited
here established a complete, matched unary → binary → ternary → quaternary
force series with reusable predictions. This note records the boundary and
a proposed experiment. It adds no observations to the frozen replay.

## What the existing records can supply

| Public source inspected | What it can establish | Why it stays separate |
| --- | --- | --- |
| [Rhizo Round 1 targets](../../data/candidates/round1_targets.json) and [raw report](../../data/candidates/round1/report.json) | Four FCC random alloys with all four model labels. The companion fixture permits checking nominal order. | Single seed. A fitted lattice constant cannot stand in for forces. |
| [Rhizo elastic baseline](../../data/y_matrix_runs/elastic_baseline/) | Pure Ni and ordered Ni₃Al as a separate same-protocol comparison | Different order, cell size and DFT source from the random series. |
| [Rhizo five-element vacancy example](../../desktop/research/torchsim_cantor_a100_comparison.lupine.json) | Relaxation behavior on a 143-atom cell | Residual force at a stopping threshold measures convergence. There is no paired DFT error here. |
| [Earlier Lupine Al–Cu sweep](https://github.com/alexwelcing/lupine/blob/31a523dd6c3e4413b152188d79325564078d46bd/atlas-distill/infra/lammps-gcp/alcu_sweep.json) | Variation of composition within a single potential | No common set of labeled DFT outcomes across the requested levels established. |
| [Lupine MLIP benchmark](https://github.com/alexwelcing/lupine-mlip-benchmark/tree/42cd530e98f5eca834469b70da9f4cdf46a2f056/results/raw) | Elemental Ca and Cu checks | No matching alloy sequence in those records. |

The public repository search did not identify a separate, citable ELCE
series. An exact dataset identifier and reuse terms would reopen that route.

### A promising W defect series with missing links

F. Shuang, Z. Wei, K. Liu, W. Gao and P. Dey,
[Machine Learning: Science and Technology 6, 030501 (2025)](https://doi.org/10.1088/2632-2153/adea2d),
[Table 2 and §2](https://repository.tudelft.nl/file/File_d7b2510f-8c87-4103-aba5-4335abfdfcd8#page=6),
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
The authors rescaled W defects and substituted elements for 347 equimolar
MoNb and 348 equimolar MoNbTaW configurations. W-g has 1,026 entries.
The intersection size is unknown. The parent index cannot be inferred
from the counts or row order. There is no matching ternary here.

- In [Fig. 3b](https://repository.tudelft.nl/file/File_d7b2510f-8c87-4103-aba5-4335abfdfcd8#page=8)
  the force winner switches from eqV2-153M-omat-mp-salex for MoNb to
  eqV2-153M-omat for MoNbTaW. The force axis uses meV/Å while the caption
  gives a per-atom unit. We did not digitize winners. HEA10 has 600 bulk
  molecular dynamics frames. CrCoNi contains magnetic and liquid cases.
  Neither belongs in the W defect comparison.
- The [cited data folder](https://github.com/ufsf/Machine-Learning-Potentials/tree/2b57b32b7c361d32198195cf5a36b5aea5bfe277/uMLIP-benchmark)
  contained one 101-byte readme (SHA-256
  `36a2ec44ff56dbc9a345039bff6f8f9d6b124ecb1ec00d7baab8dc3592213aea`).
  Its [previous version](https://github.com/ufsf/Machine-Learning-Potentials/tree/4f94403f8e963f297cf185c4fca8782698dad0db/uMLIP-benchmark)
  contained one byte. We could not verify a usable per-checkpoint
  supplement or a configuration mapping. The article license alone cannot
  establish archive rights.
- Reopen only with licensed cell and atom records, defect family, parent
  and trajectory IDs, substitutions and scale factors, reference settings,
  atom-resolved labels and matched model versions. Confirm every mapping
  by undoing the scale and matching fractional positions up to a periodic
  translation, symmetry and a one-to-one permutation. Reject ambiguous or
  relaxed-away matches, duplicates and incompatible DFT settings. Report
  omissions. Average children per parent, parents per defect family, then
  families equally. Paired resampling must keep whole parents together.
  Report rescaling as a separate exposure even with exact IDs.

### Published counterchecks

**Six species, different errors.** F. Shuang, P. Ying, K. Liu, Z. Wei,
F. Liu, Z. Fan, M. Jiang and P. Dey,
[Benchmarking chemically scalable machine-learning interatomic potentials for large-scale simulations of multicomponent alloys](https://doi.org/10.1103/1qc9-ypyb),
Phys. Rev. Materials **10**, 073802 (2026),
[Fig. 8d](https://repository.tudelft.nl/file/File_6d829fc6-2302-4999-8c65-91375a76d1f2#page=11),
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
Lupine Science transcribed the six plotted force RMSE labels below.
Both systems were loaded in tension at 10⁹ s⁻¹ to 35% strain.

| Published model | FCC Ni–Cu–Pd–Pt–Ag–Au (meV/Å) | BCC V–Cr–Mo–Ta–W–Ti (meV/Å) |
| --- | ---: | ---: |
| UNEP-v1 | 67.97 | 213.26 |
| GRACE-FS-M | 40.41 | 150.68 |
| GRACE-FS-M-A, augmented | 39.65 | 146.15 |

At fixed count, chemistry, lattice and defect evolution all differ. Figure 8
supplies no sampling intervals. [Figure 6](https://repository.tudelft.nl/file/File_6d829fc6-2302-4999-8c65-91375a76d1f2#page=10)
includes 100 randomly varied configurations per level for 2, 4, …, 16
elements. Some errors rise then fall. GRACE-FS-M-A includes multicomponent
training. Require a split audit before any holdout claim. We could not
establish paired residuals or reuse rights for the [separate archive](https://doi.org/10.5281/zenodo.19187064).

**Descriptor and fit matter.** [Byggmästar et al., Phys. Rev. Materials 6, 083801 (2022)](https://doi.org/10.1103/PhysRevMaterials.6.083801),
[§III.D and Fig. 8](https://arxiv.org/pdf/2203.08458#page=9) describe increasing
crystalline energy errors for a SOAP-based fit and roughly 2–3 meV/atom
across counts for 2b+3b+EAM. Potentials and training sets vary. The
[Fairdata v2 metadata](https://research.fi/en/results/dataset/2498ae37-7325-4e51-aed2-473b12ebae69)
for [DOI 10.23729/1e6d0215-d26b-4f5f-8f5b-df575efa6594](https://doi.org/10.23729/1e6d0215-d26b-4f5f-8f5b-df575efa6594)
lists DFT tests under CC BY 4.0. Inspect the test split and phase before
any further study. A training-data mirror would not answer that question.

**Energy requires a convention.** [Casillas-Trujillo et al., Phys. Rev. Materials 8, 113803 (2024)](https://doi.org/10.1103/PhysRevMaterials.8.113803)
provide a binary SQS comparison. An energy of mixing formed relative to
the pure endpoints is zero there by construction. Using those zeros as
evidence for easier pure-metal predictions would bias the comparison.

## A small discriminating test, proposed and unrun

Before running anything, preregister the exact structures, hashes, software,
partitions, convergence checks, exclusions, contrasts and resource ceiling.
First seek existing licensed single points. If new calculations are needed,
obtain a separate compute decision. The following is a design for that decision.

1. **Cross identity with species count.** Use two disjoint families,
   Co–Cr–Fe–Ni and Ag–Au–Cu–Pd. Enumerate all 15 nonempty subsets in each
   (4 pure, 6 binary, 4 ternary, 1 quaternary). Equimolar subsets let each
   element appear equally often at a given count. Keep metastable FCC
   parents explicitly labeled as geometry probes. Do not imply stability.
2. **Block geometry.** Use 48-site periodic 2 × 2 × 3 conventional FCC
   cells. Choose and freeze one common lattice constant per family after
   checking ranges of strain against the pure references. Within each
   family use two independent small displacement fields, each reused
   across every composition. Draw an independent balanced occupation for
   each alloy and field. Keep sites fixed across DFT and every model.
   That gives 60 base single points. Record distances, local environments,
   short-range order, nominal entropy, and strain. Equimolar entropy is
   perfectly confounded with count here.
3. **Challenge order and size.** Add four layered L1₀ cases (CoNi and CuPd
   at both fields), keeping cell, species counts and displacements paired
   to the random cases. Add four independently decorated 96-site
   quaternaries (two per family, 4 × 3 × 2) as size checks. These checks
   can reveal sensitivity. They cannot isolate size from a changed shape
   and sampling. An optimized SQS would need its own correlation targets,
   seeds and random comparators.
4. **Verify references.** Use one common spin-polarized PBE method,
   one potential set per element and identical numerical tolerances.
   Freeze cutoff, k-point density, smearing, spin initializations and
   SCF failure policy before inspecting errors. Reserve four tighter
   convergence repeats and four alternative magnetic starts at predefined
   anchors. Cap the proposed pilot at **76 single points** including those
   repeats, with no retries beyond the cap. If force differences exceed
   2 meV/Å on repeats or magnetic states change the sign of an inference,
   mark the affected comparison unresolved.
5. **Freeze models and loss.** Pin exact weights for CHGNet and both
   MACE-MP sizes plus MACE-MPA-0. Audit training overlap by parent, phase,
   composition and structure. Unknown exposure stays unknown. Use
   1,000 × Σ|F_model − F_DFT| / (3N) for forces in eV/Å, giving component
   MAE in meV/Å per configuration. Keep stress and energy separate. Any
   later energy comparison needs model-specific and DFT-specific elemental
   references using the same phases and volume conventions.
6. **Decide before scaling.** For each model and family, contrast every
   subset with each one-element extension within each field. Average
   edges equally at each step. Retain both field values and ranges,
   every reversal and the fixed-order controls. The 28 edges per family
   reuse configurations. Never treat them or individual atoms as independent.
   A candidate signal for follow-up requires every adjacent mean increase
   to exceed 10 meV/Å in both fields and families for that model, with
   numerical checks passing. This proposed threshold is a screening choice,
   five times the repeat tolerance. Missing cells block that verdict.
   Replicate over more independent families and occupations before
   estimating grouped uncertainty or proposing transfer to a new family.
