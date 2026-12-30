## Lupine 1.1.0 · Spatial desktop

The desktop now opens on the atomistic observatory. Four views connect the trajectory, the elastic response of a crystal, floating-point precision and the evidence behind a run.

- **Observatory** keeps the specimen on screen as you explore layers, periodic images and measurements. The playback renderer reuses per-trajectory motion rankings.
- **Elastic Matrix** compares open models with crystal references. Check the selected reference and the hatching for unsettled values before comparing a row.
- **Precision & PTX** shows the selected energy difference on a logarithmic scale, alongside the kernel records and integer indexing limits.
- **Ledger & Proofs** brings the falsification study, durable runs and sources together. Arithmetic checks cover stated quantities. They cannot establish the accuracy of the physical model.

### Molecular dynamics

The i-PI driver now keeps double precision through contact selection and the minimum-distance gate. A skewed periodic box can put the nearest image outside the previous search window. The new search follows the periodic cell layers. The checked driver rejects singular or unsupported cells and coincident atoms before returning forces.

For the built-in pair potentials, active routes share one FP64 energy and force calculation. The reduced-precision model is retained for passive comparison. The force reply identifies the evaluator separately from the route and includes the distance margin in Å. Results near a threshold can differ from 1.0.0. External engines still supply their own forces.

### Install and verify

Choose Linux x86-64, macOS Universal, or the Windows x64 portable ZIP or installer. macOS builds are ad hoc signed and not notarized. Windows builds are unsigned. The Linux musl archive includes the command-line tools. The WebAssembly archive contains a Worker configuration and its static assets. The offline replay HTML opens without a server.

Check the downloaded files against SHA256SUMS. For example, on Linux run `sha256sum --check --ignore-missing SHA256SUMS` from the download directory and confirm the chosen archive appears with an OK result. The desktop source ZIP includes the shared Rust crates and PTX manifest.

### Scope

The built-in pair models are demonstrations. Check energy, force and virial conventions before combining different external engines. A routing decision alone cannot establish conservation in a trajectory. The reference data and exclusions are documented in the bundled studies.
