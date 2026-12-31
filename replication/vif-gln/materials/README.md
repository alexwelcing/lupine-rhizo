# Which lithium path gets the fifth calculation?

**Lupine Science · Rhizo · Z1 lithium migration**

[The 23 paths](paths.csv) · [Sampling and geometry](sampling.md) · [Forces](periodic/) · [Molecular comparison](molecular/) · [Replay and sources](reproduce.md) · [Original mathematics](../README.md#where-the-count-changes)

Sinan, imagine we have enough time for five higher-fidelity calculations. Sorting 23 paths by the smallest sampled energy range puts four of the same paths on two lists. **The fifth place depends on which calculation we trust.** We used the two disputed paths to test when Rhizo can safely stop sampling. Then we took a contact from a third path into the molecular problem in your work.

Our recommendation is to **keep both disputed paths in review**. An inexpensive screen may choose the next image to compute. It needs an error bound for the quantity we actually rank before it can eliminate a path.

| Rhizo Z1 path | Chemical system | Dense GPAW range | Archived VASP range | Rank change |
|---|---|---:|---:|---:|
| 16 · `mp-760344_10_4_0_1_0` | C–Co–Li–Na–O–P | 557.2 meV | 524.4 meV | 5 → 11 |
| 26 · `mp-772542_0_2_0_0_0` | C–Li–O–Si–V | 1,131.9 meV | 246.9 meV | 13 → 3 |

Five places are an illustrative budget. These are benchmark paths across different materials. A small energy range alone cannot establish ionic conductivity, stability or synthesis priority. The [historical protocols](reproduce.md#what-the-archive-can-establish) differ in both geometry source and electronic calculation. Neither list is experimental ground truth.

## 1 · Can we identify the deciding image?

We recomputed **all five images of both paths at both sets of coordinates**, holding the periodic electronic model fixed. We used GFN1-xTB for this controlled comparison and repeated all twenty calculations at tighter settings. The two sets of points in each panel are separately zeroed. Only their ranges are compared.

![Two complete periodic profiles show how omitting the troughs in path 26 changes the ranking on the initial coordinates. The relaxed ordering survives both grids.](paths.svg)

The midpoint of path 26 **does** find the peak on the initial path. It misses the trough. Image 3 lies 193.78 meV below the lower endpoint. Sampling either omitted image of path 26 restores the full initial ordering, even if no extra point is added to path 16. An interpolation using both energies and forces still chooses the wrong path on this grid.

On the relaxed coordinates every subset that retains the endpoints favors 26 when the same subset is used for both candidates. That answer is specific to this model and these images. [Inspect the complete comparison, the failed interpolation and the different definitions of a barrier.](sampling.md)

## 2 · Can GLN tell us where to spend a calculation?

GLN gives us a precise translation rule for Fourier coefficients. We used it to follow the Li environment through a periodic cell with a frozen host. The resulting crowding score can be computed before any reference energies are known. We tested it retrospectively.

**It caught paths 0 and 14, the two largest discrepancies. It missed path 26.** In a five-path queue it recovered two of the five largest discrepancies, exactly as many as the shortest Li–Li distance did. Our [reciprocal-space and real-space checks](fourier.md) support the implementation. The sample gives us no reason to replace the simple baseline.

On path 0, Ag–F–Li, the force on the migrating ion alone hides a large host response. In the initial central image, two adjacent Li and two F account for **96.89% of the squared force norm**. We transferred coordinates between structures to test those sites directly. Moving just the four neighbors lowers the fixed-image GFN1 energy by 5.523 eV. Moving just the migrating Li lowers it by 0.00051 eV. The rest of the host couples strongly to those four sites. [See the intervention and the six failed GFN2 calculations.](periodic/)

## 3 · What would a VIF bound have to guarantee?

We took the nearest Li–F contact in that same image, followed it between the two geometries, and isolated a neutral LiF pair. We could then compare Lupine’s own field solver, the molecular partner inequality and full configuration interaction in the same finite basis.

| Isolated LiF · 1.47792 → 1.83860 Å | Longer minus shorter energy, STO-3G |
|---|---:|
| Lupine field solver · density-fitted RHF | +1.33209 eV |
| Full configuration interaction | +0.97685 eV |
| Müller minimum · numerical interval | −0.192781 to −0.192610 eV |

The Müller energy is below the CI result at **both** distances. Its change has the opposite sign. An [independent direct minimization](independent/independent.md) reproduces the reversal. The [basis and contact controls](molecular/) show where it survives and where the methods agree. The finite LiF calculation tests an electronic comparison. It does not assign an energy to a bond in the solid.

**A question for joint work.** Can we bound how much the error in a Müller comparison changes between two geometries? For this pair the change is about 1.170 eV. An absolute lower bound at each geometry leaves that change free. A useful theorem would turn the variation into a computable uncertainty on a difference, and declare the order unresolved when the uncertainty spans zero.

## External check

We tested the same questions on published calculations. [The lithium titanate archive](../benchmarks/titanate/) exposes a change at the starting endpoint. [The copper vacancy](../benchmarks/vacancy/) lets us measure a computational gain while checking the full response. Neither replaces the matched DFT test below.

## What we would calculate next

1. **Run a matched DFT comparison on 16 and 26.** Start with one fixed electronic protocol, all five indices at both geometry sources for each path, 20 single points. Check spin states, occupation settings, basis or grid, k-point convergence and failures. Keep the cell and site order pinned. Repeat the grid with a second protocol to separate geometry effects from method effects and their interaction. Preserve both endpoint contrasts, every local minimum and the sampled range.
2. **Keep the fifth place open until the target is defined.** A range over a path and an activation energy out of a particular basin answer different questions. For an interior well, validate its existence by relaxation, resolve adjacent transitions and check that the participating sites form a connected migration network. Only then use rates to compare transport.
3. **Test a stopping rule on unseen materials.** Freeze the target, image-selection policy and compute budget. Split by parent structure. Measure missed low-range paths, wasted calculations and abstentions against full matched profiles. Compare with nearest-neighbor distance and uniform sampling. [The interval code](budget.py) already handles absent bounds and ties.

These are retrospective research results on a review branch. The [protocol history](PROTOCOL.md) distinguishes pilot choices, controls and follow-ups. The [proof and film](../README.md#where-the-count-changes) address a separate finite mathematical model. No campaign status, production decision or release changes here.
