# Lupine Desktop

**Can two different energies look identical and still pass your tolerance?** In the bundled lithium halide study, rounding two totals to 32 bits erases a 1.179750 meV gap. The error slips under the 1.5 meV limit. Open **Inspect 1 erased gap** and switch to **Subtract first** to see how the result changes.

[Download 0.3.0 for Linux, Windows, macOS Universal or Cloudflare WASM](https://github.com/alexwelcing/lupine-rhizo/releases/tag/desktop-v0.3.0) · [Interactive example (HTML)](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v0.3.0/Lupine-0.3.0-replay.html) · [Watch the walkthrough (MP4)](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v0.2.0/Lupine-0.2.0-walkthrough.mp4) · [Try five example pairs](desktop/research/try.csv) · [Build and verify](desktop/README.md)

[![Lupine showing frame 24, where a gap has rounded to zero inside the tolerance](desktop/verification/erased.png)](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v0.2.0/Lupine-0.2.0-walkthrough.mp4)

[Data, credit and scope](desktop/research/README.md) · Tisi, Pozdnyakov and Ceriotti, Materials Cloud Archive, CC BY 4.0. Lupine paired the energies and calculated the rounding errors.

The Native Shell application also accepts a local CSV and saves self-contained studies. Use **Dynamics lab** to check a LAMMPS or PyTorch + TensorLean environment on a fixed dimer. See the [environment guide](desktop/engines/README.md) for the exact scope. The [research branch](https://github.com/alexwelcing/lupine-rhizo/tree/main) continues separately.

The Windows preview is unsigned and the Mac build is experimental. See [test results and limitations](desktop/verification/README.md#platform-status-for-020). For test reports, include the desktop version, operating system, processor architecture, steps, expected result and what happened. Exclude private simulations, local paths and credentials from public reports.

---

# Lupine Rhizo

Lupine Science measures where machine-learned models of atoms go wrong, against
published references and pass/fail gates set in advance, and publishes every
verdict, failures included.

## What is here

- **Scoring engines** in Rust and Python (`distill/`, `python/`).
- **Benchmark runners** for the cloud and an offline cluster lane (`gcp/`, `hpc/`); the container has not yet been built on a facility cluster.
- **Evidence:** preregistered campaigns, the claim registry and run records
  (`campaigns/`, `registry/`, `evidence/`).
- **Lean checks** of the arithmetic behind published numbers; they do not check the
  physics, the reference data or the pipeline (`lean-spec/`).
- **Exports** that feed the public Library (`exports/`).

## Status

Working drafts, not peer-reviewed. Failures and abstentions are published beside what held.

## Start here

- [Results](https://lupine.science/results/): what held and what did not
- [Corrections](https://lupine.science/corrections/): what we retracted, and why
- [Hypothesis ledger](docs/conjectures/ledger.md): every tested claim and its status
- [Negative-results preprint](paper/negative-results-preprint/): three locked negative results
- [Replication kit](replication/error-geometry/): recompute the statistics yourself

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
