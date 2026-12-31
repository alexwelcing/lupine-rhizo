# A sharp floor in scalar coordinates

[PartnerFloor.lean](PartnerFloor.lean) proves a lower bound and an attaining wave for the expanded two-row energy throughout $0\leq u\leq 1$. It also proves the signs and squared bounds of the proposed square root's two eigenvalues. The [matrix proof](vif/) now uses the scalar block identity in the upstream VIF definitions. The distinction matters because a different placement of the conjugate, a different normalization, or an extra population constraint changes the problem.

## Replay

With Lean 4.35.0 on the path, run this from the directory containing the file.

```sh
lean --version
lean PartnerFloor.lean
```

A successful check exits with status zero. The proof uses the ordered commutative ring interface in Lean's core library. It requires no package downloads. To inspect the assumptions of the main result, append this command to a working copy and run Lean on that copy.

```lean
#print axioms OpenDistillationFactory.Materials.TwoRowPartner.minimum
```

The reported dependencies in Lean 4.35.0 are the standard foundational principles `propext`, `Classical.choice` and `Quot.sound`.

## What the theorem says

A channel is a row and a spin. Each ordered pair of channels has four complex amplitudes indexed by the two columns. The code stores their real and imaginary parts separately. For either component write $a,b,d,e$ in column order $00,01,10,11$. Its mass is $a^2+b^2+d^2+e^2$. Its contribution to the pair energy is

$$
F_w=-w(a^2+e^2)-2(a+e)(b+d),
\qquad
w=\begin{cases}1 & \text{same row},\\ u & \text{different rows}.\end{cases}
$$

Let $F$ be the sum of these contributions. Sum the squared moduli in each spatial row of each column over spin and the entire second orbital index to get the site populations $A,B,D,E$ in column-major order. Their total is exactly the mass of the wave. The direct energy before the factor of one half is

$$
J=A^2+B^2+D^2+E^2+2u(AB+DE).
$$

The code represents eight times the energy by $4(F+J)$. The theorem `minimum` proves that all waves of mass three satisfy

$$
4(F+J)\ \geq\ 9(1+u)-24c,\qquad c=(1+\sqrt{17})/4,
$$

and constructs a wave attaining equality. It even permits independent real and imaginary coordinates with no Hermitian symmetry. Applying the equality statement to the physical domain requires the admissibility check below.

The theorem takes the positive radical through $x\geq0$, $x^2=17$ and $4c=1+x$. It assumes a scale $r$ satisfying $8(1+c^2)r^2=3$. In the real numbers these choices exist. Use the **positive** scale for the density root. This $r$ denotes a block amplitude, distinct from the reference density in `Partner.partner_floor`.

## How the proof works

1. **Pair part.** The lemma `squares` uses unnormalized sums and differences. With $G=F_w+2c(a^2+b^2+d^2+e^2)$, its exact polynomial identity is

$$
\begin{aligned}
2cG={}&2[c(b+d)-(a+e)]^2+c(1-w)(a+e)^2\\
&+c(2c-w)(a-e)^2+2c^2(b-d)^2.
\end{aligned}
$$

All coefficients are nonnegative, since $2c^2=c+2$, $c>1$ and $w\leq1$. Summing both real components over the channel pairs proves `pair_floor`. A constant potential $v=3(1+u)/4$ adds $2v$ times the mass, so the corresponding pair floor is $2v-2c$.

2. **Direct part.** For $N=A+B+D+E$, the lemma `direct_squares` proves

$$
4J-(1+u)N^2=(1+u)(A+B-D-E)^2+2(1-u)[(A-B)^2+(D-E)^2].
$$

The lemma `charge_mass` identifies $N$ with the squared norm. Combining the bounds at mass three yields the inequality.

3. **Attainment.** The only nonzero blocks of the wave connect each channel to itself. They are all real and equal to

$$
r\begin{pmatrix}c&1\\1&c\end{pmatrix}.
$$

Each such block has $w=1$ and $a=e=cr$, $b=d=r$. It saturates the pair inequality. Every site has population $2r^2(1+c^2)=3/4$, so the direct inequality is also an equality. The lemma `witness_pauli` proves $r(c\pm1)\geq0$ and $[r(c\pm1)]^2\leq 3/4$ for $r\geq0$.

## The bridge to VIF

For a Hermitian root $s$, the squared row norm is $(s^2)_{ii}$. In the [two-row interaction](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/TwoRows.lean#L17-L23), summing the two spin densities at each site gives precisely $J$. The [pair energy lemma](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Partner.lean#L65-L100) relates the trace to the kinetic and exchange terms. Expanding the column hops gives $F$, hence $4(F+J)=8\,\mathcal M_u(s^2)$. The symmetric and antisymmetric column vectors diagonalize each witness block, yielding the two values bounded by `witness_pauli`.

**Matrix integration.** [Pair.lean](vif/Pair.lean) reindexes the trace into ordered channel pairs and uses the scalar certificate for both components. [Minimum.lean](vif/Minimum.lean) instantiates the radical and proves the attained value. [Witness.lean](vif/Witness.lean) establishes positivity, trace and the Pauli bound. The [three-electron comparison](vif/Ordering.lean) and [full occupation result](vif/Fock.lean) use a positive guide, separate from the [integer inertia check](crosscheck.md).
