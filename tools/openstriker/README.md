# Offline material questions for OpenStriker

Prepare a falsification question for a Rhizo material class. Python runs the
existing ontology and assumption checks. FTLC compiles the C++23 tool that
locates each discovery chain's blocking gate, builds the question and freezes
it with the cited Lean files and an OpenStriker-compatible `SHA256SUMS`.

Use Python 3.11+ and [FTLC](https://github.com/rysana-os/ftlc) 0.4.28 on Linux.
Set `FTLC` to the absolute compiler path if `ftlc` is outside PATH. From the
repository root, choose a fresh destination outside the checkout.

```sh
python3 tools/openstriker/materials.py freeze MC4 ../battery-inputs
python3 tools/openstriker/materials.py verify MC4 ../battery-inputs
cat ../battery-inputs/question.txt
```

Use `MC1` through `MC9`. For example, MC4 follows C1 to Z1, while MC9 includes
both C6 and C11. The frozen ontology supplies historical targets. For Z1–Z3 the
question separately records the Round 4 campaign, evidence IDs, derived assumption
and public [ledger](../../docs/conjectures/ledger.md) outcome. The other routes
make no empirical verdict. The tool checks source text only. A negative
`gate_clearance` states that a gate remains open. A real proof review still
requires the kernel and independent verification.

Run `verify` from the trusted checkout before passing `question.txt` to
`harness.py --question` with a separate writable workspace. Verification rebuilds
the expected bytes, including the manifest, so replacing both a file and its
checksum fails. It also rejects extra files, symlinks and writable inputs.
Read-only permissions do not sandbox an agent. No command here dispatches
research, grants release approval or changes registry status.

## Offline checks

```sh
python3 tools/openstriker/test_materials.py -v
OPENSTRIKER=../OpenStriker python3 tools/openstriker/test_materials.py -v
```

The second command additionally uses upstream's verifier and harness with
a scripted adapter that stops at the Z2 abstention. This tool adapts the
question and input-freezing portions of [OpenStriker](https://github.com/Toolbloxindex/OpenStriker/tree/7c0726b8adb92a072ceff1a818054b1e561969bd)
under its [MIT license](LICENSE.OpenStriker).

## Combined verification

Follow the [offline handoff check](HANDOFF.md) to verify the compiler digest,
build both components and test the task receipt and restart behavior. The
[CI workflow](../../.github/workflows/openstriker-offline.yml) fetches the
pinned toolchain and reference checkout before running the scripted checks.
It has no deployment step or research service credentials.
