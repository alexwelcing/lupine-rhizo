# How much work can Rhizo remove from a materials calculation?

**Lupine Science · Research correspondence for Sinan Gökmen**

[Start with copper](pipeline/) · [Run the evidence](#independent-replay) · [Experiment ledger](ledger.json) · [Mathematical correspondence](../) · [Published reference studies](../benchmarks/) · [Complete research ZIP](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Lupine-VIF-GLN.zip)

**The most useful result is a failed accuracy test.** Starting from two stationary copper structures, we reduced force evaluations from 924 to 477 and median time from 4.546 to 2.647 seconds. The largest relative difference from the archived frequency factor was 1.09343 × 10⁻⁷. Our limit was 1 × 10⁻⁷. Even the original sequential method missed. We could recreate the entire discrepancy by rounding the forces before saving them.

The distinction matters for an engine that decides which simulations deserve further compute. A force calculation can be reproducible to the stored digit while a derived quantity fails its tolerance. And independent solvers can agree about a model whose physical prediction remains unreliable.

## Six questions and six decisions

| Question | Strongest observation | Decision |
|---|---|---|
| [Can both stages be faster together?](pipeline/) | Cu6 force collection through harmonic prefactor was **1.72×** faster in the ratio of medians. All four methods agreed within 1.69 × 10⁻¹¹ relative to fresh full spectra. Against the old archive the largest error was 1.09343 × 10⁻⁷, above 10⁻⁷. | **Joint criterion missed.** Keep the original result. Use full-precision references for the next test. |
| [Can overlapping force changes be recovered?](coded/) | In a disordered 499-site copper cell the reference needed 2,994 calls. Orthogonal signs needed **2,016**. A [simpler follow-up](coded/flip/) needed **1,815**. All five frames passed the raw accuracy test. | **Local test passed.** Investigate grouping further. No unique advantage established for Walsh signs. |
| [Does symmetry help against a faster comparator?](spectral/) | On two prepared 2,047-atom copper Hessians, median analysis time fell from 5.394 to **1.194 s**. The unblocked solver won all 15 rounds on 255-atom cells. | **Large-cell test passed.** Keep a small-cell alternative. |
| [Can we repair a nonlocal force?](ionic/) | A near-zero mixed response hid leakage. An initial error of 2.263 × 10⁻⁶ eV/Å² fell to 2.57 × 10⁻¹² after matching the local kernel. A phase correction with an a priori tail estimate passed a second geometry. | **Initial criterion missed.** The subsequent fixed-charge checks passed. No permission to drop electronic response. |
| [Is the nickel frequency factor credible?](nickel/) | For the same potential the factor fell **977-fold** from 255 to 863 atoms while the barrier changed by 2.59 meV. A different Ni model gives about 4.9 THz in the same small box. | **Withhold the rate.** The independent derivative and strain experiments implicate model sensitivity. |
| [Does periodic crowding improve a lithium shortlist?](lithium/) | Among 76 held-out parents, one change in 15 slots lowered the mean range by 19.54 meV. The paired interval was [−52.27, +13.20] meV. A stricter chemistry split reversed the sign. | **Do not advance the descriptor.** Both comparisons had to exclude a loss. |

The data come from different calculations. Cu5 with random offsets, stationary Cu6, and analysis-only Cu8 have different baselines. Their gains cannot be multiplied. The papers supply reference inputs and numerical targets. The timings are ours, with no claim of outperforming an original paper or achieving a production speedup.

## What the mathematics contributes

**Sinan, the question we would most like to resolve together is how a small local error changes a decision about an entire configuration.** The [finite VIF result](../energy/vif/) gives an exact ordering change in a model with known hypotheses. Our [molecular LiF comparison](../materials/molecular/) shows why controlling an energy separately at two geometries can still leave their order unresolved.

Here the observable is often a product of thousands of frequencies. Two different errors enter.

* [Removing couplings between symmetry sectors](spectral/mathematics.md) can cancel the first-order log-determinant contribution. A spectral gap still matters, particularly for the unstable saddle mode.
* [Rounding the original forces](pipeline/#how-finely-must-we-retain-force-changes) has no such cancellation guarantee. A perturbation bound tied to the gap and displacement correctly warned that preserving a force digit is a different requirement from preserving a frequency product.

The [GLN translation identity](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/ForMathlib/Analysis/Fourier/Torus.lean#L116-L136) motivates carrying a displacement through a periodic series by updating phases. For the ionic control we know the screened Coulomb kernel and can bound the omitted tail. For lithium we chose a Gaussian descriptor and evaluated its predictive value separately. Character orthogonality, sparse differences, Ewald summation, matrix inertia and eigenvalue perturbation are established methods. The two upstream research projects motivate the questions. Their theorems do not certify our atomistic simulations or provide the measured gains.

## Independent replay

Download and extract the ZIP. Open a terminal in `Lupine-VIF-GLN` with Python 3.12. Install the pinned NumPy and SciPy wheels. All verification below then runs offline. A Git checkout of the review branch also works from `replication/vif-gln`.

```sh
python -m venv ../review-env
. ../review-env/bin/activate
python -m pip install --only-binary=:all: -r requirements.txt
python -B verify.py --only experiments > ../receipt.json
python -B -m unittest discover -s experiments -t experiments -v
```

Start with `experiments.decisions` in the JSON. **`passed` means the records and checks agree.** The per-study decision `primary_met` can be false even for a valid replay. Nickel has no binary success criterion and reports null. A changed file, missing comparison, malformed record or unsuccessful verifier stops the command. Use the receipt only if the process exits successfully.

For a focused audit, use `python -B experiments/verify.py --only pipeline --deep`. Omit `--only pipeline` to run the entire set including the large dense spectra. Allow several GB of memory for Cu8. The focused command returns the experiment object directly. Use the outer command first for the full manifest check. The full mathematical handoff and optional Lean checks are described in the [parent guide](../README.md#run-the-evidence).

### What is independently recomputed?

| Experiment | Offline evidence | Additional reproduction |
|---|---|---|
| [Pipeline](pipeline/#reproduce) | All signed probe records, schedules, four analyses, accuracy and timing decisions. Deep mode diagonalizes the storage comparisons. | Generate new force records and time all four routes. |
| [Overlapping responses](coded/#reproduce) | Rebuild plans and solve selected raw force systems independently. Check complete signed residuals, all column maxima and matching matrix digests. | Re-evaluate all forces, including [alternative plans](coded/flip/). |
| [Spectra](spectral/#reproduce) | Reconstruct small matrices, exercise failure controls, recompute timing contrasts. Deep mode checks all large eigenspectra. | Repeat the timed algorithms and the separate ablation. |
| [Ionic](ionic/#reproduce) | Recompute both split calculations against full and short-range LAMMPS matrices. Recalculate the truncation bound. | Regenerate each reference matrix one displacement at a time. |
| [Nickel](nickel/) | Check stored spectra, projections, site contributions, derivative diagnostics and original inputs. | Regenerate analytical Hessians, relaxation and LAMMPS controls. |
| [Lithium](lithium/REPLAY.md) | Refit from sealed inputs, verify predictions, recompute uncertainty, selections and sensitivity. | Rebuild the inputs from LiTraj and independently check the profiles. |

The [ledger](ledger.json) records the unit of comparison, scope and digests of the locally frozen plans. Protocols and prediction seals are internal records. The public data and earlier Rhizo results were known. This is neither external registration nor independent laboratory validation. The [extension guide](METHOD.md) specifies where new evidence enters, including failures.

## The next independent test

Freeze one previously unused material family and two comparator implementations before inspecting any harmonic products. Run the same calculation from stationary structures to a frequency factor. Use a full-precision reference, a sparse factorization comparator and a structure with a deliberately broken reflection. If the symmetry test fails, record the fallback time. If the gap is too small to bound an approximation, retain full precision. Evaluate the clock, the observable and the physical stability of the result separately.

The [published copper and lithium studies](../benchmarks/) explain where the inputs came from. The original [two-minute film](../Count.mp4) introduces the finite mathematics and predates the experiments on this page.
