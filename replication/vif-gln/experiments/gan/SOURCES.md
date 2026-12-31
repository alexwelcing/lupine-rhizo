# Why gallium nitride is a useful test

Gallium nitride (GaN) introduces a binary III–V nitride with chemically distinct sublattices and directional bonds. An apparent symmetry of a point cloud may exchange Ga and N. A valid operation on the mechanical problem must preserve the periodic cell, the species, the relevant masses and constraints, and the action on Cartesian vectors.

## What is new to Rhizo

We searched the tracked text of [the preceding research revision](https://github.com/alexwelcing/lupine-rhizo/tree/2a9c497b70c3c04b7206f5334070d513080b30af) for GaN, Ga–N and N–Ga element pairs, gallium nitride and stoichiometric variants. The [potential catalog](https://github.com/alexwelcing/lupine-rhizo/blob/2a9c497b70c3c04b7206f5334070d513080b30af/gcp/nist_ipr/index/master_index.json) already listed the Nord model. The earlier [lithium inventory](https://github.com/alexwelcing/lupine-rhizo/blob/2a9c497b70c3c04b7206f5334070d513080b30af/replication/vif-gln/experiments/lithium/data/inventory.json) includes gallium oxides. None of its six Ga-bearing chemical systems contains nitrogen. We found no earlier targeted GaN evaluation in the GLN/VIF benchmark series. That scope excludes claims about unpublished work or every binary archive.

## Which potential

[Nord, Albe, Erhart and Nordlund (2003)](https://doi.org/10.1088/0953-8984/15/32/324) fitted an analytical bond-order potential using structural and energetic data from experiments and electronic-structure calculations. We use the [LAMMPS GaN.tersoff table](https://github.com/lammps/lammps/blob/stable_22Jul2025_update4/potentials/GaN.tersoff) with the unshifted Tersoff form in metal units. The wheel and tagged upstream file have identical Git blob IDs.

| Identifier | Value |
|---|---|
| LAMMPS Python wheel | `2025.7.22.4.0` |
| Upstream Git blob | `2e04e4523fb3cab8ec58b126c7673932082bff0e` |
| SHA-256 of the model bytes | `d8319a826216f562e653696ab08aece9072c35429f6e2ec138ec34d6e27dccd3` |

**The exact file matters.** The [NIST implementation](https://www.ctcms.nist.gov/potentials/entry/2003--Nord-J-Albe-K-Erhart-P-Nordlund-K--Ga-N/) stores several derived parameters at higher precision. For example, the Ga–N two-body coefficient $A$ is 6136.44 eV in LAMMPS and 6136.436731930555 eV in the NIST file. Substituting this table would change the numerical reference.

The [interaction definition](https://github.com/lammps/lammps/blob/stable_22Jul2025_update4/doc/src/pair_tersoff.rst#L47-L79) gives a maximum neighborhood radius $\max(R+D)=3.10$ Å across the eight ordered triplets. This radius limits each center's energy term. Two neighbors of the same center can still couple through the angular and bond-order terms. A safe sparsity pattern includes those two-hop couplings and allows for any cutoff crossings within the displacement stencil. Bond order can couple directions even at fixed coordination.

The potential omits explicit long-range electrostatics. Agreement within this model does not validate polar phonon splitting, electronic response or experimental accuracy. A deformation away from equilibrium tests the local curvature of the specified structure. A negative mode on such a frame alone cannot establish a phase transition.

## Crystal conventions

* [Wurtzite, B4](https://aflow.org/p/AB_hP4_186_b_b-001/) has space group $P6_3mc$ (186). In a hexagonal basis with basal angle 120°, one convention places Ga at $(0,0,0)$ and $(1/3,2/3,1/2)$ and offsets the N partners by $u$ along the fractional c axis. The opposite polarity uses $-u$. The ideal tetrahedron has $c/a=\sqrt{8/3}$ and $u=3/8$. Real GaN has an internal coordinate that can vary independently. See [Schulz and Thiemann's crystal refinement](https://doi.org/10.1016/0038-1098%2877%2990959-0).
* [Zincblende, B3](https://aflow.org/p/AB_cF8_216_a_c-001/) has space group $F\bar{4}3m$ (216). In cubic coordinates, start with fcc Ga and translate a copy by $(1/4,1/4,1/4)$ for N. The conventional cubic cell has eight sites. Its nearest-neighbor distance is $a\sqrt{3}/4$.

Both structures lack inversion symmetry. The two sets of coordinates describe reference conventions. The experiment's actual geometry, boundary conditions and perturbations determine which operations remain admissible.
