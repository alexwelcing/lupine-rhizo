# How many isotope exchanges erase a motif?

[Lean proof](Attenuation.lean) · [Axiom report](axioms.txt) · [Mask check](premises.py) · [Physical interpretation](../spectra/ATTENUATION.md)

Exchanging one randomly chosen heavy boron and one light boron leaves **3/16** of the original four-site contrast in the ensemble mean. Forcing exactly two exchanges reverses its sign, with multiplier **−11/392**. These coefficients hold for the two matched hBN pairs under uniform sampling in each shell. They are properties of the sampling law. They do not predict thermal conductivity.

## Finite proof

Choose a motif on a set $S$ of $j$ distinct sites. The remaining sites form $T$. A reference pattern has $n$ heavy and $n$ light sites. Let $m=n-j$ with $j\le n$. A *context* is a placement of the pattern in the frame of the motif. For this study use all translations and all six species-preserving point operations. Count contexts with multiplicity, including those yielding the same pattern.

For a family of contexts $p$ define $F_p(S)$ as the number with all sites in $S$ heavy. Suppose $F_p(U)=F_q(U)$ for every proper subset of $S$. This assumption can be weaker than equality of all lower-order statistics across the whole cell.

Choose a perturbed heavy set $Y$ of size $n$ with unnormalized weight $z^k$, where $k$ counts the originally light sites in $Y$. For $0\le z\le 1$ this is a nonnegative sampling law with normalization $Z_n(z)=\sum_k {n\choose k}^2 z^k$. Lean proves the identities using finite sums and ordinary polynomials, without an independence approximation.

1. **Count the completions.** For the motif to contribute, all sites in $S$ must finish heavy. Choose the remaining $m$ heavy sites from $T$. In one context with $r$ originally heavy sites in $S$, the numbers of originally heavy and light sites outside are $m+j-r$ and $m+r$. These equalities are the two premises of `Balanced`. Each newly heavy site contributes $z$. An auxiliary indeterminate $X$ marks a selected site outside the support. The coefficient of $X^m$ counts the permitted completions.
2. **Cancel lower orders.** The coefficient extractor in `completion_identity` acts on

$$
(1+zX)^m(1+X)^m\prod_{i\in S}\big[z(1+X)+(1-z)p_i\big],
$$

where $p_i$ is the original bit in this context. A heavy bit gives $1+zX$ and a light bit gives $z(1+X)$. The powerset expansion in `grouped` exposes the sums $F_p(U)$. The matched proper subsets cancel, leaving only the full support. The theorem `normalized` gives the difference in expected motif sums

$$
\frac{(1-z)^j Z_m(z)}{Z_{m+j}(z)}[F_p(S)-F_q(S)].
$$

3. **Select a shell.** The theorem `fixed_shell` takes $z$ itself to be a polynomial indeterminate and extracts the coefficient for exactly $k$ exchanges. The raw difference is multiplied by $[z^k]\,(1-z)^j Z_m(z)$. Divide by $\binom{n}{k}^2$ for a mean in that shell. For $j=m=4$, `hbn_coefficients` verifies the nine signed numerators $(1,12,-22,-36,90,-36,-22,12,1)$ in the Lean kernel. The theorem `hbn_mean_contrasts` checks the first two nontrivial fractions.
4. **Allow nonlinear readouts.** If the matched counts cover *every* subset of the cell of size less than $j$, `radial_divides` proves divisibility by $(1-z)^j$ of any weighted sum of the context-summed differences over final sets of size $n$. Use the polynomial ring for a root-multiplicity statement. For a readout invariant under the context permutations, changing variables in each sum simply repeats the same value once per context. The normalization is nonzero at $z=1$. This explains at least fourth-order suppression near complete mixing for invariant readouts of these pairs. An arbitrary readout of one fixed, registered orientation need not be invariant.

## Which facts come from the hBN cells?

The standalone [premise check](premises.py) constructs site maps with elementary integer arithmetic. For each pair it checks all $1+16+120+560=697$ subsets of size below four across 96 contexts. It also counts all $\binom{12}{4}=495$ completions of the motif $S=\{0,1,2,4\}$ per context. The signed contrasts in the table use the first mask minus the second.

| Masks | Original | One exchange, raw | Two exchanges, raw |
|---|---:|---:|---:|
| 507 and 2034 | −3 | −36 | 66 |
| 5100 and 37230 | 1 | 12 | −22 |

The script checks all nine shell identities. [The separate calculation](../spectra/spectral.py) uses full-cell enumeration. Lean proves the conditional identities for arbitrary finite families. Supplying the physical partition of sites, the symmetry operations and the numerical mask checks remains outside the proof. The conversion from the orbit-summed law to one registered pattern for invariant observables uses the elementary reindexing above. The analytic change of variable from $z$ to a mean defect fraction, spectroscopy and force-model accuracy are also separate questions.

## Replay

Run `python -B premises.py` with Python 3.10 or later. No third-party Python packages are needed. The formal source uses Mathlib alone. For a new Lean setup follow the [pinned Lake environment instructions](../../hbn/theory/README.md#independent-replay). With Lean 4.35.0 and Mathlib revision `56a005855ea17e0b0958f73ec801ae140b0a1679`, set `study` to the absolute path of **this** directory and run from the Lake project root.

```sh
set -eu
test "$(git -C .lake/packages/mathlib rev-parse HEAD)" = 56a005855ea17e0b0958f73ec801ae140b0a1679
out=$(mktemp)
lake env lean -j1 "$study/Attenuation.lean" > "$out"
diff -u "$study/axioms.txt" "$out"
```

A matching report lists only `propext`, `Classical.choice` and `Quot.sound` for each query. The proof uses no external numerical oracle.
