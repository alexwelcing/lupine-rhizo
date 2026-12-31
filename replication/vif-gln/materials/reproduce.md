# Reproduce the lithium study

[Read the findings](README.md) · [Protocol history](PROTOCOL.md) · [Review assignments](../REVIEW.md) · [Method and licensing](#sources-and-terms)

## Offline review

From the extracted Lupine-VIF-GLN directory use Python 3.12. Keep output outside the evidence folder.

```sh
python -m venv ../review-env
. ../review-env/bin/activate
python -m pip install -r requirements.txt
python -B verify.py --only materials > ../lithium.json
```

The outer command checks the package manifest. A successful receipt contains `passed: true` and a `materials` object. To inspect this section without the rest of the package, run `python -B verify.py` inside `materials`. That command checks the science records directly and omits the outer manifest. After installing NumPy and SciPy neither command needs a network connection.

| Receipt section | What is computed on replay |
|---|---|
| `panel`, `controls` | Rebuild [paths.csv](paths.csv), the two queues and rank comparisons. Check the Fourier translation, rewrapping, permutation and direct Gaussian sums. |
| `shortlist`, `definitions` | Recalculate the fifth-place exchange and the response to range versus endpoint definitions. Check ties and missing intervals. |
| `fixed` | Reconstruct endpoint contrasts, force norms and site diagnostics from the saved energy and force records. Verify all SCF outcomes. |
| `extensions` | Check structure digests. Calculate fixed-site transfer effects, complete path ranges, endpoint contrasts, projected-force interpolation, all common endpoint subsets and the 16 independent grid choices. Rebuild [the figure](paths.svg). |
| `molecular` | Check geometry and electron count. Diagonalize 16 partner operators and reevaluate feasible densities from saved integrals. Test rotations, corrupted inputs and metadata. Cross-check the independent result against the intervals. |

The lightweight replay uses the stored single-point energies, CI diagnostics and independent run record. It cannot regenerate an electronic wave function, CI vector or coupled-cluster amplitudes. The scripts below perform new electronic calculations. The six GFN2 failures are part of the evidence.

## Fresh calculations

From `materials` in a separate Python 3.12 environment use the [electronic dependencies](requirements.txt). Use a new output directory each time. Periodic single points can take substantial CPU time. Preserve new failures even if the rest of the panel converges.

```sh
python -m pip install -r requirements.txt
mkdir ../../fresh
out=../../fresh
python -B molecular/generate.py "$out/molecular"
python -B independent/independent.py > "$out/independent.json"
python -B periodic/calculate.py --out "$out/results.json"
python -B periodic/verify.py --compare "$out/results.json"
python -B periodic/swap.py "$out/transfers.json"
for path in 16 26
do
    python -B periodic/shortlist.py "$path" "$out/candidate$path.json"
    python -B periodic/shortlist.py "$path" "$out/tight$path.json" --accuracy .01
done
for path in 0 16 26
do
    python -B periodic/complete.py "$path" "$out/extra$path.json"
done
```

To audit fresh results, copy the study folder to a separate location. Replace only the generated result files in that copy. The files in `fresh/molecular` go in `molecular/results`, `independent.json` goes to `independent/result.json` and the remaining JSON files go to `periodic`. Run `python -B verify.py` inside that copy. Changing the grid results enough to alter the displayed rounding will trigger the figure comparison. Retain the fresh record if it differs. Raw optimization iterates, orbital signs and last digits need not agree across machines.

## What the archive can establish

We used the [Rhizo source tree](https://github.com/alexwelcing/lupine-rhizo/tree/6a9620fab50ad8ee44d9545e7f0c64c827cffbaf) for two immutable inputs. [extract.py](extract.py) checks SHA-256 for the [union campaign](https://github.com/alexwelcing/lupine-rhizo/blob/6a9620fab50ad8ee44d9545e7f0c64c827cffbaf/data/candidates/z1-union-campaign.json) and [locked paths](https://github.com/alexwelcing/lupine-rhizo/blob/6a9620fab50ad8ee44d9545e7f0c64c827cffbaf/data/candidates/z1_nebdft2k_barriers.lock.json). It preserves the 23 active paths, their complete guidance records and the seven deferred indices. The local [inputs](inputs.json) contain no results from the disjoint replication panel.

* [The builder](https://github.com/alexwelcing/lupine-rhizo/blob/6a9620fab50ad8ee44d9545e7f0c64c827cffbaf/tools/build_z1_barrier_panel.py#L92-L119) pairs **initial** input coordinates with an energy range over the **relaxed** LiTraj profile. It keeps relaxed coordinates at two endpoints and the index of the maximum.
* [The union runner](https://github.com/alexwelcing/lupine-rhizo/blob/6a9620fab50ad8ee44d9545e7f0c64c827cffbaf/gcp/sparse-dft-pilot/union_pilot.py#L489-L522) loads initial coordinates for new anchors. It also reuses checkpoints. [The scoring code](https://github.com/alexwelcing/lupine-rhizo/blob/6a9620fab50ad8ee44d9545e7f0c64c827cffbaf/gcp/sparse-dft-pilot/union_pilot.py#L576-L596) computes maximum minus minimum. The public summary does not expose a per-anchor coordinate receipt for every historical GPAW job. We audited the design and recorded outputs, without independently reconstructing each execution.
* The [historical interpretation](https://github.com/alexwelcing/lupine-rhizo/blob/6a9620fab50ad8ee44d9545e7f0c64c827cffbaf/docs/analysis/t1-wander-mechanism.md) reports a small electronic gap and calls image 0 the basin in both calculations on path 0. The archived VASP profile actually reaches its minimum at **6**, 0.08175 meV below 0. This small difference cannot explain the 4.21226 eV range gap. Different geometry sources prevent isolating an electronic cause from this comparison. The [campaign verdict](https://github.com/alexwelcing/lupine-rhizo/blob/6a9620fab50ad8ee44d9545e7f0c64c827cffbaf/docs/analysis/z1-union-campaign-verdict.md) remains a same-engine consistency check.
* [supplement.py](supplement.py) verifies the published archive against the digest pinned in the locked paths. For 0, 16 and 26 only, it checks every initial frame, each relaxed energy and every overlapping relaxed geometry. It exports [eight missing relaxed frames](extra.json). Indices provide correspondence between sequences. They do not guarantee equal arclength or identical physical transition states.

To recreate both extracts supply the pinned Rhizo checkout and the original [nebDFT2k archive](https://bs3u.obs.ru-moscow-1.hc.sbercloud.ru/litraj/nebDFT2k.zip).

```sh
python -B extract.py "$RHIZO_ROOT" | cmp - inputs.json
python -B supplement.py "$LITRAJ_ARCHIVE" | cmp - extra.json
```

## Sources and terms

* LiTraj [paper](https://doi.org/10.1038/s41524-025-01571-z) and [source](https://github.com/AIRI-Institute/LiTraj/tree/c3ca5c2afbc13ffc823306f546dcee24486ade2a). [MIT notice](LICENSE-LiTraj), AI Research and Skoltech. Underlying [Materials Project](https://materialsproject.org/) structures are attributed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) as recorded in the source lock. We selected paths and frames, represented cells and Cartesian coordinates in JSON, and derived displacements, ranges, artificial coordinate mixtures and isolated contacts. The original authors did not supply these analyses.
* The [field solver](molecular/fields.py) is an unmodified copy of [Lupine’s finite-molecule implementation](https://github.com/alexwelcing/lupine-rhizo/blob/6a9620fab50ad8ee44d9545e7f0c64c827cffbaf/python/lupine_distill/fields.py) under its [MIT license](molecular/LICENSE). We call its private molecule, neutral-atom and electronic-solve functions solely to reproduce the field energy. No server runs. See [Lupi field documentation](https://github.com/alexwelcing/lupine-rhizo/blob/6a9620fab50ad8ee44d9545e7f0c64c827cffbaf/docs/molecular-fields.md).
* [PySCF](https://pyscf.org/) supplies the molecular integrals and reference solvers. [Periodic settings and literature](periodic/) describe ASE, tblite, numerical conventions and model limitations. The molecular and periodic programs use their respective Hartree conversion constants and compare differences only within a method.
* [GLN translation rule](fourier.md) · [VIF partner argument](molecular/) · [Upstream versions, attribution and the finite proof](../sources.md). The applications here are independent numerical experiments. No endorsement is implied.
