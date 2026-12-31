> **[Does isotope order improve heat flow in hBN?](replication/hbn-transport/)** · [Research brief](replication/hbn-transport/OrderAndHeat.pdf) · [Independent audit](replication/hbn-transport/INDEPENDENT.md) · [Measurement design](replication/hbn-transport/MEASUREMENT.md) · [Download study](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Rhizo-hBN-Transport.zip)
>
> **[Which isotope patterns can a phonon model tell apart? · Hexagonal boron nitride](replication/hbn/)** · [Research brief](replication/hbn/BoronNitride.pdf) · [Cai and Yuan](replication/hbn/EXPERIMENT.md) · [GLN and Gökmen’s VIF proofs](replication/hbn/SCIENCE.md) · [Download study](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Rhizo-hBN.zip)
>
> **[What a total count conceals · Molecular crossings from Sinan Gökmen’s VIF results](replication/rotor-observables/)** · [Manuscript](replication/rotor-observables/HiddenCrossing.pdf) · [Proof and attribution](replication/rotor-observables/theory/SINAN.md) · [Carbon predictions](replication/rotor-observables/CARBON-RESULTS.md) · [Download study](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Rhizo-Hidden-Crossing.zip)
>
> **[Two rings, 72 modes · 4,4′-diaminobiphenyl](replication/molecular-rotors/)** · [Methods note](replication/molecular-rotors/Rotor.pdf) · [Download molecular study](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Rhizo-Diaminobiphenyl.zip)
>
> **[Seven materials experiments · Research correspondence for Sinan Gökmen](replication/vif-gln/experiments/)**
>
> **[Copper vacancy methods paper](replication/vif-gln/experiments/pipeline/return/Copper.pdf)** · [Two-size validation](replication/vif-gln/experiments/pipeline/return/) · [Direct matrices](replication/copper-direct/)
>
> [When can Rhizo exploit crystal symmetry?](replication/vif-gln/experiments/gan/) · [Reproduce the GaN results](replication/vif-gln/experiments/gan/REPLAY.md)
>
> [Watch the two-minute film](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/vif-gln/Count.mp4) · [Read the note](replication/vif-gln/brief.pdf) · [Download the review ZIP](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Lupine-VIF-GLN.zip)
>
> [Read the Lean proof and reproduce the matrix audit](replication/vif-gln/energy/vif/). [Study the finite models and mathematical background](replication/vif-gln/). [Reproduce the lab benchmarks](replication/vif-gln/benchmarks/reproduce.md). This branch is for independent review. The Lupine release documentation follows below.

# Lupine v1.2.0

**Proof-carrying 4D atomistic observatory and in-flight `i-PI` pre-commit proxy — with zero Python required in the Lupine daemon and zero raw atomic coordinates leaving on-site.**

**Can two different energies look identical and still pass your tolerance?** In the bundled 1,238-pair lithium halide study, rounding two total energies to 32 bits erases a 1.179750 meV gap inside a 1.5 meV limit (`174 → 0` out-of-tolerance pairs when subtracting in `FP64` first). Lupine v1.2.0 pairs offline precision replay with real-time 4D crystallographic inspection, runtime CUDA PTX hash attestation, pure-Rust trajectory qualification, and pre-commit `i-PI` socket routing between an `i-PI` integrator (`i-PI` or ASE `SocketIOCalculator`) and stock `i-PI` force engines.

