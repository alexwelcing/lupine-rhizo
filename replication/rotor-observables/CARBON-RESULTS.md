# Can two modes tell us which atom matters?

[Carbon plan](CARBON.md) · [First forecast](prediction.json) · [First test](carbon.json) · [Revised plan](RESPONSE.md) · [Frozen predictions](response.json) · [Full comparison](challenge.json) · [Integer checks](ranking.json)

The positive result in the [endpoint test](theory/SINAN.md) identifies two equal-frequency modes with opposite symmetry. A single heavy atom couples those modes. We used that pair to ask a new question about **the size of the gap after symmetry breaks**. The answer is specific to the force field and geometry.

The observable is the minimum separation of full ranks 29 and 30, in cm⁻¹, over $0.08\le t\le0.30$. Put ¹³C on one site in turn. Carbon 0 is the bridge carbon and carbon 3 bears the amine. The other ring gives equivalent single substitutions under the unbroken exchange. The same H/D transfer is used throughout. Only the endpoints of the complete transfer represent ordinary isotope patterns. The minimum is a property of a computational interpolation, with no claim of a directly measured gap.

## A forecast that failed

At the untagged crossing $t_*$, let $u_+,u_-$ be the two real modes, orthonormal in the unperturbed mass metric. Let a and b be the three Cartesian components of those modes at one atom. The first-order wavenumber matrix for a change of mass $\Delta M$ is $-\nu_* U^T\Delta M U/2$, with $U=[u_+,u_-]$. The mass interpolation contributes a diagonal term in this basis. Its slopes are −9.50 and +31.97 cm⁻¹ per unit t for GFN2. Retuning t cancels the diagonal separation to first order. Twice the magnitude of the off-diagonal entry gives

$$
g_{\rm linear}=\nu_* \,\delta m\,|a^Tb|.
$$

This formula is invariant to eigenvector signs. It depends on direction. At site 2 the absolute cosine of the two local displacements is 0.0498. Replacing the dot product by the product of lengths predicts 3.015 cm⁻¹. The directional prediction is 0.150 and the coupled result is 0.092. All six sites pass the [small-increment check](carbon.json) at 0.001 of the physical mass step, with a largest relative error of 0.062%. With the full ¹³C step the directional mean absolute error is 0.173, compared with 2.060 for the length product. **Both select the wrong strongest site.** This fails the criterion we set before evaluation.

The GFN2 exchange-partner check reproduces each single-site gap. Labelling both partner carbons restores parity. Four of the paired paths have a detected order reversal inside the window. A [separate, later calculation](paired.py) finds intersections for sites 0 and 3 at t ≈ 0.31252 and 0.35913, beyond the right boundary. Restoring a symmetry permits an exact intersection without pinning its location.

## A response basis for one atom at a time

We keep U and add four columns. Write $\lambda_*=\nu_*^2$. The other 76 mass-normalized modes $v_j$ at the original doublet have eigenvalues $\lambda_j$. For each of the two mass directions D, the H/D interpolation and the carbon increment, form

$$
W_D=\sum_{j\ \mathrm{outside\ the\ pair}} v_j
\frac{\lambda_*}{\lambda_j-\lambda_*}\,v_j^T D U .
$$

Differentiating the generalized eigenproblem and projecting outside the doublet gives this expression. Components inside the doublet are already in the basis. Including both response columns per direction also preserves the span under a rotation of U. We orthonormalize the six columns in the reference mass metric. For each t we now solve $V^T K V y = \lambda V^T M(t)V y$. The [two-vector control](response.py) uses U alone with the same changing mass metric. Every carbon has its own fixed six-vector space. Its construction uses a full eigensystem for each untagged model. Approximating an interior eigenvalue this way can introduce a spurious nearby level. We therefore check against the coupled Cartesian calculation.

We developed this correction after seeing the GFN2 failures. The original GFN1-A crossing was known. Its **single-carbon gaps** were reserved until after the [predictions were saved](https://github.com/alexwelcing/lupine-rhizo/commit/a80f614c775e9d8f66f3ebaf9443fa361f1b2783). GFN1 and GFN2 are related electronic models on the same molecule and each has its own optimized geometry. Neither is an experimental reference.

| Site | GFN2 two | GFN2 six | GFN2 full | GFN1 two | GFN1 six | GFN1 full |
|---:|---:|---:|---:|---:|---:|---:|
| 0 | 1.2680 | 1.0333 | 1.0322 | 3.1418 | 2.9286 | 2.9440 |
| 1 | 0.2469 | 0.2880 | 0.2883 | 0.4565 | 0.5911 | 0.5901 |
| 2 | 0.1488 | 0.0920 | 0.0918 | 0.6437 | 0.7047 | 0.7048 |
| 3 | 1.5406 | 0.9330 | 0.9288 | 5.6807 | 4.2800 | 4.2567 |
| 4 | 0.9259 | 0.9860 | 0.9861 | 1.4614 | 1.4260 | 1.4260 |
| 5 | 0.6477 | 0.6702 | 0.6703 | 1.4740 | 1.4064 | 1.4064 |
| **Mean absolute error** | **0.17149** | **0.00100** | | **0.31991** | **0.00664** | |

All searches used 221 and 441 grid points, refined sampled minima and included both boundaries. No minimum reached a boundary. These errors refer to numerical minima. Both simpler approaches also select site 3 in GFN1. The more discriminating comparisons are the errors and the rest of the order. The six-vector calculation recovers the entire ranking in both models. The maximum absolute error is 0.00420 cm⁻¹ on GFN2 and 0.02328 cm⁻¹ on GFN1. Six correlated sites do not supply six independent replications.

## What a grid might miss

After numerical scoring we asked whether a narrow minimum between grid points could reverse any rankings. [Integer inertia bounds](METHODS.md) enclose the true window minima of the rounded 78-coordinate models in the following **open intervals**, in cm⁻¹.

| Site | GFN2 | GFN1 |
|---:|---:|---:|
| 0 | (1.006, 1.035) | (2.899, 2.947) |
| 1 | (0.243, 0.291) | (0.545, 0.593) |
| 2 | (0.046, 0.095) | (0.659, 0.708) |
| 3 | (0.897, 0.932) | (4.211, 4.260) |
| 4 | (0.960, 0.990) | (1.415, 1.429) |
| 5 | (0.625, 0.673) | (1.395, 1.409) |

Every interval is disjoint from the other five within its model. The smallest clearance is 0.006 cm⁻¹, between GFN1 sites 5 and 4. The interval proof establishes order, independently of the local optimizer. The precision of the displayed numerical errors comes from the floating-point comparisons. It is not the width of an error certificate.

**Interpretation.** The symmetry argument selected the doublet and supplied a controlled way to break it. The response calculation then showed why measuring displacement magnitude alone can be misleading. The disagreement over which atom opens the largest gap survives exact checks of both finite models. A useful next design would cross the two geometries with the two electronic methods, checking residual forces before attaching a physical interpretation to a cross-evaluated Hessian.
