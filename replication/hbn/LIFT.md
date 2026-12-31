# A family of primitive cells invisible through order three

Take an aligned 4 × 4 pair from the [census](INFORMATION.md), with the same oriented triple counts and different D₃-summed counts for the four offsets $F=\{(0,0),(0,1),(0,2),(1,0)\}$. Use codes 507 versus 2034 or 5100 versus 37230. The latter uses a rotated or reflected representative of 5562. Write $s=2b-1$ for a heavy-site indicator b.

Choose any odd integer $m\ge3$. On a $4m$ by $4m$ sheet define

$$
s'(x) = s(x \bmod 4)\,t(x\bmod m), \qquad
t(y)=1-2\,\mathbf{1}_{y=0}.
$$

Use the same t for both masks. A uniformly sampled translation projects to independent uniform translations on the two factors, because 4 and m are coprime. Consequently each translated product sum in the sign variables factors into the corresponding two sums. The two new patterns agree through order three. They remain half-heavy because s has zero mean. Expanding $b'=(1+s')/2$ gives the claim for binary correlations too, including repeated offsets.

For each of the six orientations of F, all four displacements remain distinct modulo m. Exactly four translations place one of the offsets on the negative site of t. Thus the four-spin sum on this factor is $m^2-8$. All lower-order differences cancel. The binary four-site difference after summing over orientations is precisely **the original difference times $m^2-8$**. It never vanishes here. This proves inequivalence under translations and species-preserving point operations for infinitely many sizes.

A period of the product must act on both signs by the same constant factor +1 or −1. The second factor cannot change sign under translation because its mean is nonzero. It has only the trivial period. The original masks have only the trivial period modulo 4, so the lifted pair has full period in both directions. These are new primitive cells.

## Numerical challenge

This argument proves an ambiguity of a representation, with no automatic implication for a vibrational frequency. Before testing the larger cell we predict a nonzero difference exceeding 0.1 cm⁻¹ in at least one ordered in-plane frequency for each of the two pairs in each classical model at m = 3. Use a fresh 12 × 12 real-space stencil, a full mass-weighted eigensolve, and the same geometry as before. Report failures. No larger-cell PBE or heat-transport result follows.
