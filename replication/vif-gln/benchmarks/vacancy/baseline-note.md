## Can better single-site directions save more force calls?

For these twelve geometries the automatic diagonal Phonopy stencil attains a lower bound within a specified class. Consider centered differences with one atom displaced per force call, using only crystal symmetry to transport that probe and its response to equivalent sites and directions. Require the available centered probes to span all three Cartesian directions at every site. This comparison excludes multi-site displacements, extra physical constraints on the force constants and estimators that recover only some modes.

Take one representative of each orbit of atoms. Let $H$ be the subgroup of rotations of space-group operations fixing that site modulo a lattice vector. In this cubic convention they act directly on the Cartesian displacement. Group averaging gives the orthogonal projection

$$P_H=|H|^{-1}\sum_{R\in H}R,\qquad f=\mathrm{tr}\,P_H=\dim\mathrm{Fix}(H).$$

Every displacement in the orbit of $v$ projects to the same vector $P_Hv$. Consequently a spanning stencil requires at least $f$ independent projected directions. Any operation generating $-v$ from $v$ forces $P_Hv=0$. Each independent nonzero projected direction therefore requires both signs to be sampled explicitly, even allowing all equivalent sites. A site with $f=0$ still requires at least one sample. Summing $\max(1,2f)$ over inequivalent atoms gives the bound.

For the 2,047-atom Cu cell the numbers of inequivalent sites with $f=0,1,2,3$ are respectively $(3,26,36,19)$ at the minimum and $(1,15,112,196)$ at the saddle. The bounds are 313 and 1,655 displaced cells. Phonopy attains both. We also check the directional span and the availability of both signs under each stabilizer. Reducing force calls further requires changing the permitted operation, for instance displacing several sufficiently separated atoms in a single calculation.

## Can a batch contain three probes here?

For independent decoding by **disjoint conservative support balls**, the answer is no. Let $L=28.92$ Å be the cubic period. For any three sites, project their coordinates onto one periodic axis. The three shortest pairwise arc lengths $d_1,d_2,d_3$ sum to at most $L$, since each is at most the corresponding consecutive gap around the circle. Each is also at most $L/2$. Thus

$$\sum_{j=1}^3 d_j^2\le (L/2)\sum_{j=1}^3d_j\le L^2/2.$$

After summing over all three axes, the three squared pairwise minimum-image distances sum to at most $3L^2/2$. At least one pair is separated by at most $L/\sqrt{2}$, about 20.45 Å. The conservative support test requires over 22.03 Å between every pair. Thus at most two permitted probes fit in a force call.

The minimum and saddle are separate geometries. Under these restrictions the number of displaced calls is at least $\lceil313/2\rceil+\lceil1655/2\rceil=985$. The actual scheduling uses 157 and 828 batches respectively, with one singleton at each geometry. Adding the common undisplaced reference at each geometry brings the counts to **987 versus 1,970**. The proof concerns this stencil class, the stated support test and a reusable reference for each geometry. Adaptive support sets, coupled decoding and other targets could change the attainable cost.