**[Download Lupine 1.2.0 (Linux, Windows, macOS Universal, static `musl` CLI & Cloudflare WASM)](https://github.com/alexwelcing/lupine-rhizo/releases/tag/desktop-v1.2.0)** · [Verify `SHA256SUMS`](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v1.2.0/SHA256SUMS) · [Interactive offline replay (HTML)](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v1.2.0/Lupine-1.2.0-replay.html) · [Read the research & release notes at `lupine.science`](https://lupine.science) · [Desktop guide](desktop/README.md)

**[Reproduce three public results](docs/releases/replay-2026-12-28.md)** · Check the erased gap, projected DFT counts and a failed adsorption correction offline. The release note also identifies the later revision behind the attached desktop ZIP and HTML.

[![Lupine showing frame 24, where a gap has rounded to zero inside the tolerance](desktop/verification/erased.png)](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v0.2.0/Lupine-0.2.0-walkthrough.mp4)

Read the [1.2.0 release notes](desktop/packaging/RELEASE.md) for Periodic Modes, the AgCu walkthrough and installation details.

## Zero-Python Lab Quickstart (`lupinectl`)

Extract `lupinectl` from [`Lupine-1.2.0-durable-tools-linux-x86_64-musl.tar.gz`](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v1.2.0/Lupine-1.2.0-durable-tools-linux-x86_64-musl.tar.gz) (or build from `distill/`) to qualify trajectories, tail live runs, or interpose a pre-commit `i-PI` proxy between an integrator and a force engine:

```sh
# 1. Qualify an offline trajectory (.extxyz, .lammpstrj, POSCAR, OUTCAR) in pure Rust
#    Writes a coordinate-free JSON receipt and an on-site LPT2 binary trajectory (.lptraj)
lupinectl qualify \
  --input run.extxyz \
  --output qualified.lupine.json \
  --on-site-traj run.lptraj

# 2. Tail a growing simulator trajectory with partial-frame protection and loopback 4D streaming
lupinectl watch \
  --input growing.lammpstrj \
  --thermo log.lammps \
  --halt-file halt.json \
  --on-site-ws 127.0.0.1:7491

# 3. Pre-commit i-PI proxy: upstream i-PI / ASE SocketIOCalculator integrator listens on
#    /tmp/ipi_ipi_md (--integrator-unix ipi_md); downstream stock LAMMPS (`fix 1 all ipi lupine
#    31415 unix`) connects to /tmp/ipi_lupine (--fast-unix lupine). Omit --fast-* for standalone
#    built-in Morse+ZBL / LJ+ZBL client driver mode.
lupinectl serve-ipi \
  --integrator-unix ipi_md \
  --fast-unix lupine \
  --calm-model model.calm.json \
  --relabel-dir ./relabel_dft \
  --on-site-ws 127.0.0.1:7491 \
  --output ipi_session.lupine.json \
  --on-site-traj ipi_session.lptraj \
  --spawn -- mpirun -np 4 lmp -in in.ipi
```

## Architecture Overview (`v1.2.0`)

- **Shared `#![forbid(unsafe_code)]` Rust Core (`distill/crates/lupine-protocol`, `distill/crates/lupine-atomistic`, `distill/crates/lupine-lab`)**: Unified 118-element IUPAC/Cordero/ZBL table, `O(N)` skewed triclinic Minimum-Image Convention (MIC) spatial hash, `FP64`-prewhitened Cholesky `CALM γ` sidecar (`lupinectl fit-calm`), `LPT2` `250,000`-atom binary trajectory codec, and fail-closed coordinate-leak guards (`0` raw atomic coordinates leave the lab).
- **7-Pillar 4D Atomistic Observatory (`desktop/` Native Shell + `desktop/cloudflare/lupi-stage` WebGL2 GLSL ES 3.00)**: Ray-cast sphere/cylinder impostors with native Rust `Painter` parity, analytic `[hkl]` crystallographic cross-section slicing, layer-based triclinic minimum images and supercells, real-time `O(N)` Wigner–Seitz defect occupancy and Stukowski adaptive CNA phase classification, **X-Ray Bulk** + 3D Marching-Tetrahedra `CALM γ` and `Li+` percolation glass isosurfaces, 8 scientific colormaps, `2`/`3`/`4`-atom MIC metrology + live $g(r)$ RDF, `120 Hz` Hermite playback, and `4× MSAA` PNG / `60 fps WebM` / `.extxyz` / `POSCAR` studio export.
- **In-Flight `i-PI` Pre-Commit Proxy & `-pgid` Supervisor (`distill/src/ipi_driver.rs`)**: Connects upstream as an `i-PI` client to an `i-PI` or ASE `SocketIOCalculator` integrator (`--integrator-unix` / `--integrator-tcp`) and listens downstream as an `i-PI` server for force engines (`--fast-unix` / `--fast-tcp`, `--certified-unix` / `--certified-tcp`, mapping bare `<NAME>` to `/tmp/ipi_<NAME>`), or evaluates forces directly in `--builtin-potential` client driver mode. Checks skewed triclinic $r_{\min}$ and `CALM γ` on every `POSDATA` frame before choosing the evaluation lane and returning `FORCEREADY` upstream—routing core-overlap or out-of-distribution frames to certified `FP64` or a $C^2$-quintic-switched ZBL shield and writing `0600` `.extxyz` DFT relabel pockets. **Stock `LAMMPS` (`fix ipi`) is CI-tested end-to-end on every push and PR**; `CP2K` (`RUN_TYPE DRIVER`), `Quantum ESPRESSO` (`pw.x --ipi`), and `ASE` `SocketClient` / `VASP` (`IBRION = 23`) use the same `i-PI` client protocol and `/tmp/ipi_<NAME>` socket naming and are not CI-tested.
- **Hardware-to-Physics Proof Loop & Paired-DFT Elasticity**: Runtime CUDA PTX SHA-256 attestation against `30` `TensorLean`-audited PTX kernels (`exports/ptx-kernel-certificates.v1.json`), 4-Tier First-Principles Paired-DFT Baseline Switcher (`PAW-PBE`, `PAW-r²SCAN`, `Elk FP-LAPW`, `300 K Ultrasonic`), general $6\times 6$ Kelvin non-cubic crystal elasticity (`Ti HCP`, `ZrO₂`, `LiFePO₄`), and the 3-Domain Ambiguity & Lean-Receipt Explorer.

[Data, credit and scope](desktop/research/README.md) · Tisi, Pozdnyakov and Ceriotti, Materials Cloud Archive, CC BY 4.0. Lupine paired the energies and calculated the rounding errors. See the [environment guide](desktop/engines/README.md) and [platform verification notes](desktop/verification/README.md) for exact scope and platform signatures (Windows builds are unsigned; macOS Universal `.dmg` builds are ad hoc-signed, not notarized; verify downloads against `SHA256SUMS` before running). For bug reports, exclude private simulations, local paths, and credentials.

---

# Lupine Rhizo

Lupine Science measures where machine-learned models of atoms go wrong, against
published references and pass/fail gates set in advance, and publishes every
verdict, failures included.

## What is here

- **Native desktop & WebAssembly observatory** (`desktop/`).
- **Scoring engines, `i-PI` pre-commit proxy & operator CLI** in Rust and Python (`distill/`, `python/`).
- **Benchmark runners** for the cloud and an offline cluster lane (`gcp/`, `hpc/`); the container has not yet been built on a facility cluster.
- **Evidence:** preregistered campaigns, the claim registry and run records
  (`campaigns/`, `registry/`, `evidence/`).
- **Lean checks** of the arithmetic behind published numbers and quantized trajectory/PTX bounds; they do not check the
  physics, the reference data or the full host pipeline (`lean-spec/`).
- **Exports** that feed the public Library (`exports/`).

## Status

Working drafts, not peer-reviewed. Failures and abstentions are published beside what held.

## Start here

- [Lupine Science (`https://lupine.science`)](https://lupine.science): public articles, benchmarks and release walkthroughs
- [Results](https://lupine.science/results/): what held and what did not
- [Corrections](https://lupine.science/corrections/): what we retracted, and why
- [Hypothesis ledger](docs/conjectures/ledger.md): every tested claim and its status
- [Negative-results preprint](paper/negative-results-preprint/): three locked negative results
- [Replication kit](replication/error-geometry/): recompute the statistics yourself
- [Alloy lattice replay](replication/alloy-lattice/) compares four models against two DFT references and shows where the trend reverses.

## More

- [Overview](docs/overview.md): ways to check the work, and what Lean does and does not check
- [Results in detail](docs/results-detail.md): each result with its scope, failures included
- [Repository map](docs/repository-map.md): folders, boundary and related repositories
- [Development](docs/development.md): quick checks, toolchain notes and licence detail
- [How we use AI agents and handle data](docs/ai-and-data.md)

## License

You can reuse our code (MIT) and our first-party text and data (CC BY 4.0) with
attribution and no share-alike obligations. Third-party material keeps its own
terms; see [NOTICE.md](NOTICE.md).

## Contact

Research partners, model builders, press and investors: alex@lupinesci.com.
