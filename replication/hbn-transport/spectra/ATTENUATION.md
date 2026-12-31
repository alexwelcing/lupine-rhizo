# Why order-four contrasts disappear so quickly

[Code](spectral.py) · [Finite checks](spectral.json) · [Earlier moment argument](../../hbn/SCIENCE.md)

This post hoc derivation explains one of the disorder models. It is an instance of the spectral decomposition of radial kernels on a fixed-cardinality Boolean slice (the Johnson association scheme). We derive the coefficient directly to expose the physical assumptions. A [Lean derivation](../theory/README.md) proves the finite motif and shell identities and divisibility for the orbit-summed law. The coordinate change and physical interpretation are separate. No priority claim is made.

## A general attenuation law

Suppose $n$ of $2n$ sites are heavy. In two reference cells $A,B$ the sums of every translated product of up to $j-1$ site indicators agree. Let $f$ be any translation-invariant polynomial observable of degree at most $j\le n$. A local motif count qualifies after summing over translations. The trace of the $j$-th power of the dynamical matrix also qualifies if inverse masses depend affinely on the indicators and the underlying stiffness is translation invariant and independent of isotope placement.

For each reference, assign a perturbed cell probability proportional to $z^k$, where $k$ is the number of heavy sites changed to light and the same number change in reverse. Use $0\le z\le1$ and define

$$
Z_n(z)=\sum_{k=0}^n {n\choose k}^2 z^k.
$$

Then the expected difference between the two ensembles is

$$
\mathbb E_A f - \mathbb E_B f
= \frac{(1-z)^j Z_{n-j}(z)}{Z_n(z)}\,[f(A)-f(B)].
$$

In a particular shell with exactly $k$ exchanges the multiplier is the coefficient of $z^k$ in the numerator divided by $\binom nk^2$. Conditional draws are uniform in that shell.

### Proof

On binary inputs, reduce every monomial to distinct sites. Because $f$ is invariant, we can average its expansion over translations. Take a product of $j$ perturbed indicators on a fixed support $S$, of which $r$ were heavy originally. The probability that all $j$ end up heavy depends only on $r$. In shell $k$ the probability is

$$
\frac{\binom{n-k}{r}}{\binom nr}
\frac{\binom{k}{j-r}}{\binom n{j-r}}.
$$

The conditional expectation is a multilinear polynomial in the original indicators on $S$. Its top coefficient is the alternating sum of those probabilities with weights $(-1)^{j-r}\binom jr$ by inclusion-exclusion. Averaging over translations cancels every lower-degree term between the reference cells. The top coefficient therefore multiplies the entire original difference.

To evaluate the numerator over shells, let $u$ count the excess of added heavy sites over removed heavy sites. Force every site in $S$ to finish heavy. For each of its originally light sites this contributes a factor $zu$, and originally heavy sites in $S$ contribute 1. Each remaining light site may add a heavy site, contributing $1+zu$, and each remaining heavy site may lose one, contributing $1+u^{-1}$. Extract the constant term in $u$ to require equal numbers of additions and removals. The inclusion-exclusion sum becomes

$$
[u^0]\,(1+zu)^{n-j}(1+u^{-1})^{n-j}
\big[(1+zu)-zu(1+u^{-1})\big]^j
=(1-z)^j Z_{n-j}(z).
$$

The same argument applies to lower-degree products with their actual support size. Their differences are zero by hypothesis.

## Applying it to the hBN pairs

Here $n=8$ and $j=4$. The shell numerators are $(1,12,-22,-36,90,-36,-22,12,1)$. One forced exchange preserves $12/64=3/16$ of the four-site contrast. Exactly two exchanges reverse it to $-22/784=-11/392$. The distribution over exchange counts matters. For the maximum-entropy model the retained fraction at 5%, 10% and 20% expected misplacement is 69.62%, 44.67% and 14.11%. Independently flipping each site with probability $p$ instead gives $(1-2p)^4$, since the conditional mean indicator is affine with slope $1-2p$ and the draws then factor.

[spectral.py](spectral.py) evaluates both formulas for the shell coefficients in rational arithmetic and independently checks the resulting four-site motif differences over all 12,870 cells. The numerical checks for small $n$ in [the tests](test_spectral.py) enumerate products of indicator differences.

## What survives for a nonlinear spectrum?

A ranked frequency or broadened oscillator weight can depend on higher orders. The fourth-order multiplier above need not be its full answer. Still, for **any** translation-invariant scalar readout of the finite cell, the expected difference under this radial disorder model vanishes at least as fast as $(1-z)^4$ near complete mixing. To see this, expand the unnormalized weight for a candidate mask $Y$ in powers of $1-z$ using $k=n-|A\cap Y|$. The coefficient of degree $d$ is $(-1)^d\binom{k}{d}$, a polynomial of degree at most $d$ in the indicators of $A$. Summing against an invariant readout of $Y$ makes the coefficient translation invariant. The coefficients through degree three cancel. $Z_n(1)>0$, so division leaves the order of vanishing unchanged. Since $d\mathbb{E}[k]/d\log z$ is the positive variance at $z=1$, this is also at least fourth-order suppression in $1/2-p$ near uniform mixing.

For the 157 species-preserving symmetry classes, the integer shell differences for every class have zero coefficients of degrees 0 through 3 in $1-z$. The fourth coefficient is nonzero for 86 classes in A and 78 classes in B. This checks the suppression law for any linear combination of those class indicators, including an ensemble spectrum at a fixed wavenumber. The half-integrated absolute difference of ensemble spectra inherits the upper scaling. It does not imply that the mean of absolute differences between noisy specimens goes to zero.

Local-error preferences, correlated domains, occupancy-dependent stiffness and a measurement tied to one registered mirror require separate analysis. In particular, the law for fourth-degree observables is not a formula for thermal conductivity.
