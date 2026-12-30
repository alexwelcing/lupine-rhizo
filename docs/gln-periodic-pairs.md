# Checking periodic pairs from Lean to an i-PI force reply

A change of lattice basis once moved a 1.25 Å copper contact outside the search window. The 1.0.0 driver reported about 16.05 Å and returned zero force. A second failure arose when rotation and rounding moved a carbon pair across the 1.45 Å floor. A third appeared when a copper pair crossed the contact-score threshold and the active calculation changed energy models.

The 1.1.0 driver addresses these failures. This follow-up adds independent checks at the mathematical, numerical and protocol levels. The [upstream GLN project](https://github.com/constantterm/gln/tree/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474) contributes a way to separate statements from proofs, a linear-map identity and Fourier analysis for periodic Gaussians. The driver uses local Rust implementations. Running it requires neither a GLN checkout nor a Lean runtime.

## Run the checks

Use the repository root. For just the numerical audit, build the operator CLI from this revision. The 1.1.0 download predates the new subcommand.

```sh
cargo build --locked --manifest-path distill/Cargo.toml --bin lupinectl
ctl=distill/target/debug/lupinectl
"$ctl" gln-check
"$ctl" gln-check --input distill/tests/fixtures/gln-skew.extxyz --frame 1 --output pair.json
```

The first command runs three displacements in each of two boxes. The second adds the closest pair in frame 1 of the two-frame example. In the desktop open **Ledger & Proofs → Colophon → Methods and sources** for the unrotated skew-2 control. Its numbers are computed locally when the page first opens. The CLI also rotates that case, reports the larger error for each comparison and checks convergence.

For the complete check on a Unix host use Rust, Python 3.11 or newer, the [project Lean toolchain](../lean-spec/lean-toolchain) and `just gln-check`. With dependencies installed, the tests themselves need no external service. The steps can also run separately.

```sh
python3 tools/check_gln_sources.py
sh lean-spec/scripts/check_periodic_pair.sh
cargo test --locked --manifest-path distill/Cargo.toml -p lupine-atomistic --lib fourier::
cargo test --locked --manifest-path distill/Cargo.toml --bin lupinectl gln_check::
python3 tools/check_gln_ipi.py --binary "$ctl" > ipi.json
```

To compare releases, use the last command with an extracted Linux musl binary and a different output path for each version. The driver test needs only Python's standard library, the executable and temporary Unix sockets. It starts a fresh process for each first-frame control and keeps one process per continuous trajectory. It exits 0 on success, 1 for completed checks with a failing result and 2 for transport, malformed protocol or execution errors. The report includes the executable SHA-256. Older binaries also fail audit checks for fields they never emitted. Look at the measured distance, route and work errors separately.

## What GLN contributes

[The source lock](../tools/gln-sources.json) records upstream hashes, declaration names, local uses and license. No upstream Lean module is linked into Lupine. The lock test checks local references and rejects mutated examples. To compare the pinned bytes, explicitly select a local checkout or fetch them over HTTPS.

```sh
python3 tools/check_gln_sources.py --source-root ../gln
python3 tools/check_gln_sources.py --fetch
```

These commands read source files without executing them. A hash match confirms provenance. It cannot validate a theorem, its physical assumptions or a floating-point implementation.

| GLN reference | Application here | Limit |
| --- | --- | --- |
| [Comparator contract](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/comparator.json) | Compile the Lean challenge and solution separately. Type-check the solution against the claim and reject unexpected axioms. | Uses the local Lean kernel and a focused script. No claim of independent full-project replay. |
| [Application of an integer linear combination](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/GaussianModel/Foundations/LinearAlgebra/Basic.lean#L7-L36) | Move a fixed image offset through a rotation. Prove cancellation of common translation and preservation of squared length separately. | The chosen offset must rotate with the cell. |
| [Lattice Poisson summation](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/ForMathlib/Analysis/Fourier/LatticePoissonSummation.lean#L208-L214) | Compute the same periodic energy in the original and dual cells. | The identity concerns infinite sums. A finite window needs convergence checks. |
| [Standard Gaussian transform](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/ForMathlib/Analysis/Fourier/Poisson.lean#L47-L53) | Rescale the width, frequency and volume. Compare analytic forces against a separate finite difference. | The Gaussian is a synthetic control. It gives no accuracy guarantee for a material, MLIP or electrostatic model. |

No result depends on the status of GLN's central number-theory claims. Retain the pinned revision until an upgrade has been reviewed against the exact statements and local checks.

## Exact geometry and switching

The [challenge](../lean-spec/OpenDistillationFactory/Materials/Computation/PeriodicPair/Challenge.lean) and [solution](../lean-spec/OpenDistillationFactory/Materials/Computation/PeriodicPair/Solution.lean) use integers in quarter ångströms and rational numbers. The two sheared families cover every integer shear in the stated forms. They have minimum squared separation 25 in the scaled units, giving 1.25 Å. The rotated edge check uses a planar 3-4-5 rotation and any common translation. It assumes a fixed image. It does not choose between tied images.

The normalized switch is `s(t) = 10t³ − 15t⁴ + 6t⁵`. For inner and outer energies A and B, the blend is `(1 − s)A + sB`. The radial derivative includes the term `s′(B − A)`. Lean checks that the value and first two derivatives at either endpoint match the corresponding input for the supplied derivative data. This property of the blend alone cannot prevent a discontinuity if routing changes the active model. The protocol tests cover that failure separately.

The focused script rebuilds fresh objects in a temporary directory. It permits only `propext`, `Classical.choice` and `Quot.sound`. The project build also imports the solution. No previously recorded evidence, model status or promotion decision changes when these checks pass.

## Reading the Gaussian report

In the [shared Rust code](../distill/crates/lupine-atomistic/src/fourier.rs), H has Cartesian lattice vectors as **rows** in Å. For row displacement x, image index n and frequency index m, define

```text
r = x + n H                 k = 2π m H⁻ᵀ
g = exp(−|r|² / (2σ²))      w = (2πσ²)^(3/2) exp(−σ²|k|² / 2) / |det H|
E_direct = Σ g              E_dual = Σ w cos(k · x)
F_direct = Σ r g / σ²       F_dual = Σ k w sin(k · x)
```

Each energy has a 1 eV prefactor. Force is the negative gradient in x. The dual sum includes the zero mode. A cubic matrix hides a missing transpose. A deliberate transpose error in the skew regression changes both energy and force. The central difference uses perturbed direct energies and compares against the reciprocal force.

The JSON schema is `dev.lupine.periodic-gaussian/v1`. The width is 1.2 Å. The six reference cases use cutoff 9. For the selected local pair, the default is 16. At cutoff N each sum has (2N+1)³ terms. The limit of 64 bounds cost. A larger window can be expensive.

| Field | Check | Acceptance |
| --- | --- | --- |
| `agreement` | Maximum absolute discrepancy between direct and reciprocal calculations across both orientations | ≤ 10⁻¹¹ eV and ≤ 10⁻¹¹ eV/Å |
| `agreement.finite_difference_ev_per_a` | Largest force component error against the central difference | ≤ 10⁻⁸ eV/Å |
| `cutoff_change` | Larger change in either representation from N−1 to N | Same energy and force limits |
| `rotation` | Energy invariance and force covariance for a rotated cell and displacement | Same energy and force limits |
| `closest_distance_rotation_error_a` | Recompute the selected frame's closest distance after rotation | ≤ 10⁻¹⁰ Å |

A failed numerical check prints the report and exits nonzero. Inspect the failing field. If a large cell needs more frequencies, repeat with `--cutoff 24` or higher and retain the first result. Persistent disagreement can indicate a unit, phase, transpose or sign error. Agreement at adjacent cutoffs is empirical and supplies no rigorous tail bound. Zero errors can reflect underflow or rounding.

The input path uses the standard file parser, which loads the file and stores cell and position components in FP32. Frame numbering starts at zero. Use an explicit, fully periodic cell with at least two distinct sites. The check uses one minimum-image displacement as the synthetic test point. It does not compare the file's physical forces, evaluate a full trajectory or recover lost precision. For wire precision use the i-PI check.

The scalar report omits paths, comments, coordinates and raw force vectors. It carries a content hash, which can identify a known input. Keep it local when the input is sensitive. On Unix `--output` writes atomically with mode 0600. Choose a different path for each run. An invalid structure or command can stop before a new report is written, so always check the exit status.

## The i-PI gate

The [independent Python integrator](../tools/check_gln_ipi.py) exchanges i-PI packets in Bohr and Hartree. It checks the schema, margins, evaluator, policy route and actual force reply.

- **Geometry** covers 13 cases. Equivalent shears retain a contact below the floor. Carbon pairs bracket the threshold. Where the box permits a single-image pair, the runner checks energy, net force, force rotation and virial transformation. The small 4 × 3 × 4 Å box tests geometry only because the potential cutoff exceeds half its shortest period.
- **Work** uses 12 intervals below, across and above the copper proxy threshold. With atom 1 fixed, the residual is ΔE plus the trapezoidal work of the force on atom 2. As the half-width h shrinks, the allowed error decreases as h³ down to a numerical floor.
- **Blend endpoints** use one-sided, second-order differences at both ends of the copper Morse/ZBL blend. At a step of 10⁻⁵ Å, each energy slope must reproduce the negative force within 10⁻⁵ eV/Å and the two force slopes must agree within 10⁻⁴ eV/Å². These radii differ from the routing threshold.
- **Dynamics** uses an isolated copper dimer and velocity Verlet without a thermostat for 6.4 fs at both 0.1 and 0.05 fs. Both trajectories must cross the policy threshold. The finer run must stay within 0.02 meV of its initial energy and reduce the peak excursion by at least a factor of three.

The engine and desktop CI jobs compile the shared code. The verification workflow keeps reports for synthetic cases only. The Lean workflow checks the exact statements separately. Passing these jobs supports the tested conventions, numerical consistency and routing behavior. A production model still needs its own reference energies, forces, stresses, timestep study and checks on representative trajectories. No speedup follows from these checks.
